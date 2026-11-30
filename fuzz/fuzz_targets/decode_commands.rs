#![no_main]

use broodling_load::{UserMap, decode_commands};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // A replay's user map comes from its header; eight identity-mapped users is the plausible
    // case, and bytes 8 and up exercise the "no such user, skip the command" path.
    let users = UserMap::identity(8);
    let _ = decode_commands(data, &users);
});
