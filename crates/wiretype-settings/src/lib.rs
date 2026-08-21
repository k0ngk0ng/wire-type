use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use wiretype_core::EngineSettings;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageKeyBinding {
    #[default]
    PageUpPageDown,
    MinusEquals,
    Brackets,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToggleShortcut {
    #[default]
    #[serde(alias = "control-backquote")]
    Control,
    Shift,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateTheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProductSettings {
    pub schema_version: u32,
    pub engine: EngineSettings,
    pub page_keys: PageKeyBinding,
    pub toggle_shortcut: ToggleShortcut,
    pub candidate_theme: CandidateTheme,
    pub show_code_hints: bool,
    pub boundary_key_enabled: bool,
    pub tutorial_dismissed: bool,
}

impl Default for ProductSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            engine: EngineSettings::default(),
            page_keys: PageKeyBinding::PageUpPageDown,
            toggle_shortcut: ToggleShortcut::Control,
            candidate_theme: CandidateTheme::System,
            show_code_hints: true,
            boundary_key_enabled: false,
            tutorial_dismissed: false,
        }
    }
}

impl ProductSettings {
    pub fn normalized(mut self) -> Self {
        self.schema_version = SETTINGS_SCHEMA_VERSION;
        self.engine = self.engine.normalized();
        self
    }
}

#[derive(Clone, Debug)]
pub struct SettingsLoad {
    pub settings: ProductSettings,
    pub warning: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> SettingsLoad {
        if !self.path.exists() {
            return SettingsLoad {
                settings: ProductSettings::default(),
                warning: None,
            };
        }
        match self.load_strict() {
            Ok(settings) => SettingsLoad {
                settings,
                warning: None,
            },
            Err(error) => SettingsLoad {
                settings: ProductSettings::default(),
                warning: Some(format!("settings were ignored: {error}")),
            },
        }
    }

    pub fn load_strict(&self) -> Result<ProductSettings> {
        let bytes = fs::read(&self.path)
            .with_context(|| format!("failed to read {}", self.path.display()))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("failed to parse {}", self.path.display()))?;
        let version = value
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        ensure!(
            version <= u64::from(SETTINGS_SCHEMA_VERSION),
            "unsupported settings schema {version}"
        );
        let settings = if version == 0 {
            migrate_legacy(value)?
        } else {
            serde_json::from_value(value)?
        };
        Ok(ProductSettings::normalized(settings))
    }

    pub fn save(&self, settings: &ProductSettings) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let settings = settings.clone().normalized();
        let bytes = serde_json::to_vec_pretty(&settings)?;
        let file_name = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .context("settings path has no UTF-8 file name")?;
        let temporary = self
            .path
            .with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
        let backup = self.path.with_file_name(format!("{file_name}.backup"));
        let result = (|| -> Result<()> {
            let mut file = File::create(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            if self.path.exists() {
                fs::copy(&self.path, &backup)?;
                File::options().write(true).open(&backup)?.sync_all()?;
            }
            replace_file(&temporary, &self.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    pub fn update(&self, update: impl FnOnce(&mut ProductSettings)) -> Result<ProductSettings> {
        let mut settings = self.load_strict().unwrap_or_default();
        update(&mut settings);
        settings = settings.normalized();
        self.save(&settings)?;
        Ok(settings)
    }

    pub fn reset(&self) -> Result<ProductSettings> {
        let settings = ProductSettings::default();
        self.save(&settings)?;
        Ok(settings)
    }
}

fn migrate_legacy(value: serde_json::Value) -> Result<ProductSettings> {
    if let Some(engine) = value.get("engine") {
        let mut settings = ProductSettings {
            engine: serde_json::from_value(engine.clone())?,
            ..ProductSettings::default()
        };
        if let Some(value) = value
            .get("showCodeHints")
            .and_then(serde_json::Value::as_bool)
        {
            settings.show_code_hints = value;
        }
        return Ok(settings);
    }
    let engine: EngineSettings = serde_json::from_value(value)?;
    Ok(ProductSettings {
        engine,
        ..ProductSettings::default()
    })
}

#[cfg(not(windows))]
fn replace_file(temporary: &Path, destination: &Path) -> Result<()> {
    fs::rename(temporary, destination).with_context(|| {
        format!(
            "failed to replace {} with {}",
            destination.display(),
            temporary.display()
        )
    })
}

#[cfg(windows)]
fn replace_file(temporary: &Path, destination: &Path) -> Result<()> {
    if destination.exists() {
        fs::remove_file(destination)?;
    }
    fs::rename(temporary, destination).with_context(|| {
        format!(
            "failed to replace {} with {}",
            destination.display(),
            temporary.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn settings_round_trip_and_create_backup() {
        let path = temporary_path("roundtrip");
        let store = SettingsStore::new(&path);
        let mut settings = ProductSettings::default();
        settings.engine.page_size = 5;
        store.save(&settings).unwrap();
        settings.engine.page_size = 7;
        store.save(&settings).unwrap();
        assert_eq!(store.load_strict().unwrap().engine.page_size, 7);
        assert!(
            path.with_file_name(format!(
                "{}.backup",
                path.file_name().unwrap().to_string_lossy()
            ))
            .exists()
        );
        cleanup(&path);
    }

    #[test]
    fn legacy_engine_settings_migrate_and_invalid_settings_degrade() {
        let path = temporary_path("migration");
        fs::write(&path, br#"{"page_size":4,"maximum_candidates":40}"#).unwrap();
        let store = SettingsStore::new(&path);
        let loaded = store.load();
        assert_eq!(loaded.settings.engine.page_size, 4);
        assert!(loaded.warning.is_none());
        fs::write(&path, b"not json").unwrap();
        let loaded = store.load();
        assert_eq!(loaded.settings, ProductSettings::default());
        assert!(loaded.warning.is_some());
        cleanup(&path);
    }

    #[test]
    fn settings_are_normalized_before_persistence() {
        let path = temporary_path("normalized");
        let store = SettingsStore::new(&path);
        let mut settings = ProductSettings::default();
        settings.engine.page_size = 99;
        settings.engine.maximum_candidates = 1;
        store.save(&settings).unwrap();
        let loaded = store.load_strict().unwrap();
        assert_eq!(loaded.engine.page_size, 10);
        assert_eq!(loaded.engine.maximum_candidates, 10);
        cleanup(&path);
    }

    #[test]
    fn legacy_control_backquote_setting_migrates_to_control_tap() {
        let settings: ProductSettings =
            serde_json::from_str(r#"{"schemaVersion":1,"toggleShortcut":"control-backquote"}"#)
                .unwrap();
        assert_eq!(settings.toggle_shortcut, ToggleShortcut::Control);
        assert_eq!(
            serde_json::to_value(settings).unwrap()["toggleShortcut"],
            "control"
        );
        assert_eq!(
            ProductSettings::default().toggle_shortcut,
            ToggleShortcut::Control
        );
    }

    fn temporary_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "wiretype-settings-{label}-{}-{}.json",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn cleanup(path: &Path) {
        let _ = fs::remove_file(path);
        if let Some(file_name) = path.file_name() {
            let _ = fs::remove_file(
                path.with_file_name(format!("{}.backup", file_name.to_string_lossy())),
            );
        }
    }
}
