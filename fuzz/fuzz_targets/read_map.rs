#![no_main]

use broodling_load::read_map;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = read_map(data);
});
