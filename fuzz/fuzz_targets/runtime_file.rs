#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use wiretype_dictionary::RuntimeDictionary;

const MAX_FUZZ_FILE_BYTES: usize = 16 * 1024 * 1024;
static FUZZ_PATH: OnceLock<PathBuf> = OnceLock::new();

fuzz_target!(|data: &[u8]| {
    if data.len() > MAX_FUZZ_FILE_BYTES {
        return;
    }
    let path = FUZZ_PATH.get_or_init(|| {
        std::env::temp_dir().join(format!(
            "wiretype-runtime-file-fuzz-{}.wtd",
            std::process::id()
        ))
    });
    if std::fs::write(path, data).is_ok() {
        let _ = RuntimeDictionary::open(path);
    }
});
