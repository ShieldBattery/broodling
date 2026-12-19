//! Windows BWAPI 4.4 shared-memory + overlapped named-pipe server.
//!
//! All `unsafe` Win32 FFI and shared-memory pointer dereferences live in this module.
//!
//! Each [`WindowsServer`] gets a distinct positive `server_id` (32-bit, `<= i32::MAX`) so a single
//! `broodling` process can host up to 8 concurrent BWAPI bot clients simultaneously, either in
//! isolated `SB_BWAPI_INSTANCE` discovery tables or in the shared default game table.
//!
//! Overlapped pipe I/O (`FILE_FLAG_OVERLAPPED`) with a manual-reset event lets the match runner
//! wake within microseconds of a bot's frame response while still enforcing bounded timeouts.

// Necessary for Win32 kernel32 FFI (CreateFileMappingA, MapViewOfFile, CreateNamedPipeA,
// ReadFile/WriteFile) and dereferencing mapped GameTable/GameData views.
#![allow(unsafe_code)]

use std::ffi::{CString, c_void};
use std::io;
use std::mem::size_of;
use std::ptr::{self, NonNull};
use std::time::Duration;

use super::{WaitStatus, shm};
use crate::wire::{GameData, GameTable, InboundBatch};

type Handle = *mut c_void;
type Bool = i32;
type Dword = u32;

const FALSE: Bool = 0;
const TRUE: Bool = 1;
const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const PAGE_READWRITE: Dword = 0x04;
const FILE_MAP_WRITE: Dword = 0x0002;
const FILE_MAP_READ: Dword = 0x0004;
const PIPE_ACCESS_DUPLEX: Dword = 0x0000_0003;
const FILE_FLAG_FIRST_PIPE_INSTANCE: Dword = 0x0008_0000;
const FILE_FLAG_OVERLAPPED: Dword = 0x4000_0000;
const PIPE_TYPE_MESSAGE: Dword = 0x0000_0004;
const PIPE_READMODE_MESSAGE: Dword = 0x0000_0002;
const PIPE_WAIT: Dword = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: Dword = 0x0000_0008;
const WAIT_OBJECT_0: Dword = 0x0000_0000;
const WAIT_TIMEOUT: Dword = 0x0000_0102;

const ERROR_FILE_NOT_FOUND: Dword = 2;
const ERROR_ACCESS_DENIED: Dword = 5;
const ERROR_ALREADY_EXISTS: Dword = 183;
const ERROR_BROKEN_PIPE: Dword = 109;
const ERROR_PIPE_BUSY: Dword = 231;
const ERROR_NO_DATA: Dword = 232;
const ERROR_MORE_DATA: Dword = 234;
const ERROR_PIPE_CONNECTED: Dword = 535;
const ERROR_IO_PENDING: Dword = 997;

const PIPE_BUFFER_SIZE: Dword = 4_096;
const PIPE_DEFAULT_TIMEOUT_MS: Dword = 3_000;
const CLIENT_REQUEST: i32 = 1;
const SERVER_SNAPSHOT: i32 = 2;

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: Dword,
    offset_high: Dword,
    h_event: Handle,
}

impl Overlapped {
    fn new(event: Handle) -> Self {
        Self {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            h_event: event,
        }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> Dword;
    fn GetTickCount() -> Dword;
    fn GetLastError() -> Dword;
    fn CloseHandle(handle: Handle) -> Bool;
    fn CreateFileMappingA(
        h_file: Handle,
        lp_attrs: *mut c_void,
        fl_protect: Dword,
        dw_max_size_high: Dword,
        dw_max_size_low: Dword,
        lp_name: *const i8,
    ) -> Handle;
    fn OpenFileMappingA(
        dw_desired_access: Dword,
        b_inherit_handle: Bool,
        lp_name: *const i8,
    ) -> Handle;
    fn MapViewOfFile(
        h_file_mapping_object: Handle,
        dw_desired_access: Dword,
        dw_file_offset_high: Dword,
        dw_file_offset_low: Dword,
        dw_number_of_bytes_to_map: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(lp_base_address: *const c_void) -> Bool;
    fn CreateNamedPipeA(
        lp_name: *const i8,
        dw_open_mode: Dword,
        dw_pipe_mode: Dword,
        n_max_instances: Dword,
        n_out_buffer_size: Dword,
        n_in_buffer_size: Dword,
        n_default_time_out: Dword,
        lp_security_attributes: *mut c_void,
    ) -> Handle;
    fn ConnectNamedPipe(h_named_pipe: Handle, lp_overlapped: *mut Overlapped) -> Bool;
    fn DisconnectNamedPipe(h_named_pipe: Handle) -> Bool;
    fn ReadFile(
        h_file: Handle,
        lp_buffer: *mut c_void,
        n_number_of_bytes_to_read: Dword,
        lp_number_of_bytes_read: *mut Dword,
        lp_overlapped: *mut Overlapped,
    ) -> Bool;
    fn WriteFile(
        h_file: Handle,
        lp_buffer: *const c_void,
        n_number_of_bytes_to_write: Dword,
        lp_number_of_bytes_written: *mut Dword,
        lp_overlapped: *mut Overlapped,
    ) -> Bool;
    fn CreateEventA(
        lp_event_attributes: *mut c_void,
        b_manual_reset: Bool,
        b_initial_state: Bool,
        lp_name: *const i8,
    ) -> Handle;
    fn ResetEvent(h_event: Handle) -> Bool;
    fn WaitForSingleObject(h_handle: Handle, dw_milliseconds: Dword) -> Dword;
    fn GetOverlappedResult(
        h_file: Handle,
        lp_overlapped: *mut Overlapped,
        lp_number_of_bytes_transferred: *mut Dword,
        b_wait: Bool,
    ) -> Bool;
    fn CancelIo(h_file: Handle) -> Bool;
}

struct Mapping {
    handle: Handle,
    view: NonNull<u8>,
}

impl Mapping {
    /// Creates or opens a pagefile-backed named mapping of `bytes` bytes.
    fn create(name: &CString, bytes: usize) -> io::Result<(Self, bool)> {
        let bytes = u32::try_from(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "mapping is too large"))?;
        // SAFETY: `name` is a valid NUL-terminated C string; `INVALID_HANDLE_VALUE` requests
        // pagefile-backed memory with default user DACL.
        let handle = unsafe {
            CreateFileMappingA(
                INVALID_HANDLE_VALUE,
                ptr::null_mut(),
                PAGE_READWRITE,
                0,
                bytes,
                name.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `GetLastError` immediately follows `CreateFileMappingA` on this thread.
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: `handle` is a valid file mapping of at least `bytes` bytes.
        let view =
            unsafe { MapViewOfFile(handle, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, bytes as usize) };
        let Some(view) = NonNull::new(view.cast::<u8>()) else {
            let err = io::Error::last_os_error();
            // SAFETY: `handle` is valid and owned here.
            unsafe { CloseHandle(handle) };
            return Err(err);
        };
        Ok((Self { handle, view }, already_exists))
    }

    fn as_ptr<T>(&self) -> *mut T {
        self.view.as_ptr().cast::<T>()
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: `view` and `handle` were created together in `Mapping::create` and are dropped once.
        unsafe {
            UnmapViewOfFile(self.view.as_ptr().cast());
            CloseHandle(self.handle);
        }
    }
}

struct EventHandle(Handle);

impl EventHandle {
    fn new_manual_reset() -> io::Result<Self> {
        // SAFETY: creating an unnamed manual-reset Win32 event with default security.
        let handle = unsafe { CreateEventA(ptr::null_mut(), TRUE, FALSE, ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(handle))
    }

    fn reset(&self) {
        // SAFETY: `self.0` is a valid event handle owned by `self`.
        unsafe {
            ResetEvent(self.0);
        }
    }
}

impl Drop for EventHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a valid event handle owned by `self`.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// Win32 BWAPI 4.4 server endpoint.
pub(super) struct WindowsServer {
    server_id: u32,
    instance_name: Option<String>,
    game_table: Mapping,
    game_data: Mapping,
    pipe: Handle,
    io_event: EventHandle,
    game_table_index: usize,
    connected: bool,
}

impl WindowsServer {
    pub(super) fn new(instance: Option<&str>) -> io::Result<Self> {
        let table_name = game_table_mapping_name(instance)?;
        let io_event = EventHandle::new_manual_reset()?;
        let (server_id, game_data, pipe) = allocate_endpoint()?;

        // Initialize `GameData` to zero and set `client_version` before publishing to the table.
        // SAFETY: `game_data` is freshly created with `size_of::<GameData>()` bytes and no client
        // knows `server_id` yet.
        unsafe { shm::init_game_data(game_data.as_ptr::<GameData>()) };

        let reservation = (|| {
            let (game_table, _) = Mapping::create(&table_name, size_of::<GameTable>())?;
            // SAFETY: `GetTickCount` has no preconditions; `game_table` maps `GameTable`.
            let index = unsafe {
                shm::reserve_game_table_slot(
                    game_table.as_ptr(),
                    server_id,
                    GetTickCount(),
                    endpoint_is_dead,
                )
            }?;
            Ok::<_, io::Error>((game_table, index))
        })();

        let (game_table, game_table_index) = match reservation {
            Ok(v) => v,
            Err(err) => {
                // SAFETY: `pipe` is a valid handle not yet owned by `Self`.
                unsafe { CloseHandle(pipe) };
                return Err(err);
            }
        };

        Ok(Self {
            server_id,
            instance_name: instance.map(str::to_owned),
            game_table,
            game_data,
            pipe,
            io_event,
            game_table_index,
            connected: false,
        })
    }

    pub(super) fn server_id(&self) -> u32 {
        self.server_id
    }

    pub(super) fn instance_name(&self) -> Option<&str> {
        self.instance_name.as_deref()
    }

    pub(super) fn is_connected(&self) -> bool {
        self.connected
    }

    /// Copies and clears the client-owned inbound command region using volatile reads so a
    /// concurrently mutating client cannot induce out-of-bounds reads or torn counts.
    pub(super) fn take_inbound(&mut self) -> Option<InboundBatch> {
        // SAFETY: `self.game_data` maps `size_of::<GameData>()` bytes with page alignment.
        unsafe { shm::take_inbound_volatile(self.game_data.as_ptr::<GameData>()) }
    }

    pub(super) fn game_data_mut(&mut self) -> &mut GameData {
        // SAFETY: `game_data` maps `size_of::<GameData>()` bytes aligned to a page boundary
        // (far stricter than `align_of::<GameData>()`). Callers only mutate while the client is
        // blocked waiting on the pipe between request and snapshot marker.
        unsafe { &mut *self.game_data.as_ptr::<GameData>() }
    }

    pub(super) fn wait_connect(
        &mut self,
        timeout: Duration,
        on_connect: impl FnOnce(&mut GameData),
    ) -> io::Result<bool> {
        self.refresh_game_table();
        if self.connected {
            return Ok(true);
        }

        self.io_event.reset();
        let mut overlapped = Overlapped::new(self.io_event.0);
        // SAFETY: `self.pipe` is an overlapped named pipe and `overlapped` stays pinned on stack
        // until completion or `CancelIo` + `GetOverlappedResult`.
        let ok = unsafe { ConnectNamedPipe(self.pipe, &raw mut overlapped) };
        if ok == FALSE {
            // SAFETY: immediately follows `ConnectNamedPipe`.
            let err = unsafe { GetLastError() };
            match err {
                ERROR_PIPE_CONNECTED => {}
                ERROR_IO_PENDING => {
                    let wait_ms = timeout_ms(timeout);
                    // SAFETY: `self.io_event.0` is a valid Win32 event handle.
                    let waited = unsafe { WaitForSingleObject(self.io_event.0, wait_ms) };
                    if waited == WAIT_TIMEOUT {
                        let _ = self.cancel_overlapped(&mut overlapped);
                        return Ok(false);
                    }
                    if waited != WAIT_OBJECT_0 {
                        let _ = self.cancel_overlapped(&mut overlapped);
                        return Err(io::Error::last_os_error());
                    }
                    let mut transferred = 0;
                    // SAFETY: `overlapped` completed cleanly.
                    let res = unsafe {
                        GetOverlappedResult(self.pipe, &raw mut overlapped, &mut transferred, TRUE)
                    };
                    if res == FALSE {
                        return Err(io::Error::last_os_error());
                    }
                }
                ERROR_NO_DATA => {
                    // SAFETY: disconnect stale half-closed client before retrying.
                    unsafe { DisconnectNamedPipe(self.pipe) };
                    return Ok(false);
                }
                _ => return Err(io::Error::from_raw_os_error(err as i32)),
            }
        }

        self.connected = true;
        self.refresh_game_table();
        self.reset_game_data();
        on_connect(self.game_data_mut());
        self.publish_snapshot(Duration::from_secs(5))
    }

    pub(super) fn wait_request(&mut self, timeout: Duration) -> io::Result<WaitStatus> {
        if !self.connected {
            return Ok(WaitStatus::Disconnected);
        }
        self.refresh_game_table();

        let mut bytes = [0u8; size_of::<i32>()];
        let mut read = 0;
        self.io_event.reset();
        let mut overlapped = Overlapped::new(self.io_event.0);

        // SAFETY: `bytes` and `overlapped` live until either synchronous return or completion via
        // `GetOverlappedResult` (after `CancelIo` on timeout).
        let ok = unsafe {
            ReadFile(
                self.pipe,
                bytes.as_mut_ptr().cast(),
                bytes.len() as Dword,
                &mut read,
                &raw mut overlapped,
            )
        };
        if ok == FALSE {
            // SAFETY: immediately follows `ReadFile`.
            let err = unsafe { GetLastError() };
            match err {
                ERROR_IO_PENDING => {
                    let wait_ms = timeout_ms(timeout);
                    // SAFETY: `self.io_event.0` is a valid event handle.
                    let waited = unsafe { WaitForSingleObject(self.io_event.0, wait_ms) };
                    if waited == WAIT_TIMEOUT {
                        let got = self.cancel_overlapped(&mut overlapped);
                        if let Some(n) = got {
                            if valid_request(bytes, n) {
                                return Ok(WaitStatus::Ready);
                            }
                            self.disconnect();
                            return Ok(WaitStatus::Disconnected);
                        }
                        return Ok(WaitStatus::Timeout);
                    }
                    if waited != WAIT_OBJECT_0 {
                        let _ = self.cancel_overlapped(&mut overlapped);
                        return Err(io::Error::last_os_error());
                    }
                    // SAFETY: `overlapped` signaled completion.
                    let res = unsafe {
                        GetOverlappedResult(self.pipe, &raw mut overlapped, &mut read, TRUE)
                    };
                    if res == FALSE {
                        // SAFETY: immediately follows `GetOverlappedResult`.
                        return match unsafe { GetLastError() } {
                            ERROR_BROKEN_PIPE | ERROR_MORE_DATA | ERROR_NO_DATA => {
                                self.disconnect();
                                Ok(WaitStatus::Disconnected)
                            }
                            other => Err(io::Error::from_raw_os_error(other as i32)),
                        };
                    }
                }
                ERROR_BROKEN_PIPE | ERROR_MORE_DATA | ERROR_NO_DATA => {
                    self.disconnect();
                    return Ok(WaitStatus::Disconnected);
                }
                _ => return Err(io::Error::from_raw_os_error(err as i32)),
            }
        }

        if !valid_request(bytes, read) {
            self.disconnect();
            return Ok(WaitStatus::Disconnected);
        }
        Ok(WaitStatus::Ready)
    }

    pub(super) fn publish_snapshot(&mut self, timeout: Duration) -> io::Result<bool> {
        if !self.connected {
            return Ok(false);
        }
        self.refresh_game_table();

        let bytes = SERVER_SNAPSHOT.to_le_bytes();
        let mut written = 0;
        self.io_event.reset();
        let mut overlapped = Overlapped::new(self.io_event.0);

        // SAFETY: `bytes` and `overlapped` outlive the I/O operation.
        let ok = unsafe {
            WriteFile(
                self.pipe,
                bytes.as_ptr().cast(),
                bytes.len() as Dword,
                &mut written,
                &raw mut overlapped,
            )
        };
        if ok == FALSE {
            // SAFETY: immediately follows `WriteFile`.
            let err = unsafe { GetLastError() };
            match err {
                ERROR_IO_PENDING => {
                    let wait_ms = timeout_ms(timeout);
                    // SAFETY: `self.io_event.0` is a valid event handle.
                    let waited = unsafe { WaitForSingleObject(self.io_event.0, wait_ms) };
                    if waited != WAIT_OBJECT_0 {
                        let _ = self.cancel_overlapped(&mut overlapped);
                        self.disconnect();
                        return Ok(false);
                    }
                    // SAFETY: `overlapped` signaled completion.
                    let res = unsafe {
                        GetOverlappedResult(self.pipe, &raw mut overlapped, &mut written, TRUE)
                    };
                    if res == FALSE {
                        self.disconnect();
                        return Ok(false);
                    }
                }
                ERROR_BROKEN_PIPE | ERROR_NO_DATA => {
                    self.disconnect();
                    return Ok(false);
                }
                _ => return Err(io::Error::from_raw_os_error(err as i32)),
            }
        }

        if written != bytes.len() as Dword {
            self.disconnect();
            return Ok(false);
        }
        Ok(true)
    }

    /// Cancels an in-flight overlapped operation and waits for the kernel to release `overlapped`.
    /// Returns `Some(transferred)` if the operation raced and actually succeeded before cancel.
    fn cancel_overlapped(&self, overlapped: &mut Overlapped) -> Option<Dword> {
        let mut transferred = 0;
        // SAFETY: `self.pipe` is valid; waiting with `TRUE` guarantees the kernel no longer holds
        // pointers to `overlapped` or the caller's stack buffer before we return.
        unsafe {
            CancelIo(self.pipe);
            let res = GetOverlappedResult(self.pipe, overlapped, &mut transferred, TRUE);
            (res != FALSE).then_some(transferred)
        }
    }

    fn disconnect(&mut self) {
        // SAFETY: `self.pipe` is a valid named pipe handle owned by `self`.
        unsafe {
            DisconnectNamedPipe(self.pipe);
        }
        self.connected = false;
        self.refresh_game_table();
    }

    fn refresh_game_table(&mut self) {
        // SAFETY: `self.game_table` maps `GameTable` and `self.game_table_index < MAX_GAME_INSTANCES`.
        unsafe {
            shm::refresh_game_table_slot(
                self.game_table.as_ptr(),
                self.game_table_index,
                self.server_id,
                self.connected,
                GetTickCount(),
            );
        }
    }

    fn reset_game_data(&mut self) {
        // SAFETY: `self.game_data` maps `size_of::<GameData>()` bytes.
        unsafe { shm::reset_game_data(self.game_data.as_ptr::<GameData>()) };
    }
}

impl Drop for WindowsServer {
    fn drop(&mut self) {
        // SAFETY: `self.pipe` is valid and owned by `self`.
        unsafe {
            DisconnectNamedPipe(self.pipe);
            CloseHandle(self.pipe);
        }
        // SAFETY: `self.game_table` is still mapped until fields drop after `Drop::drop`.
        unsafe {
            shm::release_game_table_slot(
                self.game_table.as_ptr(),
                self.game_table_index,
                self.server_id,
            );
        }
    }
}

/// Allocates a unique positive `server_id` (<= `i32::MAX`), its fresh `GameData` mapping, and
/// its first-instance named pipe.
///
/// Pipe creation is inside the retry loop because `\\.\pipe\` is machine-global while `Local\`
/// file mappings are per-session, so another session could hold a colliding pipe name.
fn allocate_endpoint() -> io::Result<(u32, Mapping, Handle)> {
    // SAFETY: `GetCurrentProcessId` has no preconditions.
    let pid = unsafe { GetCurrentProcessId() };
    for _ in 0..256 {
        let server_id = shm::next_candidate_server_id(pid);
        let data_name = CString::new(format!("Local\\bwapi_shared_memory_{server_id}")).unwrap();
        let (mapping, existed) = Mapping::create(&data_name, size_of::<GameData>())?;
        if existed {
            continue;
        }
        let pipe_name = CString::new(format!(r"\\.\pipe\bwapi_pipe_{server_id}")).unwrap();
        // SAFETY: `pipe_name` is a valid NUL-terminated ASCII string; default Win32 security
        // descriptor is used with `PIPE_REJECT_REMOTE_CLIENTS` to reject remote SMB connections.
        let pipe = unsafe {
            CreateNamedPipeA(
                pipe_name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                PIPE_BUFFER_SIZE,
                PIPE_BUFFER_SIZE,
                PIPE_DEFAULT_TIMEOUT_MS,
                ptr::null_mut(),
            )
        };
        if pipe != INVALID_HANDLE_VALUE {
            return Ok((server_id, mapping, pipe));
        }
        // SAFETY: immediately follows `CreateNamedPipeA`.
        let err = unsafe { GetLastError() };
        if matches!(err, ERROR_ACCESS_DENIED | ERROR_PIPE_BUSY) {
            continue;
        }
        return Err(io::Error::from_raw_os_error(err as i32));
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate an unused BWAPI shared-memory and pipe endpoint ID",
    ))
}

fn valid_request(bytes: [u8; 4], read: Dword) -> bool {
    (read == 1 && bytes[0] == CLIENT_REQUEST as u8)
        || (read == bytes.len() as Dword && i32::from_le_bytes(bytes) == CLIENT_REQUEST)
}

fn timeout_ms(timeout: Duration) -> Dword {
    timeout.as_millis().min(u128::from(Dword::MAX - 1)) as Dword
}

fn game_table_mapping_name(instance: Option<&str>) -> io::Result<CString> {
    let mut name = String::from("Local\\bwapi_shared_memory_game_list");
    if let Some(instance) = instance {
        name.push('_');
        name.push_str(instance);
    }
    CString::new(name).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "BWAPI discovery instance contains a NUL byte",
        )
    })
}

/// Checks whether a previously published endpoint ID no longer has an active `GameData` mapping.
///
/// Checking the shared-memory object works both for raw StarCraft PIDs and for synthetic
/// multi-bot `server_id` values owned by sibling `broodling` processes.
fn endpoint_is_dead(server_id: u32) -> bool {
    let Ok(name) = CString::new(format!("Local\\bwapi_shared_memory_{server_id}")) else {
        return false;
    };
    // SAFETY: `name` is a valid C string; closing any opened handle immediately.
    unsafe {
        let handle = OpenFileMappingA(FILE_MAP_READ, FALSE, name.as_ptr());
        if handle.is_null() {
            // Only `ERROR_FILE_NOT_FOUND` proves the mapping is gone; errors like
            // `ERROR_ACCESS_DENIED` do not prove the owner died.
            GetLastError() == ERROR_FILE_NOT_FOUND
        } else {
            CloseHandle(handle);
            false
        }
    }
}

#[cfg(test)]
mod tests;
