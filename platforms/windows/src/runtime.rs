use std::env;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::core::{Error, Result};
use wiretype_dictionary::{DictionaryStore, RuntimeDictionary};
use wiretype_settings::{ProductSettings, SettingsStore};
use wiretype_user_data::{LearningSource, UserData};

pub(crate) type CandidateBackend = LearningSource<RuntimeDictionary>;

static BACKEND: OnceLock<std::result::Result<Arc<CandidateBackend>, String>> = OnceLock::new();

pub(crate) fn backend(module: HMODULE) -> Result<Arc<CandidateBackend>> {
    match BACKEND.get_or_init(|| load_backend(module)) {
        Ok(backend) => Ok(Arc::clone(backend)),
        Err(message) => {
            crate::diagnostics::log("runtime load_failed");
            Err(Error::new(E_FAIL, message))
        }
    }
}

fn load_backend(module: HMODULE) -> std::result::Result<Arc<CandidateBackend>, String> {
    let module_path = crate::registration::module_file_path(module)
        .map_err(|error| format!("cannot locate WireType DLL: {error}"))?;
    let install_directory = module_path
        .parent()
        .ok_or_else(|| "WireType DLL path has no parent directory".to_owned())?;
    let bundled_dictionary = install_directory.join("wiretype-v1.wtd");
    let dictionary_path = managed_dictionary_path(&bundled_dictionary)?;
    let dictionary = RuntimeDictionary::open(&dictionary_path).map_err(|error| {
        format!(
            "cannot load runtime dictionary {}: {error}",
            dictionary_path.display()
        )
    })?;

    let user_data = user_data_path()
        .and_then(|path| UserData::open(&path).ok())
        .unwrap_or_else(UserData::disabled);
    crate::diagnostics::log(format!(
        "runtime ready candidates={}",
        dictionary.candidate_count()
    ));
    Ok(Arc::new(LearningSource::new(dictionary, user_data)))
}

fn user_data_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|root| root.join("WireType").join("user-v1.sqlite3"))
}

pub(crate) fn settings() -> ProductSettings {
    let Some(local_app_data) = env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return ProductSettings::default();
    };
    let load = SettingsStore::new(local_app_data.join("WireType").join("settings.json")).load();
    if load.warning.is_some() {
        crate::diagnostics::log("settings load_failed_using_defaults");
    }
    load.settings
}

fn managed_dictionary_path(
    bundled_dictionary: &std::path::Path,
) -> std::result::Result<PathBuf, String> {
    let Some(local_app_data) = env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Ok(bundled_dictionary.to_owned());
    };
    let store = DictionaryStore::new(local_app_data.join("WireType").join("dictionaries"));
    store
        .active_path(bundled_dictionary)
        .map_err(|error| format!("cannot resolve active runtime dictionary: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_database_has_a_versioned_stable_name_when_local_app_data_exists() {
        if env::var_os("LOCALAPPDATA").is_some() {
            let path = user_data_path().unwrap();
            assert_eq!(
                path.file_name().and_then(|name| name.to_str()),
                Some("user-v1.sqlite3")
            );
            assert_eq!(
                path.parent()
                    .and_then(|parent| parent.file_name())
                    .and_then(|name| name.to_str()),
                Some("WireType")
            );
        }
    }
}
