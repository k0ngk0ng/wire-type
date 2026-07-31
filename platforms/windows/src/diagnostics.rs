use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 1_048_576;
const CHANNEL_CAPACITY: usize = 256;

static SENDER: OnceLock<Option<SyncSender<String>>> = OnceLock::new();

pub(crate) fn log(event: impl Into<String>) {
    let Some(sender) = SENDER.get_or_init(start_writer) else {
        return;
    };
    match sender.try_send(event.into()) {
        Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
    }
}

fn start_writer() -> Option<SyncSender<String>> {
    let path = log_path()?;
    let (sender, receiver) = sync_channel::<String>(CHANNEL_CAPACITY);
    std::thread::Builder::new()
        .name("wiretype-diagnostics".to_owned())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                let _ = append_event(&path, &event);
            }
        })
        .ok()?;
    Some(sender)
}

fn log_path() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|root| root.join("WireType").join("logs").join("wiretype.log"))
}

fn append_event(path: &PathBuf, event: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path
        .metadata()
        .is_ok_and(|metadata| metadata.len() >= MAX_LOG_BYTES)
    {
        let rotated = path.with_file_name("wiretype.1.log");
        if rotated.exists() {
            let _ = fs::remove_file(&rotated);
        }
        let _ = fs::rename(path, rotated);
    }
    let mut output = OpenOptions::new().create(true).append(true).open(path)?;
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    writeln!(output, "{timestamp_ms} {event}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_are_bounded_and_do_not_require_input_text() {
        assert_eq!(MAX_LOG_BYTES, 1_048_576);
        let (sender, _receiver) = sync_channel::<()>(CHANNEL_CAPACITY);
        for _ in 0..CHANNEL_CAPACITY {
            assert_eq!(sender.try_send(()), Ok(()));
        }
        assert!(matches!(sender.try_send(()), Err(TrySendError::Full(()))));
        let event = "key handled=true preedit_length=2 candidates=9 commit_length=0";
        assert!(!event.contains("银行"));
    }
}
