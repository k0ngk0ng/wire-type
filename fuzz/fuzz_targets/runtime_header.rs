#![no_main]

use libfuzzer_sys::fuzz_target;
use wiretype_dictionary::validate_runtime_header_bytes;

fuzz_target!(|data: &[u8]| {
    let _ = validate_runtime_header_bytes(data);
});
