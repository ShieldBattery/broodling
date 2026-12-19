//! Shared volatile `GameData` and `GameTable` memory operations used by OS IPC transports.
//!
//! Both the Windows (`MapViewOfFile`) and Unix (`mmap`) transports map the exact same
//! `#[repr(C)]` `GameData` (33,017,048 bytes) and `GameTable` (96 bytes) structures across
//! processes. Centralizing volatile reads/writes and atomic slot ownership here keeps both
//! backends consistent and ensures client-written shared memory is always copied via volatile
//! loads before validation.

// Volatile shared-memory access and atomic `GameTable` slot claims over OS-mapped views.
#![allow(unsafe_code)]

use std::io;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::wire::{
    CLIENT_VERSION, Command, GameData, GameInstance, GameTable, InboundBatch, MAX_COMMANDS,
    MAX_GAME_INSTANCES, MAX_SHAPES, MAX_STRINGS, MAX_UNIT_COMMANDS, UnitCommand, checked_count,
    game_command_kind,
};

static NEXT_ENDPOINT_SEQ: AtomicU32 = AtomicU32::new(1);

/// Generates the next candidate positive `server_id` in `1..=i32::MAX` for this process.
pub(super) fn next_candidate_server_id(pid: u32) -> u32 {
    let seq = NEXT_ENDPOINT_SEQ.fetch_add(1, Ordering::Relaxed);
    let candidate = (((pid & 0x0007_ffff) << 12) | (seq & 0x0fff)) & 0x7fff_ffff;
    if candidate == 0 { 1 } else { candidate }
}

/// Writes [`CLIENT_VERSION`] to a freshly zero-allocated [`GameData`] mapping (e.g. a newly
/// extended POSIX file whose bytes are already zero-filled by the OS).
///
/// # Safety
/// `base` must point to a writable, page-aligned zeroed region of at least `size_of::<GameData>()`
/// bytes not yet exposed to any client.
#[cfg(unix)]
pub(super) unsafe fn write_client_version(base: *mut GameData) {
    // SAFETY: Caller guarantees `base` is valid and exclusive for `size_of::<GameData>()` bytes.
    unsafe {
        ptr::write_volatile(&raw mut (*base).client_version, CLIENT_VERSION);
    }
}

/// Zero-initializes a freshly mapped [`GameData`] and writes [`CLIENT_VERSION`].
///
/// # Safety
/// `base` must point to a writable, page-aligned region of at least `size_of::<GameData>()` bytes
/// not yet exposed to any client.
#[cfg(windows)]
pub(super) unsafe fn init_game_data(base: *mut GameData) {
    // SAFETY: Caller guarantees `base` is valid and exclusive for `size_of::<GameData>()` bytes.
    unsafe {
        ptr::write_bytes(base, 0, 1);
        ptr::write_volatile(&raw mut (*base).client_version, CLIENT_VERSION);
    }
}

/// Resets [`GameData`] for a new client connection while keeping `client_version` intact.
///
/// # Safety
/// `base` must point to a writable, page-aligned region of at least `size_of::<GameData>()` bytes.
pub(super) unsafe fn reset_game_data(base: *mut GameData) {
    // SAFETY: Caller guarantees `base` is valid for `size_of::<GameData>()` bytes.
    unsafe {
        ptr::write_volatile(&raw mut (*base).client_version, CLIENT_VERSION);
        ptr::write_bytes(
            base.cast::<u8>().add(size_of::<i32>()),
            0,
            size_of::<GameData>() - size_of::<i32>(),
        );
    }
}

/// Copies, validates, and clears client-owned inbound commands using volatile reads so a
/// concurrently mutating client cannot cause out-of-bounds reads or torn counts.
///
/// # Safety
/// `base` must point to a mapped `GameData` region of `size_of::<GameData>()` bytes aligned to
/// at least `align_of::<GameData>()`.
pub(super) unsafe fn take_inbound_volatile(base: *mut GameData) -> Option<InboundBatch> {
    // SAFETY: Caller guarantees `base` points to a mapped, properly aligned `GameData`. Every
    // client-owned count is loaded once via `read_volatile` and bounds-checked before indexing.
    unsafe {
        let raw_strings = ptr::read_volatile(&raw const (*base).string_count);
        let raw_shapes = ptr::read_volatile(&raw const (*base).shape_count);
        let raw_commands = ptr::read_volatile(&raw const (*base).command_count);
        let raw_unit_commands = ptr::read_volatile(&raw const (*base).unit_command_count);

        let valid = (|| {
            let n_strings = checked_count(raw_strings, MAX_STRINGS)?;
            let _ = checked_count(raw_shapes, MAX_SHAPES)?;
            let n_commands = checked_count(raw_commands, MAX_COMMANDS)?;
            let n_unit_commands = checked_count(raw_unit_commands, MAX_UNIT_COMMANDS)?;
            Some((n_strings, n_commands, n_unit_commands))
        })();

        let batch = valid.map(|(n_strings, n_commands, n_unit_commands)| {
            let cmds_ptr = (&raw const (*base).commands).cast::<Command>();
            let mut commands = Vec::with_capacity(n_commands);
            for i in 0..n_commands {
                commands.push(ptr::read_volatile(cmds_ptr.add(i)));
            }

            let ucmds_ptr = (&raw const (*base).unit_commands).cast::<UnitCommand>();
            let mut unit_commands = Vec::with_capacity(n_unit_commands);
            for i in 0..n_unit_commands {
                unit_commands.push(ptr::read_volatile(ucmds_ptr.add(i)));
            }

            let strings_ptr = (&raw const (*base).strings).cast::<[u8; 1024]>();
            let mut messages = Vec::new();
            for cmd in &commands {
                if matches!(
                    cmd.kind,
                    game_command_kind::SEND_TEXT | game_command_kind::PRINTF
                ) && let Ok(idx) = usize::try_from(cmd.value1)
                    && idx < n_strings
                {
                    let raw = ptr::read_volatile(strings_ptr.add(idx));
                    let len = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                    messages.push(String::from_utf8_lossy(&raw[..len]).into_owned());
                }
            }

            InboundBatch {
                commands,
                unit_commands,
                messages,
            }
        });

        ptr::write_volatile(&raw mut (*base).string_count, 0);
        ptr::write_volatile(&raw mut (*base).shape_count, 0);
        ptr::write_volatile(&raw mut (*base).command_count, 0);
        ptr::write_volatile(&raw mut (*base).unit_command_count, 0);
        batch
    }
}

/// # Safety
/// `table` must point to a mapped `GameTable` and `index < MAX_GAME_INSTANCES`.
unsafe fn game_table_slot(table: *mut GameTable, index: usize) -> *mut GameInstance {
    debug_assert!(index < MAX_GAME_INSTANCES);
    // SAFETY: Caller guarantees `table` is valid and `index < MAX_GAME_INSTANCES`.
    unsafe {
        (&raw mut (*table).game_instances)
            .cast::<GameInstance>()
            .add(index)
    }
}

/// Atomically reserves a free or dead slot in `table` for `server_id`.
///
/// # Safety
/// `table` must point to a mapped `GameTable` aligned to at least `align_of::<GameTable>()`.
pub(super) unsafe fn reserve_game_table_slot(
    table: *mut GameTable,
    server_id: u32,
    now_ms: u32,
    is_dead: impl Fn(u32) -> bool,
) -> io::Result<usize> {
    for index in 0..MAX_GAME_INSTANCES {
        // SAFETY: `index < MAX_GAME_INSTANCES` and caller guarantees `table` is valid.
        unsafe {
            let slot = game_table_slot(table, index);
            let owner = &*(&raw const (*slot).server_process_id).cast::<AtomicU32>();
            let previous = owner.load(Ordering::Acquire);
            if previous != 0 && !is_dead(previous) {
                continue;
            }
            if owner
                .compare_exchange(previous, server_id, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                ptr::write_volatile(&raw mut (*slot).is_connected, 0);
                ptr::write_volatile(&raw mut (*slot).last_keep_alive_time, now_ms);
                return Ok(index);
            }
        }
    }
    Err(io::Error::other(
        "all BWAPI discovery slots are occupied by live endpoints",
    ))
}

/// Updates connection status and keep-alive timestamp for a reserved `GameTable` slot if it is
/// still owned by `server_id`.
///
/// # Safety
/// `table` must point to a mapped `GameTable` and `index < MAX_GAME_INSTANCES`.
pub(super) unsafe fn refresh_game_table_slot(
    table: *mut GameTable,
    index: usize,
    server_id: u32,
    connected: bool,
    now_ms: u32,
) {
    // SAFETY: Caller guarantees `table` is valid and `index < MAX_GAME_INSTANCES`.
    unsafe {
        let slot = game_table_slot(table, index);
        let owner = &*(&raw const (*slot).server_process_id).cast::<AtomicU32>();
        if owner.load(Ordering::Acquire) == server_id {
            ptr::write_volatile(&raw mut (*slot).is_connected, u8::from(connected));
            ptr::write_volatile(&raw mut (*slot).last_keep_alive_time, now_ms);
        }
    }
}

/// Returns `true` if every slot in `table` currently has `server_process_id == 0`.
///
/// # Safety
/// `table` must point to a mapped `GameTable`.
#[cfg(unix)]
pub(super) unsafe fn game_table_is_empty(table: *mut GameTable) -> bool {
    for index in 0..MAX_GAME_INSTANCES {
        // SAFETY: `index < MAX_GAME_INSTANCES` and caller guarantees `table` is valid.
        unsafe {
            let slot = game_table_slot(table, index);
            let owner = &*(&raw const (*slot).server_process_id).cast::<AtomicU32>();
            if owner.load(Ordering::Acquire) != 0 {
                return false;
            }
        }
    }
    true
}

/// Releases a `GameTable` slot if it is still owned by `server_id`.
///
/// # Safety
/// `table` must point to a mapped `GameTable` and `index < MAX_GAME_INSTANCES`.
pub(super) unsafe fn release_game_table_slot(table: *mut GameTable, index: usize, server_id: u32) {
    // SAFETY: Caller guarantees `table` is valid and `index < MAX_GAME_INSTANCES`.
    unsafe {
        let slot = game_table_slot(table, index);
        let owner = &*(&raw const (*slot).server_process_id).cast::<AtomicU32>();
        if owner.load(Ordering::Acquire) == server_id {
            ptr::write_volatile(&raw mut (*slot).is_connected, 0);
            ptr::write_volatile(&raw mut (*slot).last_keep_alive_time, 0);
            let _ = owner.compare_exchange(server_id, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }
}
