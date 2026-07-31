use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{RuntimeDictionary, RuntimeValidation};

pub const DICTIONARY_STORE_SCHEMA_VERSION: u32 = 1;
const MANIFEST_FILE: &str = "current.json";
const BACKUP_MANIFEST_FILE: &str = "current.backup.json";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryManifest {
    pub schema_version: u32,
    pub current: String,
    pub previous: Option<String>,
    pub installed_at_ms: u128,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryInstallResult {
    pub path: PathBuf,
    pub sha256: String,
    pub previous: Option<PathBuf>,
    pub validation: RuntimeValidation,
}

#[derive(Clone, Debug)]
pub struct DictionaryStore {
    root: PathBuf,
}

impl DictionaryStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn install(&self, source: &Path) -> Result<DictionaryInstallResult> {
        let source_validation = RuntimeDictionary::open(source)?.validation();
        let sha256 = sha256_file(source)?;
        let file_name = format!("wiretype-{sha256}.wtd");
        let destination = self.root.join(&file_name);
        fs::create_dir_all(&self.root)
            .with_context(|| format!("failed to create {}", self.root.display()))?;

        if !destination.exists() {
            let temporary = self
                .root
                .join(format!(".{file_name}.tmp-{}", std::process::id()));
            let result = (|| -> Result<()> {
                fs::copy(source, &temporary).with_context(|| {
                    format!(
                        "failed to stage dictionary {} as {}",
                        source.display(),
                        temporary.display()
                    )
                })?;
                File::options().write(true).open(&temporary)?.sync_all()?;
                let staged = RuntimeDictionary::open(&temporary)?.validation();
                ensure!(
                    staged.checksum_sha256 == source_validation.checksum_sha256
                        && staged.file_size == source_validation.file_size
                        && staged.scheme_version == source_validation.scheme_version,
                    "staged runtime dictionary differs from source"
                );
                fs::rename(&temporary, &destination).with_context(|| {
                    format!("failed to publish dictionary {}", destination.display())
                })?;
                Ok(())
            })();
            if result.is_err() {
                let _ = fs::remove_file(&temporary);
            }
            result?;
        }

        let validation = RuntimeDictionary::open(&destination)?.validation();
        let existing = self.read_manifest(MANIFEST_FILE).ok();
        let previous_name = existing
            .as_ref()
            .and_then(|manifest| (manifest.current != file_name).then(|| manifest.current.clone()));
        let previous = previous_name.as_ref().map(|name| self.root.join(name));
        let manifest = DictionaryManifest {
            schema_version: DICTIONARY_STORE_SCHEMA_VERSION,
            current: file_name,
            previous: previous_name.or_else(|| existing.and_then(|manifest| manifest.previous)),
            installed_at_ms: now_ms(),
        };
        self.write_manifest(&manifest)?;

        Ok(DictionaryInstallResult {
            path: destination,
            sha256,
            previous,
            validation,
        })
    }

    pub fn install_in_background(
        &self,
        source: PathBuf,
    ) -> JoinHandle<Result<DictionaryInstallResult>> {
        let store = self.clone();
        thread::Builder::new()
            .name("wiretype-dictionary-update".to_owned())
            .spawn(move || store.install(&source))
            .expect("failed to start dictionary update thread")
    }

    pub fn active_path(&self, bundled_fallback: &Path) -> Result<PathBuf> {
        for manifest_name in [MANIFEST_FILE, BACKUP_MANIFEST_FILE] {
            if let Ok(manifest) = self.read_manifest(manifest_name) {
                for file_name in [Some(manifest.current), manifest.previous]
                    .into_iter()
                    .flatten()
                {
                    let path = self.root.join(file_name);
                    if RuntimeDictionary::open(&path).is_ok() {
                        return Ok(path);
                    }
                }
            }
        }
        RuntimeDictionary::open(bundled_fallback).with_context(|| {
            format!(
                "managed and bundled dictionaries are unavailable; bundled path is {}",
                bundled_fallback.display()
            )
        })?;
        Ok(bundled_fallback.to_owned())
    }

    pub fn rollback(&self) -> Result<PathBuf> {
        let mut manifest = self.read_manifest(MANIFEST_FILE)?;
        let previous = manifest
            .previous
            .clone()
            .context("no previous runtime dictionary is available")?;
        let previous_path = self.root.join(&previous);
        RuntimeDictionary::open(&previous_path).with_context(|| {
            format!("previous dictionary {} is invalid", previous_path.display())
        })?;
        manifest.previous = Some(std::mem::replace(&mut manifest.current, previous));
        manifest.installed_at_ms = now_ms();
        self.write_manifest(&manifest)?;
        Ok(previous_path)
    }

    pub fn manifest(&self) -> Result<DictionaryManifest> {
        self.read_manifest(MANIFEST_FILE)
    }

    fn read_manifest(&self, file_name: &str) -> Result<DictionaryManifest> {
        let path = self.root.join(file_name);
        let manifest: DictionaryManifest = serde_json::from_slice(
            &fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?,
        )
        .with_context(|| format!("failed to parse {}", path.display()))?;
        ensure!(
            manifest.schema_version == DICTIONARY_STORE_SCHEMA_VERSION,
            "unsupported dictionary store schema {}",
            manifest.schema_version
        );
        validate_file_name(&manifest.current)?;
        if let Some(previous) = &manifest.previous {
            validate_file_name(previous)?;
        }
        Ok(manifest)
    }

    fn write_manifest(&self, manifest: &DictionaryManifest) -> Result<()> {
        fs::create_dir_all(&self.root)?;
        let manifest_path = self.root.join(MANIFEST_FILE);
        let backup_path = self.root.join(BACKUP_MANIFEST_FILE);
        let temporary = self
            .root
            .join(format!(".{MANIFEST_FILE}.tmp-{}", std::process::id()));
        let result = (|| -> Result<()> {
            let bytes = serde_json::to_vec_pretty(manifest)?;
            let mut file = File::create(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            if manifest_path.exists() {
                fs::copy(&manifest_path, &backup_path)?;
                File::options().write(true).open(&backup_path)?.sync_all()?;
            }
            replace_manifest(&temporary, &manifest_path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

fn validate_file_name(file_name: &str) -> Result<()> {
    let path = Path::new(file_name);
    if path.components().count() != 1
        || path.file_name().and_then(|name| name.to_str()) != Some(file_name)
    {
        bail!("dictionary manifest contains an unsafe file name")
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut input = BufReader::new(
        File::open(path).with_context(|| format!("failed to open {}", path.display()))?,
    );
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[cfg(not(windows))]
fn replace_manifest(temporary: &Path, destination: &Path) -> Result<()> {
    fs::rename(temporary, destination).with_context(|| {
        format!(
            "failed to replace manifest {} with {}",
            destination.display(),
            temporary.display()
        )
    })
}

#[cfg(windows)]
fn replace_manifest(temporary: &Path, destination: &Path) -> Result<()> {
    if destination.exists() {
        fs::remove_file(destination)?;
    }
    fs::rename(temporary, destination).with_context(|| {
        format!(
            "failed to replace manifest {} with {}",
            destination.display(),
            temporary.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::compile_runtime_dictionary;
    use wiretype_core::QueryCandidate;

    fn candidate(stable_id: usize, text: &str, code: &str) -> QueryCandidate {
        QueryCandidate {
            stable_id,
            text: text.to_owned(),
            code: code.to_owned(),
            initials_length: 1,
            kind: "character".to_owned(),
            frequency: 10,
            tier: "single".to_owned(),
            script_class: "common".to_owned(),
            source: "test".to_owned(),
            is_primary: true,
            match_cost: 0,
            explanation: "test".to_owned(),
        }
    }

    #[test]
    fn installs_rolls_back_and_recovers_from_a_damaged_current_file() {
        let root = temporary_path("store");
        let source_one = temporary_path("source-one");
        let source_two = temporary_path("source-two");
        compile_runtime_dictionary(&source_one, 4, &[candidate(0, "月", "yue")]).unwrap();
        compile_runtime_dictionary(&source_two, 4, &[candidate(0, "明", "mry")]).unwrap();

        let store = DictionaryStore::new(&root);
        let first = store.install(&source_one).unwrap();
        let second = store.install(&source_two).unwrap();
        assert_eq!(store.active_path(&source_one).unwrap(), second.path);
        fs::write(&second.path, b"damaged").unwrap();
        assert_eq!(store.active_path(&source_one).unwrap(), first.path);
        assert_eq!(store.rollback().unwrap(), first.path);

        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(source_one);
        let _ = fs::remove_file(source_two);
    }

    fn temporary_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "wiretype-{label}-{}-{}",
            std::process::id(),
            now_ms()
        ))
    }
}
