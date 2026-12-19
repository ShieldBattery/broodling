//! BWAPI 4.4 external-client IPC transport and in-process endpoint helpers.
//!
//! - On Windows, [`Server`] exposes a BWAPI 4.4 shared-memory mapping and message-mode named pipe
//!   compatible with both native C++ `BWAPIClient` (4-byte pipe messages) and JBWAPI Java clients
//!   (1-byte pipe requests).
//! - On Unix (Linux, macOS), [`Server`] exposes a file-backed `mmap` of the exact same `GameData`
//!   struct paired with a 1-byte lockstep `AF_UNIX` `SOCK_STREAM` handshake (`0x02` snapshot,
//!   `0x01` request), plus a `GameTable` mapping for discovery-based clients.
//!
//! Multiple [`Server`] instances can coexist inside one process, each with its own unique numeric
//! `server_id` and optional `SB_BWAPI_INSTANCE` discovery suffix.

#[cfg(any(windows, unix))]
mod shm;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io;
use std::path::Path;
use std::time::Duration;

use crate::wire::{GameData, InboundBatch};

/// Outcome of waiting for a client's frame request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WaitStatus {
    /// The client finished its callback and sent a valid request (`1`).
    Ready,
    /// No request arrived before the timeout elapsed.
    Timeout,
    /// The client closed the pipe/socket or sent an invalid protocol message.
    Disconnected,
}

/// Validates an optional `SB_BWAPI_INSTANCE` identifier against the character set accepted by
/// ShieldBattery's patched BWAPI / JBWAPI clients.
pub fn validate_instance_name(instance: &str) -> io::Result<()> {
    if instance.is_empty() || instance.len() > 127 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "BWAPI instance name must be 1..=127 ASCII identifier characters",
        ));
    }
    if !instance
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "BWAPI instance name may contain only ASCII letters, digits, '-' and '_'",
        ));
    }
    Ok(())
}

/// Allocates a zero-initialized [`GameData`] directly on the heap without touching the stack.
// SAFETY: `GameData` is `#[repr(C)]` and consists exclusively of integers, `f64`, and fixed-size
// arrays of those types, for which the all-zero bit pattern is valid. We check for null before
// turning the allocation into a `Box`.
#[allow(unsafe_code)]
pub(crate) fn alloc_game_data() -> Box<GameData> {
    let layout = std::alloc::Layout::new::<GameData>();
    // SAFETY: `layout` has non-zero size (`size_of::<GameData>() == 33_017_048`).
    let ptr = unsafe { std::alloc::alloc_zeroed(layout) };
    if ptr.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    // SAFETY: `ptr` was allocated with `layout` via the global allocator and zero-initialized,
    // which is a valid representation for `GameData`.
    unsafe { Box::from_raw(ptr.cast::<GameData>()) }
}

/// Platform-neutral BWAPI external-client server endpoint.
///
/// Backed by Win32 shared memory + named pipes on Windows and POSIX `mmap` + `AF_UNIX` sockets on
/// Unix platforms.
pub struct Server {
    #[cfg(windows)]
    inner: windows::WindowsServer,
    #[cfg(unix)]
    inner: unix::UnixServer,
    #[cfg(not(any(windows, unix)))]
    _unsupported: (),
}

impl Server {
    /// Creates a new BWAPI 4.4 server endpoint.
    ///
    /// When `instance` is `Some(name)`, the discovery table is isolated by `name` (matching
    /// `SB_BWAPI_INSTANCE`). When `None`, the default shared discovery table is used.
    #[cfg(windows)]
    pub fn new(instance: Option<&str>) -> io::Result<Self> {
        if let Some(name) = instance {
            validate_instance_name(name)?;
        }
        Ok(Self {
            inner: windows::WindowsServer::new(instance)?,
        })
    }

    #[cfg(unix)]
    pub fn new(instance: Option<&str>) -> io::Result<Self> {
        if let Some(name) = instance {
            validate_instance_name(name)?;
        }
        Ok(Self {
            inner: unix::UnixServer::new(instance)?,
        })
    }

    #[cfg(not(any(windows, unix)))]
    pub fn new(instance: Option<&str>) -> io::Result<Self> {
        if let Some(name) = instance {
            validate_instance_name(name)?;
        }
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "external BWAPI IPC is only supported on Windows and Unix targets",
        ))
    }

    /// The numeric identifier written to `GameInstance::server_process_id`.
    #[cfg(any(windows, unix))]
    pub fn server_id(&self) -> u32 {
        self.inner.server_id()
    }

    #[cfg(not(any(windows, unix)))]
    pub fn server_id(&self) -> u32 {
        0
    }

    /// The isolated discovery instance name (`SB_BWAPI_INSTANCE`), if any.
    #[cfg(any(windows, unix))]
    pub fn instance_name(&self) -> Option<&str> {
        self.inner.instance_name()
    }

    #[cfg(not(any(windows, unix)))]
    pub fn instance_name(&self) -> Option<&str> {
        None
    }

    /// Filesystem paths `(shm_path, sock_path, runtime_dir)` for POSIX endpoints (`None` on Windows).
    #[cfg(unix)]
    pub fn endpoint_paths(&self) -> Option<(&Path, &Path, &Path)> {
        Some(self.inner.endpoint_paths())
    }

    #[cfg(not(unix))]
    pub fn endpoint_paths(&self) -> Option<(&Path, &Path, &Path)> {
        None
    }

    /// Whether a client is currently connected to the pipe/socket.
    #[cfg(any(windows, unix))]
    pub fn is_connected(&self) -> bool {
        self.inner.is_connected()
    }

    #[cfg(not(any(windows, unix)))]
    pub fn is_connected(&self) -> bool {
        false
    }

    /// Waits up to `timeout` for a client to connect, resets `GameData`, runs `on_connect` to
    /// populate the initial menu snapshot, and publishes snapshot marker `2`.
    #[cfg(any(windows, unix))]
    pub fn wait_connect(
        &mut self,
        timeout: Duration,
        on_connect: impl FnOnce(&mut GameData),
    ) -> io::Result<bool> {
        self.inner.wait_connect(timeout, on_connect)
    }

    #[cfg(not(any(windows, unix)))]
    pub fn wait_connect(
        &mut self,
        _timeout: Duration,
        _on_connect: impl FnOnce(&mut GameData),
    ) -> io::Result<bool> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "external BWAPI IPC is only supported on Windows and Unix targets",
        ))
    }

    /// Waits up to `timeout` for the connected client to submit its frame request (`1`).
    #[cfg(any(windows, unix))]
    pub fn wait_request(&mut self, timeout: Duration) -> io::Result<WaitStatus> {
        self.inner.wait_request(timeout)
    }

    #[cfg(not(any(windows, unix)))]
    pub fn wait_request(&mut self, _timeout: Duration) -> io::Result<WaitStatus> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "external BWAPI IPC is only supported on Windows and Unix targets",
        ))
    }

    /// Copies, validates, and clears the client-owned inbound commands using volatile reads.
    #[cfg(any(windows, unix))]
    pub fn take_inbound(&mut self) -> Option<InboundBatch> {
        self.inner.take_inbound()
    }

    #[cfg(not(any(windows, unix)))]
    pub fn take_inbound(&mut self) -> Option<InboundBatch> {
        unreachable!("no server exists on unsupported targets")
    }

    /// Mutable access to the mapped `GameData` between [`Self::wait_request`] returning
    /// [`WaitStatus::Ready`] and calling [`Self::publish_snapshot`].
    #[cfg(any(windows, unix))]
    pub fn game_data_mut(&mut self) -> &mut GameData {
        self.inner.game_data_mut()
    }

    #[cfg(not(any(windows, unix)))]
    pub fn game_data_mut(&mut self) -> &mut GameData {
        unreachable!("no server exists on unsupported targets")
    }

    /// Publishes snapshot marker `2` to wake the client after updating `GameData`.
    /// Returns `Ok(true)` if delivered, `Ok(false)` if the client disconnected.
    #[cfg(any(windows, unix))]
    pub fn publish_snapshot(&mut self, timeout: Duration) -> io::Result<bool> {
        self.inner.publish_snapshot(timeout)
    }

    #[cfg(not(any(windows, unix)))]
    pub fn publish_snapshot(&mut self, _timeout: Duration) -> io::Result<bool> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "external BWAPI IPC is only supported on Windows and Unix targets",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_name_validation() {
        assert!(validate_instance_name("broodling-123_p0").is_ok());
        assert!(validate_instance_name("").is_err());
        assert!(validate_instance_name("bad/name").is_err());
        assert!(validate_instance_name("bad name").is_err());
        assert!(validate_instance_name(&"a".repeat(128)).is_err());
        assert!(validate_instance_name(&"a".repeat(127)).is_ok());
    }
}
