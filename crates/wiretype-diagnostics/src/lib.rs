use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wiretype_dictionary::{RuntimeDictionary, RuntimeValidation};
use wiretype_settings::{ProductSettings, SettingsStore};

pub const DIAGNOSTIC_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticRequest {
    pub output_path: PathBuf,
    pub platform: String,
    pub app_version: String,
    pub dictionary_path: PathBuf,
    pub settings_path: Option<PathBuf>,
    pub user_data_path: Option<PathBuf>,
    #[serde(default)]
    pub log_paths: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub diagnostic_schema_version: u32,
    pub generated_at_unix_ms: u64,
    pub app_version: String,
    pub platform: String,
    pub host_os: &'static str,
    pub host_arch: &'static str,
    pub privacy: DiagnosticPrivacy,
    pub dictionary: DictionaryDiagnostic,
    pub settings: SettingsDiagnostic,
    pub user_data: UserDataDiagnostic,
    pub logs: Vec<FileMetadataDiagnostic>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticPrivacy {
    pub contains_input_text: bool,
    pub contains_candidate_text: bool,
    pub contains_user_phrase_text: bool,
    pub contains_selection_queries: bool,
    pub contains_file_paths: bool,
    pub note: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryDiagnostic {
    pub exists: bool,
    pub file_bytes: Option<u64>,
    pub file_sha256: Option<String>,
    pub validation: Option<RuntimeValidation>,
    pub status: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDiagnostic {
    pub exists: bool,
    pub file_bytes: Option<u64>,
    pub load_ok: bool,
    pub value: Option<ProductSettings>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDataDiagnostic {
    pub configured: bool,
    pub exists: bool,
    pub file_bytes: Option<u64>,
    pub open_ok: bool,
    pub schema_version: Option<u32>,
    pub quick_check_ok: Option<bool>,
    pub selection_count: Option<u64>,
    pub user_phrase_count: Option<u64>,
    pub suppressed_candidate_count: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMetadataDiagnostic {
    pub exists: bool,
    pub file_bytes: Option<u64>,
}

pub fn write_diagnostic_report(request: &DiagnosticRequest) -> Result<DiagnosticReport> {
    validate_label("platform", &request.platform)?;
    validate_label("app version", &request.app_version)?;
    ensure!(
        !request.output_path.as_os_str().is_empty(),
        "diagnostic output path is empty"
    );

    let report = build_report(request);
    let mut json = serde_json::to_vec_pretty(&report)?;
    json.push(b'\n');
    atomic_write(&request.output_path, &json)?;
    Ok(report)
}

fn build_report(request: &DiagnosticRequest) -> DiagnosticReport {
    DiagnosticReport {
        diagnostic_schema_version: DIAGNOSTIC_SCHEMA_VERSION,
        generated_at_unix_ms: unix_time_ms(),
        app_version: request.app_version.clone(),
        platform: request.platform.clone(),
        host_os: std::env::consts::OS,
        host_arch: std::env::consts::ARCH,
        privacy: DiagnosticPrivacy {
            contains_input_text: false,
            contains_candidate_text: false,
            contains_user_phrase_text: false,
            contains_selection_queries: false,
            contains_file_paths: false,
            note: "Only settings, version/checksum data, database counts and file sizes are included.",
        },
        dictionary: dictionary_diagnostic(&request.dictionary_path),
        settings: settings_diagnostic(request.settings_path.as_deref()),
        user_data: user_data_diagnostic(request.user_data_path.as_deref()),
        logs: request
            .log_paths
            .iter()
            .map(|path| file_metadata(path))
            .collect(),
    }
}

fn dictionary_diagnostic(path: &Path) -> DictionaryDiagnostic {
    let metadata = fs::metadata(path).ok();
    let exists = metadata.is_some();
    let file_bytes = metadata.as_ref().map(std::fs::Metadata::len);
    let file_sha256 = sha256_file(path).ok();
    match RuntimeDictionary::open(path) {
        Ok(dictionary) => DictionaryDiagnostic {
            exists,
            file_bytes,
            file_sha256,
            validation: Some(dictionary.validation()),
            status: "valid",
        },
        Err(_) => DictionaryDiagnostic {
            exists,
            file_bytes,
            file_sha256,
            validation: None,
            status: if exists { "invalid" } else { "missing" },
        },
    }
}

fn settings_diagnostic(path: Option<&Path>) -> SettingsDiagnostic {
    let Some(path) = path else {
        return SettingsDiagnostic {
            exists: false,
            file_bytes: None,
            load_ok: true,
            value: Some(ProductSettings::default()),
        };
    };
    let metadata = fs::metadata(path).ok();
    if metadata.is_none() {
        return SettingsDiagnostic {
            exists: false,
            file_bytes: None,
            load_ok: true,
            value: Some(ProductSettings::default()),
        };
    }
    match SettingsStore::new(path).load_strict() {
        Ok(value) => SettingsDiagnostic {
            exists: true,
            file_bytes: metadata.map(|value| value.len()),
            load_ok: true,
            value: Some(value),
        },
        Err(_) => SettingsDiagnostic {
            exists: true,
            file_bytes: metadata.map(|value| value.len()),
            load_ok: false,
            value: None,
        },
    }
}

fn user_data_diagnostic(path: Option<&Path>) -> UserDataDiagnostic {
    let Some(path) = path else {
        return UserDataDiagnostic::default();
    };
    let metadata = fs::metadata(path).ok();
    if metadata.is_none() {
        return UserDataDiagnostic {
            configured: true,
            ..UserDataDiagnostic::default()
        };
    }
    let base = UserDataDiagnostic {
        configured: true,
        exists: true,
        file_bytes: metadata.map(|value| value.len()),
        ..UserDataDiagnostic::default()
    };
    let Ok(connection) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return base;
    };
    let schema_version = connection
        .query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))
        .ok();
    if schema_version.is_none() {
        return base;
    }
    let quick_check_ok = connection
        .query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
        .ok()
        .map(|value| value == "ok");
    UserDataDiagnostic {
        open_ok: true,
        schema_version,
        quick_check_ok,
        selection_count: table_count(&connection, "selections"),
        user_phrase_count: table_count(&connection, "user_phrases"),
        suppressed_candidate_count: table_count(&connection, "suppressed_candidates"),
        ..base
    }
}

fn table_count(connection: &Connection, table: &str) -> Option<u64> {
    let sql = match table {
        "selections" => "SELECT COUNT(*) FROM selections",
        "user_phrases" => "SELECT COUNT(*) FROM user_phrases",
        "suppressed_candidates" => "SELECT COUNT(*) FROM suppressed_candidates",
        _ => return None,
    };
    connection.query_row(sql, [], |row| row.get(0)).ok()
}

fn file_metadata(path: &Path) -> FileMetadataDiagnostic {
    let metadata = fs::metadata(path).ok();
    FileMetadataDiagnostic {
        exists: metadata.is_some(),
        file_bytes: metadata.map(|value| value.len()),
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).context("failed to create diagnostic output directory")?;
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("wiretype-diagnostics.json");
    let temporary = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .context("failed to create temporary diagnostic report")?;
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if path.exists() {
            let backup = parent.join(format!("{file_name}.backup"));
            fs::copy(path, &backup).context("failed to back up previous diagnostic report")?;
            fs::remove_file(path).context("failed to replace previous diagnostic report")?;
        }
        fs::rename(&temporary, path).context("failed to publish diagnostic report")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn validate_label(name: &str, value: &str) -> Result<()> {
    ensure!(!value.is_empty(), "{name} is empty");
    ensure!(value.len() <= 64, "{name} is too long");
    ensure!(
        value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')),
        "{name} contains unsupported characters"
    );
    Ok(())
}

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiretype_user_data::{UserData, UserPhrase};

    fn temporary_directory(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "wiretype-diagnostics-{name}-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn report_contains_counts_but_never_personal_text_or_paths() {
        let directory = temporary_directory("privacy");
        let user_path = directory.join("private-user.sqlite3");
        let settings_path = directory.join("settings.json");
        let output_path = directory.join("report.json");
        let secret_phrase = "绝不能出现在诊断包";
        let secret_selection = "私密查询";
        {
            let data = UserData::open(&user_path).unwrap();
            data.upsert_phrase(UserPhrase::new(secret_phrase, "jbn", 1))
                .unwrap();
            data.record_selection(secret_selection, secret_phrase);
            data.flush(std::time::Duration::from_secs(2)).unwrap();
        }
        SettingsStore::new(&settings_path)
            .save(&ProductSettings::default())
            .unwrap();
        let dictionary =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/wiretype-v1.wtd");
        let report = write_diagnostic_report(&DiagnosticRequest {
            output_path: output_path.clone(),
            platform: "test".to_owned(),
            app_version: "0.1.0".to_owned(),
            dictionary_path: dictionary,
            settings_path: Some(settings_path),
            user_data_path: Some(user_path),
            log_paths: vec![directory.join("secret-name.log")],
        })
        .unwrap();
        assert_eq!(report.user_data.user_phrase_count, Some(1));
        assert_eq!(report.user_data.selection_count, Some(1));
        assert!(report.dictionary.validation.is_some());
        let json = fs::read_to_string(output_path).unwrap();
        assert!(!json.contains(secret_phrase));
        assert!(!json.contains(secret_selection));
        assert!(!json.contains(directory.to_string_lossy().as_ref()));
        assert!(!json.contains("secret-name.log"));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn missing_and_corrupt_inputs_produce_a_safe_report() {
        let directory = temporary_directory("corrupt");
        let user_path = directory.join("user.sqlite3");
        fs::write(&user_path, b"not sqlite").unwrap();
        let output_path = directory.join("report.json");
        let report = write_diagnostic_report(&DiagnosticRequest {
            output_path,
            platform: "test".to_owned(),
            app_version: "0.1.0".to_owned(),
            dictionary_path: directory.join("missing.wtd"),
            settings_path: Some(directory.join("missing-settings.json")),
            user_data_path: Some(user_path),
            log_paths: Vec::new(),
        })
        .unwrap();
        assert_eq!(report.dictionary.status, "missing");
        assert!(!report.user_data.open_ok);
        assert!(report.settings.load_ok);
        fs::remove_dir_all(directory).unwrap();
    }
}
