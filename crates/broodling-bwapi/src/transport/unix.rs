//! POSIX BWAPI 4.4 shared-memory (`mmap`) + Unix domain socket (`AF_UNIX`) server.
//!
//! Mirrors [`super::windows::WindowsServer`] on Linux and macOS using the exact same
//! `#[repr(C)]` `GameData` (33,017,048 bytes) and `GameTable` (96 bytes) shared-memory layouts,
//! paired with a 1-byte lockstep handshake (`0x02` server snapshot ready, `0x01` client frame
//! request) over an `AF_UNIX` `SOCK_STREAM` socket.
//!
//! Each endpoint creates two `0600` files inside a `0700` runtime directory:
//! - `<dir>/bwapi_shm_<server_id>` (file-backed `MAP_SHARED` mapping of `GameData`)
//! - `<dir>/bwapi_sock_<server_id>` (`AF_UNIX` `SOCK_STREAM` listener)
//!
//! Spawned bots receive `BROODLING_BWAPI_SHM` and `BROODLING_BWAPI_SOCK` directly so sandboxed
//! bots need access only to those two files and their own working directory. A `GameTable` file
//! (`bwapi_game_table[_<instance>]`) is also maintained for discovery-based clients.

// Necessary for POSIX mmap/munmap, flock, poll, send/recv, setsockopt, and geteuid FFI calls,
// plus dereferencing mapped GameTable/GameData views.
#![allow(unsafe_code)]

use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io;
use std::mem::size_of;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::io::{AsRawFd, RawFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

use super::{WaitStatus, shm};
use crate::wire::{GameData, GameTable, InboundBatch};

const CLIENT_REQUEST: u8 = 1;
const SERVER_SNAPSHOT: u8 = 2;

struct Mmap {
    ptr: NonNull<u8>,
    len: usize,
    // Kept open for the lifetime of the mapping so the kernel holds our `flock` liveness lock.
    _file: File,
}

impl Mmap {
    fn map_file(file: File, len: usize) -> io::Result<Self> {
        // SAFETY: `file` is an open read/write descriptor of at least `len` bytes.
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if raw == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let Some(ptr) = NonNull::new(raw.cast::<u8>()) else {
            return Err(io::Error::other("mmap returned null"));
        };
        Ok(Self {
            ptr,
            len,
            _file: file,
        })
    }

    fn as_ptr<T>(&self) -> *mut T {
        self.ptr.as_ptr().cast::<T>()
    }
}

impl Drop for Mmap {
    fn drop(&mut self) {
        // SAFETY: `self.ptr` was returned by `mmap` with length `self.len`.
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
        }
    }
}

/// POSIX BWAPI 4.4 server endpoint.
pub(super) struct UnixServer {
    server_id: u32,
    instance_name: Option<String>,
    runtime_dir: PathBuf,
    shm_path: PathBuf,
    sock_path: PathBuf,
    table_path: PathBuf,
    game_table: Mmap,
    game_data: Mmap,
    listener: UnixListener,
    stream: Option<UnixStream>,
    game_table_index: usize,
    started_at: Instant,
}

impl UnixServer {
    pub(super) fn new(instance: Option<&str>) -> io::Result<Self> {
        let runtime_dir = resolve_runtime_dir()?;
        ensure_private_dir(&runtime_dir)?;
        validate_socket_path_len(&runtime_dir)?;

        let (server_id, game_data, listener, shm_path, sock_path) =
            allocate_endpoint(&runtime_dir)?;

        // SAFETY: `game_data` is backed by a freshly created, zero-extended file not yet exposed
        // via `GameTable` or env vars.
        unsafe { shm::write_client_version(game_data.as_ptr::<GameData>()) };

        let table_path = game_table_path(&runtime_dir, instance);
        let started_at = Instant::now();
        let reservation = (|| {
            let game_table = open_game_table(&table_path)?;
            // SAFETY: `game_table` maps `size_of::<GameTable>()` bytes of shared memory.
            let index = unsafe {
                shm::reserve_game_table_slot(
                    game_table.as_ptr(),
                    server_id,
                    elapsed_ms(started_at),
                    |id| endpoint_is_dead(&runtime_dir, id),
                )
            }?;
            Ok::<_, io::Error>((game_table, index))
        })();

        let (game_table, game_table_index) = match reservation {
            Ok(v) => v,
            Err(err) => {
                drop(listener);
                drop(game_data);
                let _ = fs::remove_file(&sock_path);
                let _ = fs::remove_file(&shm_path);
                return Err(err);
            }
        };

        Ok(Self {
            server_id,
            instance_name: instance.map(str::to_owned),
            runtime_dir,
            shm_path,
            sock_path,
            table_path,
            game_table,
            game_data,
            listener,
            stream: None,
            game_table_index,
            started_at,
        })
    }

    pub(super) fn server_id(&self) -> u32 {
        self.server_id
    }

    pub(super) fn instance_name(&self) -> Option<&str> {
        self.instance_name.as_deref()
    }

    pub(super) fn is_connected(&self) -> bool {
        self.stream.is_some()
    }

    pub(super) fn endpoint_paths(&self) -> (&Path, &Path, &Path) {
        (&self.shm_path, &self.sock_path, &self.runtime_dir)
    }

    /// Copies and clears the client-owned inbound command region using volatile reads.
    pub(super) fn take_inbound(&mut self) -> Option<InboundBatch> {
        // SAFETY: `self.game_data` maps `size_of::<GameData>()` bytes with page alignment.
        unsafe { shm::take_inbound_volatile(self.game_data.as_ptr::<GameData>()) }
    }

    pub(super) fn game_data_mut(&mut self) -> &mut GameData {
        // SAFETY: `self.game_data` maps `size_of::<GameData>()` bytes aligned to a page boundary.
        // Callers only mutate while the client is blocked waiting on the socket between request
        // and snapshot marker.
        unsafe { &mut *self.game_data.as_ptr::<GameData>() }
    }

    pub(super) fn wait_connect(
        &mut self,
        timeout: Duration,
        on_connect: impl FnOnce(&mut GameData),
    ) -> io::Result<bool> {
        self.refresh_game_table();
        if self.stream.is_some() {
            return Ok(true);
        }

        let deadline = deadline_after(timeout);
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(true)?;
                    disable_sigpipe(stream.as_raw_fd())?;
                    self.stream = Some(stream);
                    break;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        return Ok(false);
                    }
                    if !poll_fd(self.listener.as_raw_fd(), libc::POLLIN, rem)? {
                        return Ok(false);
                    }
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(err),
            }
        }

        self.refresh_game_table();
        // SAFETY: `self.game_data` maps `size_of::<GameData>()` bytes.
        unsafe { shm::reset_game_data(self.game_data.as_ptr::<GameData>()) };
        on_connect(self.game_data_mut());
        self.publish_snapshot(Duration::from_secs(5))
    }

    pub(super) fn wait_request(&mut self, timeout: Duration) -> io::Result<WaitStatus> {
        let Some(fd) = self.stream.as_ref().map(AsRawFd::as_raw_fd) else {
            return Ok(WaitStatus::Disconnected);
        };
        self.refresh_game_table();

        let deadline = deadline_after(timeout);
        let mut byte = 0u8;
        loop {
            // SAFETY: `fd` is a valid non-blocking Unix stream socket; `&mut byte` has 1 byte.
            let n = unsafe { libc::recv(fd, (&raw mut byte).cast(), 1, 0) };
            if n == 1 {
                if byte == CLIENT_REQUEST {
                    return Ok(WaitStatus::Ready);
                }
                self.disconnect();
                return Ok(WaitStatus::Disconnected);
            }
            if n == 0 {
                self.disconnect();
                return Ok(WaitStatus::Disconnected);
            }
            let err = io::Error::last_os_error();
            match err.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() || !poll_fd(fd, libc::POLLIN, rem)? {
                        return Ok(WaitStatus::Timeout);
                    }
                }
                io::ErrorKind::ConnectionReset
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionAborted => {
                    self.disconnect();
                    return Ok(WaitStatus::Disconnected);
                }
                _ => return Err(err),
            }
        }
    }

    pub(super) fn publish_snapshot(&mut self, timeout: Duration) -> io::Result<bool> {
        let Some(fd) = self.stream.as_ref().map(AsRawFd::as_raw_fd) else {
            return Ok(false);
        };
        self.refresh_game_table();

        let deadline = deadline_after(timeout);
        let byte = SERVER_SNAPSHOT;
        loop {
            // SAFETY: `fd` is a valid non-blocking Unix stream socket; `&byte` has 1 byte.
            let n = unsafe { libc::send(fd, (&raw const byte).cast(), 1, send_flags()) };
            if n == 1 {
                return Ok(true);
            }
            let err = io::Error::last_os_error();
            match err.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() || !poll_fd(fd, libc::POLLOUT, rem)? {
                        return Ok(false);
                    }
                }
                io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted => {
                    self.disconnect();
                    return Ok(false);
                }
                _ => return Err(err),
            }
        }
    }

    fn disconnect(&mut self) {
        self.stream = None;
        self.refresh_game_table();
    }

    fn refresh_game_table(&mut self) {
        // SAFETY: `self.game_table` maps `GameTable` and `self.game_table_index < MAX_GAME_INSTANCES`.
        unsafe {
            shm::refresh_game_table_slot(
                self.game_table.as_ptr(),
                self.game_table_index,
                self.server_id,
                self.stream.is_some(),
                elapsed_ms(self.started_at),
            );
        }
    }
}

impl Drop for UnixServer {
    fn drop(&mut self) {
        self.stream = None;
        // SAFETY: `self.game_table` remains mapped until struct fields drop after `Drop::drop`.
        let remove_table = unsafe {
            shm::release_game_table_slot(
                self.game_table.as_ptr(),
                self.game_table_index,
                self.server_id,
            );
            self.instance_name.is_some() && shm::game_table_is_empty(self.game_table.as_ptr())
        };
        let _ = fs::remove_file(&self.sock_path);
        let _ = fs::remove_file(&self.shm_path);
        if remove_table {
            let _ = fs::remove_file(&self.table_path);
        }
    }
}

fn resolve_runtime_dir() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("BROODLING_BWAPI_DIR")
        && !dir.is_empty()
    {
        return Ok(PathBuf::from(dir));
    }
    if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR")
        && !xdg.is_empty()
    {
        let xdg_path = Path::new(&xdg);
        if xdg_path.is_dir() {
            return Ok(xdg_path.join("broodling-bwapi"));
        }
    }
    // SAFETY: `geteuid` has no preconditions.
    let uid = unsafe { libc::geteuid() };
    #[cfg(target_os = "linux")]
    {
        let dev_shm = Path::new("/dev/shm");
        if dev_shm.is_dir() {
            return Ok(dev_shm.join(format!("broodling-bwapi-{uid}")));
        }
    }
    Ok(std::env::temp_dir().join(format!("broodling-bwapi-{uid}")))
}

/// Ensures `dir` is a private (`0700`) real directory owned by the current effective user without
/// following symlinks or modifying permissions on pre-existing directories.
fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(dir)?;
            if !meta.file_type().is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "BWAPI runtime path '{}' must be a real directory, not a symlink or file",
                        dir.display()
                    ),
                ));
            }
            // SAFETY: `geteuid` has no preconditions.
            let euid = unsafe { libc::geteuid() };
            if meta.uid() != euid || (meta.mode() & 0o077) != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "BWAPI runtime directory '{}' must be owned by uid {euid} with mode 0700 (no group/other access)",
                        dir.display()
                    ),
                ));
            }
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn validate_socket_path_len(dir: &Path) -> io::Result<()> {
    // `sockaddr_un.sun_path` is 104 bytes on macOS and 108 bytes on Linux (including NUL).
    const MAX_SUN_PATH: usize = 103;
    let worst = dir.join("bwapi_sock_2147483647");
    if worst.as_os_str().as_bytes().len() > MAX_SUN_PATH {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "BROODLING_BWAPI_DIR '{}' is too long for Unix domain socket paths (max {MAX_SUN_PATH} bytes including filename)",
                dir.display()
            ),
        ));
    }
    Ok(())
}

fn game_table_path(dir: &Path, instance: Option<&str>) -> PathBuf {
    match instance {
        Some(name) => dir.join(format!("bwapi_game_table_{name}")),
        None => dir.join("bwapi_game_table"),
    }
}

fn open_game_table(path: &Path) -> io::Result<Mmap> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    let target_len = size_of::<GameTable>() as u64;
    if file.metadata()?.len() < target_len {
        file.set_len(target_len)?;
    }
    Mmap::map_file(file, size_of::<GameTable>())
}

fn allocate_endpoint(dir: &Path) -> io::Result<(u32, Mmap, UnixListener, PathBuf, PathBuf)> {
    let pid = std::process::id();
    for _ in 0..256 {
        let server_id = shm::next_candidate_server_id(pid);
        let shm_path = dir.join(format!("bwapi_shm_{server_id}"));
        let sock_path = dir.join(format!("bwapi_sock_{server_id}"));

        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&shm_path)
        {
            Ok(f) => f,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };

        // Hold an exclusive non-blocking flock for the server's lifetime so dead-slot checks
        // can reliably tell whether an endpoint owner is still alive even after SIGKILL.
        // SAFETY: `file` is a valid open file descriptor.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let _ = fs::remove_file(&shm_path);
            continue;
        }

        if let Err(err) = allocate_file_space(&file, size_of::<GameData>()) {
            let _ = fs::remove_file(&shm_path);
            return Err(err);
        }
        let mapping = match Mmap::map_file(file, size_of::<GameData>()) {
            Ok(m) => m,
            Err(err) => {
                let _ = fs::remove_file(&shm_path);
                return Err(err);
            }
        };

        // Remove any stale socket file for this unused `server_id` before binding.
        let _ = fs::remove_file(&sock_path);
        let listener = match UnixListener::bind(&sock_path) {
            Ok(l) => l,
            Err(err) if err.kind() == io::ErrorKind::AddrInUse => {
                drop(mapping);
                let _ = fs::remove_file(&shm_path);
                continue;
            }
            Err(err) => {
                drop(mapping);
                let _ = fs::remove_file(&shm_path);
                return Err(err);
            }
        };
        if let Err(err) = fs::set_permissions(&sock_path, Permissions::from_mode(0o600))
            .and_then(|()| listener.set_nonblocking(true))
        {
            drop(listener);
            drop(mapping);
            let _ = fs::remove_file(&sock_path);
            let _ = fs::remove_file(&shm_path);
            return Err(err);
        }

        return Ok((server_id, mapping, listener, shm_path, sock_path));
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate an unused POSIX BWAPI shared-memory and socket endpoint ID",
    ))
}

/// Checks whether a previously published `server_id` no longer has a live server holding its lock.
/// Unlinks stale shm/socket files once liveness lock acquisition proves the owner died.
fn endpoint_is_dead(dir: &Path, server_id: u32) -> bool {
    let shm_path = dir.join(format!("bwapi_shm_{server_id}"));
    let file = match OpenOptions::new().read(true).write(true).open(&shm_path) {
        Ok(f) => f,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return true,
        // Other errors (`EMFILE`, `EACCES`) do not prove the owner died; err on the side of live.
        Err(_) => return false,
    };
    // SAFETY: `file` is a valid open descriptor; acquiring `LOCK_EX | LOCK_NB` succeeds iff no
    // live server currently holds the exclusive liveness lock, and dropping `file` releases it.
    let dead = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 };
    if dead {
        // Remove the socket before the shm file: `shm_path`'s existence blocks `create_new` on
        // this `server_id`, so a sibling cannot bind a fresh socket before we unlink the old one.
        let _ = fs::remove_file(dir.join(format!("bwapi_sock_{server_id}")));
        let _ = fs::remove_file(&shm_path);
    }
    dead
}

/// Sizes `file` to `len` bytes and pre-allocates backing storage where supported so out-of-space
/// errors fail here instead of raising `SIGBUS` during gameplay.
fn allocate_file_space(file: &File, len: usize) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `file` is a valid writable descriptor and `len` fits in `off_t`.
        let rc = unsafe { libc::posix_fallocate(file.as_raw_fd(), 0, len as libc::off_t) };
        if rc == 0 {
            return Ok(());
        }
        if rc != libc::EOPNOTSUPP && rc != libc::EINVAL {
            return Err(io::Error::from_raw_os_error(rc));
        }
    }
    file.set_len(len as u64)
}

fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    now.checked_add(timeout)
        .unwrap_or_else(|| now + Duration::from_secs(86_400))
}

fn poll_fd(fd: RawFd, events: libc::c_short, timeout: Duration) -> io::Result<bool> {
    let deadline = deadline_after(timeout);
    loop {
        let rem = deadline.saturating_duration_since(Instant::now());
        let ms = rem.as_millis().min(i32::MAX as u128) as libc::c_int;
        let mut pfd = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        // SAFETY: `&mut pfd` points to one valid `pollfd`.
        let rc = unsafe { libc::poll(&raw mut pfd, 1, ms) };
        if rc > 0 {
            return Ok(true);
        }
        if rc == 0 {
            return Ok(false);
        }
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::Interrupted {
            continue;
        }
        return Err(err);
    }
}

fn elapsed_ms(started_at: Instant) -> u32 {
    (started_at.elapsed().as_millis() & 0xffff_ffff) as u32
}

#[cfg(target_vendor = "apple")]
fn disable_sigpipe(fd: RawFd) -> io::Result<()> {
    let one: libc::c_int = 1;
    // SAFETY: `fd` is a valid socket and `&one` points to a `c_int`.
    let rc = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_NOSIGPIPE,
            (&raw const one).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_vendor = "apple"))]
fn disable_sigpipe(_fd: RawFd) -> io::Result<()> {
    Ok(())
}

#[cfg(not(target_vendor = "apple"))]
const fn send_flags() -> libc::c_int {
    libc::MSG_NOSIGNAL
}

#[cfg(target_vendor = "apple")]
const fn send_flags() -> libc::c_int {
    0
}

#[cfg(test)]
mod tests;
