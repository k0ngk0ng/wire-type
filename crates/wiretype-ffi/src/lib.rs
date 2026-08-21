use std::ffi::{CStr, c_char};
use std::path::PathBuf;
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wiretype_core::{CandidateSource, EngineEvent, EngineSession, EngineSettings};
use wiretype_diagnostics::{DiagnosticRequest, write_diagnostic_report};
use wiretype_dictionary::{DictionaryStore, RuntimeDictionary};
use wiretype_settings::{ProductSettings, SettingsStore};
use wiretype_user_data::{LearningSource, UserData, UserPhrase};

pub const WIRETYPE_ABI_VERSION: u32 = 1;
pub const WIRETYPE_STATUS_OK: i32 = 0;
pub const WIRETYPE_STATUS_INVALID_ARGUMENT: i32 = 1;
pub const WIRETYPE_STATUS_ERROR: i32 = 2;
pub const WIRETYPE_STATUS_PANIC: i32 = 255;

#[repr(C)]
#[derive(Debug)]
pub struct WireTypeBuffer {
    pub data: *mut u8,
    pub length: usize,
    pub capacity: usize,
}

impl Default for WireTypeBuffer {
    fn default() -> Self {
        Self {
            data: ptr::null_mut(),
            length: 0,
            capacity: 0,
        }
    }
}

struct EngineBackend {
    source: Box<dyn CandidateSource + Send + Sync>,
    user_data: UserData,
    user_data_warning: Option<String>,
    dictionary_path: PathBuf,
    user_data_path: Option<PathBuf>,
}

pub struct WireTypeEngine {
    backend: Arc<EngineBackend>,
}

pub struct WireTypeSession {
    backend: Arc<EngineBackend>,
    session: Mutex<EngineSession>,
}

#[unsafe(no_mangle)]
pub extern "C" fn wiretype_abi_version() -> u32 {
    WIRETYPE_ABI_VERSION
}

/// Creates a shared WireType engine.
///
/// # Safety
/// `dictionary_path` must be a valid NUL-terminated UTF-8 string. A non-null
/// `user_data_path` must satisfy the same requirement. `out_engine` must be
/// writable, and `out_error`, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_create(
    dictionary_path: *const c_char,
    user_data_path: *const c_char,
    out_engine: *mut *mut WireTypeEngine,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        if out_engine.is_null() {
            return Err(FfiError::invalid("out_engine is null"));
        }
        unsafe {
            *out_engine = ptr::null_mut();
        }
        let dictionary_path = unsafe { required_path(dictionary_path, "dictionary_path")? };
        let dictionary = RuntimeDictionary::open(&dictionary_path)
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        let (user_data, user_data_warning, user_data_path) = if user_data_path.is_null() {
            (UserData::disabled(), None, None)
        } else {
            let path = unsafe { required_path(user_data_path, "user_data_path")? };
            match UserData::open(&path) {
                Ok(user_data) => (user_data, None, Some(path)),
                Err(error) => (
                    UserData::disabled(),
                    Some(format!(
                        "user data disabled because {} could not be opened: {error}",
                        path.display()
                    )),
                    Some(path),
                ),
            }
        };
        let source = LearningSource::new(dictionary, user_data.clone());
        let engine = Box::new(WireTypeEngine {
            backend: Arc::new(EngineBackend {
                source: Box::new(source),
                user_data,
                user_data_warning,
                dictionary_path,
                user_data_path,
            }),
        });
        unsafe {
            *out_engine = Box::into_raw(engine);
        }
        Ok(())
    })
}

/// Releases an engine returned by [`wiretype_engine_create`].
///
/// # Safety
/// `engine` must be null or a live pointer returned by this library, and it
/// must not be released more than once or while sessions still use it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_destroy(engine: *mut WireTypeEngine) {
    if !engine.is_null() {
        unsafe {
            drop(Box::from_raw(engine));
        }
    }
}

/// Creates an independent input session.
///
/// # Safety
/// `engine` must point to a live engine. The JSON range must be readable when
/// non-empty. `out_session` must be writable, and `out_error`, when non-null,
/// must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_session_create(
    engine: *const WireTypeEngine,
    settings_json: *const u8,
    settings_length: usize,
    out_session: *mut *mut WireTypeSession,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        if out_session.is_null() {
            return Err(FfiError::invalid("out_session is null"));
        }
        unsafe {
            *out_session = ptr::null_mut();
        }
        let engine = unsafe { required_ref(engine, "engine")? };
        let settings = if settings_json.is_null() && settings_length == 0 {
            EngineSettings::default()
        } else {
            let bytes = unsafe { required_bytes(settings_json, settings_length, "settings_json")? };
            serde_json::from_slice(bytes)
                .map_err(|error| FfiError::invalid(format!("invalid settings JSON: {error}")))?
        };
        let session = Box::new(WireTypeSession {
            backend: Arc::clone(&engine.backend),
            session: Mutex::new(EngineSession::new(settings)),
        });
        unsafe {
            *out_session = Box::into_raw(session);
        }
        Ok(())
    })
}

/// Releases a session returned by [`wiretype_session_create`].
///
/// # Safety
/// `session` must be null or a live pointer returned by this library and must
/// not be released more than once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_session_destroy(session: *mut WireTypeSession) {
    if !session.is_null() {
        unsafe {
            drop(Box::from_raw(session));
        }
    }
}

/// Applies one JSON-encoded engine event and returns a JSON state snapshot.
///
/// # Safety
/// `session` must be live, the event byte range must be readable, and both
/// output pointers, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_session_handle_json(
    session: *const WireTypeSession,
    event_json: *const u8,
    event_length: usize,
    out_update: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let session = unsafe { required_ref(session, "session")? };
        let event_json = unsafe { required_bytes(event_json, event_length, "event_json")? };
        let event: EngineEvent = serde_json::from_slice(event_json)
            .map_err(|error| FfiError::invalid(format!("invalid event JSON: {error}")))?;
        let mut state = session
            .session
            .lock()
            .map_err(|_| FfiError::runtime("session lock is poisoned"))?;
        let update = state.handle_event(event, session.backend.source.as_ref());
        write_json_buffer(out_update, &update)
    })
}

/// Returns the current session state as JSON without applying an event.
///
/// # Safety
/// `session` must be live, and both output pointers, when non-null, must point
/// to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_session_snapshot_json(
    session: *const WireTypeSession,
    out_update: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let session = unsafe { required_ref(session, "session")? };
        let state = session
            .session
            .lock()
            .map_err(|_| FfiError::runtime("session lock is poisoned"))?;
        write_json_buffer(out_update, &state.snapshot(false, None))
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsLoadPayload {
    settings: ProductSettings,
    warning: Option<String>,
}

/// Loads normalized product settings and an optional fallback warning as JSON.
///
/// # Safety
/// `settings_path` must be a valid NUL-terminated UTF-8 string. Both output
/// pointers, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_settings_load_json(
    settings_path: *const c_char,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let path = unsafe { required_path(settings_path, "settings_path")? };
        let load = SettingsStore::new(path).load();
        write_json_buffer(
            out_json,
            &SettingsLoadPayload {
                settings: load.settings,
                warning: load.warning,
            },
        )
    })
}

/// Atomically saves normalized product settings and returns the saved value.
///
/// # Safety
/// `settings_path` must be a valid NUL-terminated UTF-8 string, the JSON byte
/// range must be readable, and both output pointers, when non-null, must point
/// to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_settings_save_json(
    settings_path: *const c_char,
    settings_json: *const u8,
    settings_length: usize,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let path = unsafe { required_path(settings_path, "settings_path")? };
        let input = unsafe { required_bytes(settings_json, settings_length, "settings_json")? };
        let settings: ProductSettings = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid settings JSON: {error}")))?;
        let settings = settings.normalized();
        SettingsStore::new(path)
            .save(&settings)
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_json_buffer(out_json, &settings)
    })
}

/// Restores default product settings and returns the saved value as JSON.
///
/// # Safety
/// `settings_path` must be a valid NUL-terminated UTF-8 string. Both output
/// pointers, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_settings_reset_json(
    settings_path: *const c_char,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let path = unsafe { required_path(settings_path, "settings_path")? };
        let settings = SettingsStore::new(path)
            .reset()
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_json_buffer(out_json, &settings)
    })
}

/// Resolves the validated active managed dictionary, falling back to the
/// bundled WTD when the manifest or current managed file is unavailable.
///
/// # Safety
/// Both paths must be valid NUL-terminated UTF-8 strings. Output pointers,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_dictionary_active_path_json(
    store_root: *const c_char,
    bundled_path: *const c_char,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let root = unsafe { required_path(store_root, "store_root")? };
        let bundled = unsafe { required_path(bundled_path, "bundled_path")? };
        let path = DictionaryStore::new(root)
            .active_path(&bundled)
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_json_buffer(out_json, &path)
    })
}

/// Validates and installs a WTD into the content-addressed dictionary store.
///
/// # Safety
/// Both paths must be valid NUL-terminated UTF-8 strings. Output pointers,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_dictionary_install_json(
    store_root: *const c_char,
    source_path: *const c_char,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let root = unsafe { required_path(store_root, "store_root")? };
        let source = unsafe { required_path(source_path, "source_path")? };
        let result = DictionaryStore::new(root)
            .install(&source)
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_json_buffer(out_json, &result)
    })
}

/// Switches the managed dictionary manifest to its previous valid version.
///
/// # Safety
/// `store_root` must be a valid NUL-terminated UTF-8 string. Output pointers,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_dictionary_rollback_json(
    store_root: *const c_char,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let root = unsafe { required_path(store_root, "store_root")? };
        let path = DictionaryStore::new(root)
            .rollback()
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_json_buffer(out_json, &path)
    })
}

/// Returns the optional user-data fallback warning as JSON.
///
/// # Safety
/// `engine` must be live, and both output pointers, when non-null, must point
/// to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_data_warning_json(
    engine: *const WireTypeEngine,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        write_json_buffer(out_json, &engine.backend.user_data_warning)
    })
}

/// Exports all user data as UTF-8 JSON.
///
/// # Safety
/// `engine` must be live, and both output pointers, when non-null, must point
/// to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_export_json(
    engine: *const WireTypeEngine,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        let json = engine
            .backend
            .user_data
            .export_json()
            .map_err(|error| FfiError::runtime(error.to_string()))?;
        write_buffer(out_json, json.into_bytes())
    })
}

/// Returns system-dictionary encoding candidates for a text. User phrases are
/// excluded so callers can interactively migrate an old user code to the
/// current scheme.
///
/// # Safety
/// `engine` must be live, the text byte range must be readable, and both
/// output pointers, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_system_candidates_for_text_json(
    engine: *const WireTypeEngine,
    text_json: *const u8,
    text_length: usize,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(text_json, text_length, "text_json")? };
        let text: String = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid text JSON: {error}")))?;
        let mut candidates = engine.backend.source.candidates_for_text(&text);
        candidates.retain(|candidate| candidate.source != "user");
        candidates.sort_by_key(|candidate| {
            (
                candidate.match_cost,
                !candidate.is_primary,
                candidate.stable_id,
                candidate.code.clone(),
            )
        });
        write_json_buffer(out_json, &candidates)
    })
}

/// Replaces user data with a JSON export.
///
/// # Safety
/// `engine` must be live, the input range must be readable, and `out_error`,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_import_json(
    engine: *const WireTypeEngine,
    input_json: *const u8,
    input_length: usize,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(input_json, input_length, "input_json")? };
        let json = std::str::from_utf8(input)
            .map_err(|error| FfiError::invalid(format!("user data is not UTF-8: {error}")))?;
        engine
            .backend
            .user_data
            .import_json(json)
            .map_err(|error| FfiError::runtime(error.to_string()))
    })
}

/// Adds or updates a JSON-encoded user phrase.
///
/// # Safety
/// `engine` must be live, the phrase range must be readable, and `out_error`,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_phrase_upsert_json(
    engine: *const WireTypeEngine,
    phrase_json: *const u8,
    phrase_length: usize,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(phrase_json, phrase_length, "phrase_json")? };
        let phrase: UserPhrase = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid user phrase JSON: {error}")))?;
        engine
            .backend
            .user_data
            .upsert_phrase(phrase)
            .map_err(|error| FfiError::runtime(error.to_string()))
    })
}

/// Deletes the user phrase identified by a JSON object containing text/code.
///
/// # Safety
/// `engine` must be live, the phrase range must be readable, and `out_error`,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_phrase_delete_json(
    engine: *const WireTypeEngine,
    phrase_json: *const u8,
    phrase_length: usize,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(phrase_json, phrase_length, "phrase_json")? };
        let value: serde_json::Value = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid phrase key JSON: {error}")))?;
        let text = value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| FfiError::invalid("phrase key JSON needs text"))?;
        let code = value
            .get("code")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| FfiError::invalid("phrase key JSON needs code"))?;
        engine.backend.user_data.delete_phrase(text, code);
        Ok(())
    })
}

/// Suppresses the candidate named by a JSON string.
///
/// # Safety
/// `engine` must be live, the text range must be readable, and `out_error`,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_suppress_json(
    engine: *const WireTypeEngine,
    text_json: *const u8,
    text_length: usize,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    user_text_action(engine, text_json, text_length, out_error, true)
}

/// Restores the candidate named by a JSON string.
///
/// # Safety
/// `engine` must be live, the text range must be readable, and `out_error`,
/// when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_restore_json(
    engine: *const WireTypeEngine,
    text_json: *const u8,
    text_length: usize,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    user_text_action(engine, text_json, text_length, out_error, false)
}

/// Clears all personal learning and user phrases.
///
/// # Safety
/// `engine` must be live and `out_error`, when non-null, must point to writable
/// storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_clear(
    engine: *const WireTypeEngine,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        engine.backend.user_data.clear();
        Ok(())
    })
}

/// Clears learned selection history while preserving user phrases and
/// suppressed system candidates.
///
/// # Safety
/// `engine` must be live and `out_error`, when non-null, must point to writable
/// storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_clear_learning(
    engine: *const WireTypeEngine,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        engine.backend.user_data.clear_learning();
        Ok(())
    })
}

/// Waits for queued user-data writes to reach SQLite.
///
/// # Safety
/// `engine` must be live and `out_error`, when non-null, must point to writable
/// storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_user_flush(
    engine: *const WireTypeEngine,
    timeout_ms: u64,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        engine
            .backend
            .user_data
            .flush(Duration::from_millis(timeout_ms))
            .map_err(|error| FfiError::runtime(error.to_string()))
    })
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticFfiRequest {
    output_path: PathBuf,
    settings_path: Option<PathBuf>,
    platform: String,
    app_version: String,
    #[serde(default)]
    log_paths: Vec<PathBuf>,
}

/// Writes a privacy-preserving JSON diagnostic package after an explicit user
/// action. The report contains counts and configuration only, never input,
/// candidate or user-phrase text.
///
/// # Safety
/// `engine` must be live, the request byte range must be readable, and both
/// output pointers, when non-null, must point to writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_engine_write_diagnostics_json(
    engine: *const WireTypeEngine,
    request_json: *const u8,
    request_length: usize,
    out_json: *mut WireTypeBuffer,
    out_error: *mut WireTypeBuffer,
) -> i32 {
    ffi_guard(out_error, || {
        clear_output_buffer(out_json);
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(request_json, request_length, "request_json")? };
        let request: DiagnosticFfiRequest = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid diagnostic request: {error}")))?;
        let report = write_diagnostic_report(&DiagnosticRequest {
            output_path: request.output_path,
            platform: request.platform,
            app_version: request.app_version,
            dictionary_path: engine.backend.dictionary_path.clone(),
            settings_path: request.settings_path,
            user_data_path: engine.backend.user_data_path.clone(),
            log_paths: request.log_paths,
        })
        .map_err(|error| FfiError::runtime(format!("failed to write diagnostics: {error:#}")))?;
        write_json_buffer(out_json, &report)
    })
}

/// Releases a buffer returned by this library.
///
/// # Safety
/// `buffer` must be empty or an unmodified buffer returned by WireType. It
/// must be released exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wiretype_buffer_free(buffer: WireTypeBuffer) {
    if !buffer.data.is_null() {
        unsafe {
            drop(Vec::from_raw_parts(
                buffer.data,
                buffer.length,
                buffer.capacity,
            ));
        }
    }
}

fn user_text_action(
    engine: *const WireTypeEngine,
    text_json: *const u8,
    text_length: usize,
    out_error: *mut WireTypeBuffer,
    suppress: bool,
) -> i32 {
    ffi_guard(out_error, || {
        let engine = unsafe { required_ref(engine, "engine")? };
        let input = unsafe { required_bytes(text_json, text_length, "text_json")? };
        let text: String = serde_json::from_slice(input)
            .map_err(|error| FfiError::invalid(format!("invalid text JSON: {error}")))?;
        if suppress {
            engine.backend.user_data.suppress_candidate(&text);
        } else {
            engine.backend.user_data.restore_candidate(&text);
        }
        Ok(())
    })
}

#[derive(Debug)]
struct FfiError {
    status: i32,
    message: String,
}

impl FfiError {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            status: WIRETYPE_STATUS_INVALID_ARGUMENT,
            message: message.into(),
        }
    }

    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: WIRETYPE_STATUS_ERROR,
            message: message.into(),
        }
    }
}

fn ffi_guard(
    out_error: *mut WireTypeBuffer,
    operation: impl FnOnce() -> Result<(), FfiError>,
) -> i32 {
    clear_output_buffer(out_error);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation)) {
        Ok(Ok(())) => WIRETYPE_STATUS_OK,
        Ok(Err(error)) => {
            let _ = write_buffer(out_error, error.message.into_bytes());
            error.status
        }
        Err(_) => {
            let _ = write_buffer(out_error, b"WireType internal panic".to_vec());
            WIRETYPE_STATUS_PANIC
        }
    }
}

fn write_json_buffer(
    out_buffer: *mut WireTypeBuffer,
    value: &impl serde::Serialize,
) -> Result<(), FfiError> {
    let data = serde_json::to_vec(value)
        .map_err(|error| FfiError::runtime(format!("failed to serialize JSON: {error}")))?;
    write_buffer(out_buffer, data)
}

fn write_buffer(out_buffer: *mut WireTypeBuffer, mut data: Vec<u8>) -> Result<(), FfiError> {
    if out_buffer.is_null() {
        return Err(FfiError::invalid("output buffer is null"));
    }
    let buffer = WireTypeBuffer {
        data: data.as_mut_ptr(),
        length: data.len(),
        capacity: data.capacity(),
    };
    std::mem::forget(data);
    unsafe {
        *out_buffer = buffer;
    }
    Ok(())
}

fn clear_output_buffer(out_buffer: *mut WireTypeBuffer) {
    if !out_buffer.is_null() {
        unsafe {
            *out_buffer = WireTypeBuffer::default();
        }
    }
}

unsafe fn required_path(pointer: *const c_char, name: &str) -> Result<PathBuf, FfiError> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    let value = unsafe { CStr::from_ptr(pointer) }
        .to_str()
        .map_err(|error| FfiError::invalid(format!("{name} is not UTF-8: {error}")))?;
    Ok(PathBuf::from(value))
}

unsafe fn required_ref<'a, T>(pointer: *const T, name: &str) -> Result<&'a T, FfiError> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    Ok(unsafe { &*pointer })
}

unsafe fn required_bytes<'a>(
    pointer: *const u8,
    length: usize,
    name: &str,
) -> Result<&'a [u8], FfiError> {
    if pointer.is_null() {
        return Err(FfiError::invalid(format!("{name} is null")));
    }
    Ok(unsafe { slice::from_raw_parts(pointer, length) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::time::{SystemTime, UNIX_EPOCH};
    use wiretype_core::{QueryCandidate, QueryOptions, QueryResult};

    struct MockSource;

    impl CandidateSource for MockSource {
        fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
            vec![QueryResult {
                candidate: QueryCandidate {
                    stable_id: 0,
                    text: "测试".to_owned(),
                    code: format!("{query}x"),
                    initials_length: query.len(),
                    kind: "phrase".to_owned(),
                    frequency: 1,
                    tier: "core".to_owned(),
                    script_class: "common".to_owned(),
                    source: "test".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: String::new(),
                },
                skip_cost: 0,
                wildcard_cost: 0,
                remaining_code_length: 1,
                segment_rank: 0,
                personalization_score: 0,
            }]
            .into_iter()
            .take(options.limit)
            .collect()
        }

        fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
            if text != "测试" {
                return Vec::new();
            }
            vec![
                QueryCandidate {
                    stable_id: 30,
                    text: text.to_owned(),
                    code: "csu".to_owned(),
                    initials_length: 2,
                    kind: "phrase".to_owned(),
                    frequency: 1,
                    tier: "core".to_owned(),
                    script_class: "common".to_owned(),
                    source: "user".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: "private".to_owned(),
                },
                QueryCandidate {
                    stable_id: 20,
                    text: text.to_owned(),
                    code: "csx".to_owned(),
                    initials_length: 2,
                    kind: "phrase".to_owned(),
                    frequency: 1,
                    tier: "core".to_owned(),
                    script_class: "common".to_owned(),
                    source: "system-alias".to_owned(),
                    is_primary: false,
                    match_cost: 0,
                    explanation: "alias".to_owned(),
                },
                QueryCandidate {
                    stable_id: 10,
                    text: text.to_owned(),
                    code: "cs".to_owned(),
                    initials_length: 2,
                    kind: "phrase".to_owned(),
                    frequency: 1,
                    tier: "core".to_owned(),
                    script_class: "common".to_owned(),
                    source: "system-primary".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: "primary".to_owned(),
                },
            ]
        }
    }

    #[test]
    fn abi_session_roundtrip_and_buffer_free_work() {
        let engine = Box::into_raw(Box::new(WireTypeEngine {
            backend: Arc::new(EngineBackend {
                source: Box::new(MockSource),
                user_data: UserData::disabled(),
                user_data_warning: None,
                dictionary_path: PathBuf::new(),
                user_data_path: None,
            }),
        }));
        let mut session = ptr::null_mut();
        let mut error = WireTypeBuffer::default();
        assert_eq!(
            unsafe { wiretype_session_create(engine, ptr::null(), 0, &mut session, &mut error) },
            WIRETYPE_STATUS_OK
        );
        let event = br#"{"type":"key","event":{"key":{"character":"c"}}}"#;
        let mut output = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_session_handle_json(
                    session,
                    event.as_ptr(),
                    event.len(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let json = unsafe { slice::from_raw_parts(output.data, output.length) };
        let value: serde_json::Value = serde_json::from_slice(json).unwrap();
        assert_eq!(value["preedit"]["text"], "c");
        unsafe {
            wiretype_buffer_free(output);
            wiretype_session_destroy(session);
            wiretype_engine_destroy(engine);
        }
    }

    #[test]
    fn invalid_json_returns_owned_error() {
        let engine = Box::into_raw(Box::new(WireTypeEngine {
            backend: Arc::new(EngineBackend {
                source: Box::new(MockSource),
                user_data: UserData::disabled(),
                user_data_warning: None,
                dictionary_path: PathBuf::new(),
                user_data_path: None,
            }),
        }));
        let mut session = ptr::null_mut();
        let mut error = WireTypeBuffer::default();
        unsafe {
            wiretype_session_create(engine, ptr::null(), 0, &mut session, &mut error);
        }
        let invalid = b"{";
        let mut output = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_session_handle_json(
                    session,
                    invalid.as_ptr(),
                    invalid.len(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_INVALID_ARGUMENT
        );
        assert!(!error.data.is_null());
        unsafe {
            wiretype_buffer_free(error);
            wiretype_session_destroy(session);
            wiretype_engine_destroy(engine);
        }
    }

    #[test]
    fn settings_ffi_loads_saves_normalizes_and_resets() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "wiretype-ffi-settings-{}-{unique}.json",
            std::process::id()
        ));
        let path_c = CString::new(path.to_string_lossy().as_bytes()).unwrap();
        let mut output = WireTypeBuffer::default();
        let mut error = WireTypeBuffer::default();

        assert_eq!(
            unsafe { wiretype_settings_load_json(path_c.as_ptr(), &mut output, &mut error) },
            WIRETYPE_STATUS_OK
        );
        let loaded: serde_json::Value = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(loaded["settings"]["schemaVersion"], 1);
        unsafe { wiretype_buffer_free(output) };

        let settings = br#"{
            "schemaVersion":1,
            "engine":{"page_size":99,"maximum_candidates":2},
            "pageKeys":"brackets"
        }"#;
        output = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_settings_save_json(
                    path_c.as_ptr(),
                    settings.as_ptr(),
                    settings.len(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let saved: ProductSettings = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(saved.engine.page_size, 10);
        assert_eq!(saved.engine.maximum_candidates, 10);
        assert_eq!(saved.page_keys, wiretype_settings::PageKeyBinding::Brackets);
        unsafe { wiretype_buffer_free(output) };

        output = WireTypeBuffer::default();
        assert_eq!(
            unsafe { wiretype_settings_reset_json(path_c.as_ptr(), &mut output, &mut error) },
            WIRETYPE_STATUS_OK
        );
        let reset: ProductSettings = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(reset, ProductSettings::default());
        unsafe { wiretype_buffer_free(output) };

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_file_name(format!(
            "{}.backup",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn diagnostics_ffi_writes_a_privacy_preserving_report() {
        let engine = Box::into_raw(Box::new(WireTypeEngine {
            backend: Arc::new(EngineBackend {
                source: Box::new(MockSource),
                user_data: UserData::disabled(),
                user_data_warning: None,
                dictionary_path: PathBuf::from("missing-test-dictionary.wtd"),
                user_data_path: None,
            }),
        }));
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let output_path = std::env::temp_dir().join(format!(
            "wiretype-ffi-diagnostics-{}-{unique}.json",
            std::process::id()
        ));
        let request = serde_json::json!({
            "outputPath": output_path,
            "settingsPath": null,
            "platform": "test",
            "appVersion": "0.1.0",
            "logPaths": []
        });
        let input = serde_json::to_vec(&request).unwrap();
        let mut output = WireTypeBuffer::default();
        let mut error = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_engine_write_diagnostics_json(
                    engine,
                    input.as_ptr(),
                    input.len(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let report: serde_json::Value = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(report["privacy"]["containsInputText"], false);
        assert_eq!(report["privacy"]["containsUserPhraseText"], false);
        assert!(output_path.exists());
        unsafe {
            wiretype_buffer_free(output);
            wiretype_engine_destroy(engine);
        }
        let _ = std::fs::remove_file(output_path);
    }

    #[test]
    fn system_candidate_ffi_filters_user_entries_and_orders_recommendations() {
        let engine = Box::into_raw(Box::new(WireTypeEngine {
            backend: Arc::new(EngineBackend {
                source: Box::new(MockSource),
                user_data: UserData::disabled(),
                user_data_warning: None,
                dictionary_path: PathBuf::new(),
                user_data_path: None,
            }),
        }));
        let input = serde_json::to_vec("测试").unwrap();
        let mut output = WireTypeBuffer::default();
        let mut error = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_engine_system_candidates_for_text_json(
                    engine,
                    input.as_ptr(),
                    input.len(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let candidates: Vec<QueryCandidate> = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.code.as_str())
                .collect::<Vec<_>>(),
            ["cs", "csx"]
        );
        assert!(
            candidates
                .iter()
                .all(|candidate| candidate.source != "user")
        );
        unsafe {
            wiretype_buffer_free(output);
            wiretype_engine_destroy(engine);
        }
    }

    #[test]
    fn dictionary_store_ffi_installs_and_resolves_a_valid_wtd() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiretype-ffi-dictionary-store-{}-{unique}",
            std::process::id()
        ));
        let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/wiretype-v1.wtd")
            .canonicalize()
            .expect("the checked-in runtime dictionary is required for the FFI test");
        let root_c = CString::new(root.to_string_lossy().as_bytes()).unwrap();
        let bundled_c = CString::new(bundled.to_string_lossy().as_bytes()).unwrap();
        let mut output = WireTypeBuffer::default();
        let mut error = WireTypeBuffer::default();

        assert_eq!(
            unsafe {
                wiretype_dictionary_active_path_json(
                    root_c.as_ptr(),
                    bundled_c.as_ptr(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let fallback: PathBuf = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(fallback, bundled);
        unsafe { wiretype_buffer_free(output) };

        output = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_dictionary_install_json(
                    root_c.as_ptr(),
                    bundled_c.as_ptr(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let installed: serde_json::Value = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        let installed_path = PathBuf::from(installed["path"].as_str().unwrap());
        assert!(installed_path.starts_with(&root));
        assert!(installed_path.is_file());
        assert_eq!(installed["validation"]["scheme_version"], 1);
        unsafe { wiretype_buffer_free(output) };

        output = WireTypeBuffer::default();
        assert_eq!(
            unsafe {
                wiretype_dictionary_active_path_json(
                    root_c.as_ptr(),
                    bundled_c.as_ptr(),
                    &mut output,
                    &mut error,
                )
            },
            WIRETYPE_STATUS_OK
        );
        let active: PathBuf = unsafe {
            serde_json::from_slice(slice::from_raw_parts(output.data, output.length)).unwrap()
        };
        assert_eq!(active, installed_path);
        unsafe { wiretype_buffer_free(output) };

        output = WireTypeBuffer::default();
        assert_eq!(
            unsafe { wiretype_dictionary_rollback_json(root_c.as_ptr(), &mut output, &mut error) },
            WIRETYPE_STATUS_ERROR
        );
        let message = unsafe {
            std::str::from_utf8(slice::from_raw_parts(error.data, error.length)).unwrap()
        };
        assert!(message.contains("no previous runtime dictionary"));
        unsafe { wiretype_buffer_free(error) };

        let _ = std::fs::remove_dir_all(root);
    }
}
