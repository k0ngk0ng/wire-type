use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, ErrorCode, MAIN_DB, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use wiretype_core::{
    CandidateSource, QueryCandidate, QueryOptions, QueryResult, query_match, segment_rank,
    tier_rank,
};

pub const USER_DATA_SCHEMA_VERSION: u32 = 2;
pub const USER_DATA_EXPORT_VERSION: u32 = 2;

const fn default_scheme_version() -> u32 {
    1
}

#[derive(Debug, Error)]
pub enum UserDataError {
    #[error("user database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("user data I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("user data JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported user data version {0}")]
    UnsupportedVersion(u32),
    #[error("user data writer is unavailable: {0}")]
    WriterUnavailable(String),
    #[error("timed out waiting for the user data writer")]
    FlushTimeout,
    #[error("invalid user phrase: {0}")]
    InvalidPhrase(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SelectionRecord {
    pub query: String,
    pub text: String,
    pub count: u64,
    pub last_used_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UserPhrase {
    pub text: String,
    pub code: String,
    pub initials_length: usize,
    pub frequency: i64,
    pub script_class: String,
    #[serde(default = "default_scheme_version")]
    pub scheme_version: u32,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl UserPhrase {
    pub fn new(text: impl Into<String>, code: impl Into<String>, initials_length: usize) -> Self {
        let now = unix_time_ms();
        Self {
            text: text.into(),
            code: code.into(),
            initials_length,
            frequency: 1,
            script_class: "common".to_owned(),
            scheme_version: 1,
            created_at_ms: now,
            updated_at_ms: now,
        }
    }

    fn validate(&self) -> Result<(), UserDataError> {
        if self.text.is_empty() {
            return Err(UserDataError::InvalidPhrase("text is empty".to_owned()));
        }
        if self.code.is_empty()
            || !self
                .code
                .bytes()
                .all(|character| character.is_ascii_lowercase())
        {
            return Err(UserDataError::InvalidPhrase(
                "code must contain lowercase ASCII letters".to_owned(),
            ));
        }
        if self.initials_length == 0 || self.initials_length > self.code.len() {
            return Err(UserDataError::InvalidPhrase(
                "initials length is outside the code".to_owned(),
            ));
        }
        if !matches!(
            self.script_class.as_str(),
            "common" | "simplified" | "traditional" | "ambiguous"
        ) {
            return Err(UserDataError::InvalidPhrase(
                "script class is unsupported".to_owned(),
            ));
        }
        if self.scheme_version == 0 {
            return Err(UserDataError::InvalidPhrase(
                "scheme version must be positive".to_owned(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UserDataExport {
    pub version: u32,
    pub selections: Vec<SelectionRecord>,
    pub phrases: Vec<UserPhrase>,
    pub suppressed_candidates: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct UserModel {
    selections: HashMap<(String, String), SelectionRecord>,
    phrases: HashMap<(String, String), UserPhrase>,
    suppressed: HashSet<String>,
}

impl UserModel {
    fn export(&self) -> UserDataExport {
        let mut selections: Vec<_> = self.selections.values().cloned().collect();
        selections.sort_by(|left, right| {
            left.query
                .cmp(&right.query)
                .then(left.text.cmp(&right.text))
        });
        let mut phrases: Vec<_> = self.phrases.values().cloned().collect();
        phrases.sort_by(|left, right| left.text.cmp(&right.text).then(left.code.cmp(&right.code)));
        let mut suppressed_candidates: Vec<_> = self.suppressed.iter().cloned().collect();
        suppressed_candidates.sort();
        UserDataExport {
            version: USER_DATA_EXPORT_VERSION,
            selections,
            phrases,
            suppressed_candidates,
        }
    }

    fn from_export(export: UserDataExport) -> Result<Self, UserDataError> {
        if export.version == 0 || export.version > USER_DATA_EXPORT_VERSION {
            return Err(UserDataError::UnsupportedVersion(export.version));
        }
        let mut model = Self::default();
        for selection in export.selections {
            model
                .selections
                .insert((selection.query.clone(), selection.text.clone()), selection);
        }
        for phrase in export.phrases {
            phrase.validate()?;
            model
                .phrases
                .insert((phrase.text.clone(), phrase.code.clone()), phrase);
        }
        model.suppressed.extend(export.suppressed_candidates);
        Ok(model)
    }
}

enum WriteEvent {
    Selection {
        query: String,
        text: String,
        timestamp_ms: i64,
    },
    UpsertPhrase(UserPhrase),
    DeletePhrase {
        text: String,
        code: String,
    },
    Suppress {
        text: String,
        timestamp_ms: i64,
    },
    Restore {
        text: String,
    },
    ClearLearning,
    Replace(UserDataExport),
    Clear,
    Barrier(Sender<()>),
    Shutdown,
}

struct UserDataInner {
    database_path: Option<PathBuf>,
    model: RwLock<UserModel>,
    sender: Mutex<Option<Sender<WriteEvent>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    worker_error: Arc<Mutex<Option<String>>>,
}

impl Drop for UserDataInner {
    fn drop(&mut self) {
        if let Ok(sender_slot) = self.sender.get_mut() {
            if let Some(sender) = sender_slot.take() {
                let _ = sender.send(WriteEvent::Shutdown);
            }
        }
        if let Ok(worker_slot) = self.worker.get_mut() {
            if let Some(worker) = worker_slot.take() {
                let _ = worker.join();
            }
        }
    }
}

#[derive(Clone)]
pub struct UserData {
    inner: Arc<UserDataInner>,
}

impl UserData {
    pub fn open(path: &Path) -> Result<Self, UserDataError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(path)?;
        initialize_database(&connection, path)?;
        let model = load_model(&connection)?;
        drop(connection);

        let (sender, receiver) = mpsc::channel();
        let worker_error = Arc::new(Mutex::new(None));
        let worker_path = path.to_owned();
        let worker_error_clone = Arc::clone(&worker_error);
        let worker = thread::Builder::new()
            .name("wiretype-user-data".to_owned())
            .spawn(move || writer_main(worker_path, receiver, worker_error_clone))?;
        Ok(Self {
            inner: Arc::new(UserDataInner {
                database_path: Some(path.to_owned()),
                model: RwLock::new(model),
                sender: Mutex::new(Some(sender)),
                worker: Mutex::new(Some(worker)),
                worker_error,
            }),
        })
    }

    pub fn disabled() -> Self {
        Self {
            inner: Arc::new(UserDataInner {
                database_path: None,
                model: RwLock::new(UserModel::default()),
                sender: Mutex::new(None),
                worker: Mutex::new(None),
                worker_error: Arc::new(Mutex::new(None)),
            }),
        }
    }

    pub fn record_selection(&self, query: &str, text: &str) {
        let timestamp_ms = unix_time_ms();
        if let Ok(mut model) = self.inner.model.write() {
            let record = model
                .selections
                .entry((query.to_owned(), text.to_owned()))
                .or_insert_with(|| SelectionRecord {
                    query: query.to_owned(),
                    text: text.to_owned(),
                    count: 0,
                    last_used_ms: timestamp_ms,
                });
            record.count = record.count.saturating_add(1);
            record.last_used_ms = timestamp_ms;
        }
        self.send(WriteEvent::Selection {
            query: query.to_owned(),
            text: text.to_owned(),
            timestamp_ms,
        });
    }

    pub fn upsert_phrase(&self, mut phrase: UserPhrase) -> Result<(), UserDataError> {
        phrase.validate()?;
        let now = unix_time_ms();
        if phrase.created_at_ms <= 0 {
            phrase.created_at_ms = now;
        }
        phrase.updated_at_ms = now;
        if let Ok(mut model) = self.inner.model.write() {
            model
                .phrases
                .insert((phrase.text.clone(), phrase.code.clone()), phrase.clone());
        }
        self.send(WriteEvent::UpsertPhrase(phrase));
        Ok(())
    }

    pub fn delete_phrase(&self, text: &str, code: &str) {
        if let Ok(mut model) = self.inner.model.write() {
            model.phrases.remove(&(text.to_owned(), code.to_owned()));
        }
        self.send(WriteEvent::DeletePhrase {
            text: text.to_owned(),
            code: code.to_owned(),
        });
    }

    pub fn suppress_candidate(&self, text: &str) {
        let timestamp_ms = unix_time_ms();
        if let Ok(mut model) = self.inner.model.write() {
            model.suppressed.insert(text.to_owned());
        }
        self.send(WriteEvent::Suppress {
            text: text.to_owned(),
            timestamp_ms,
        });
    }

    pub fn restore_candidate(&self, text: &str) {
        if let Ok(mut model) = self.inner.model.write() {
            model.suppressed.remove(text);
        }
        self.send(WriteEvent::Restore {
            text: text.to_owned(),
        });
    }

    pub fn clear(&self) {
        if let Ok(mut model) = self.inner.model.write() {
            *model = UserModel::default();
        }
        self.send(WriteEvent::Clear);
    }

    pub fn clear_learning(&self) {
        if let Ok(mut model) = self.inner.model.write() {
            model.selections.clear();
        }
        self.send(WriteEvent::ClearLearning);
    }

    pub fn export_json(&self) -> Result<String, UserDataError> {
        let export = self
            .inner
            .model
            .read()
            .map(|model| model.export())
            .unwrap_or_else(|poisoned| poisoned.into_inner().export());
        Ok(serde_json::to_string_pretty(&export)?)
    }

    pub fn backup_to(&self, path: &Path) -> Result<(), UserDataError> {
        self.flush(Duration::from_secs(5))?;
        let source_path =
            self.inner.database_path.as_ref().ok_or_else(|| {
                UserDataError::WriterUnavailable("user data is disabled".to_owned())
            })?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(source_path)?;
        connection.backup(MAIN_DB, path, None)?;
        Ok(())
    }

    pub fn import_json(&self, json: &str) -> Result<(), UserDataError> {
        let export: UserDataExport = serde_json::from_str(json)?;
        let model = UserModel::from_export(export.clone())?;
        if let Ok(mut current) = self.inner.model.write() {
            *current = model;
        }
        self.send(WriteEvent::Replace(export));
        Ok(())
    }

    pub fn flush(&self, timeout: Duration) -> Result<(), UserDataError> {
        if let Some(error) = self.worker_error() {
            return Err(UserDataError::WriterUnavailable(error));
        }
        let sender = self
            .inner
            .sender
            .lock()
            .ok()
            .and_then(|sender| sender.as_ref().cloned());
        let Some(sender) = sender else {
            return Ok(());
        };
        let (barrier_sender, barrier_receiver) = mpsc::channel();
        sender
            .send(WriteEvent::Barrier(barrier_sender))
            .map_err(|error| UserDataError::WriterUnavailable(error.to_string()))?;
        barrier_receiver
            .recv_timeout(timeout)
            .map_err(|_| UserDataError::FlushTimeout)?;
        if let Some(error) = self.worker_error() {
            return Err(UserDataError::WriterUnavailable(error));
        }
        Ok(())
    }

    pub fn worker_error(&self) -> Option<String> {
        self.inner
            .worker_error
            .lock()
            .ok()
            .and_then(|error| error.clone())
    }

    fn snapshot_for_query(&self, query: &str, include_learning: bool) -> QuerySnapshot {
        let model = self
            .inner
            .model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = unix_time_ms();
        let scores = if include_learning {
            model
                .selections
                .iter()
                .filter(|((saved_query, _), _)| saved_query == query)
                .map(|((_, text), record)| (text.clone(), selection_score(record, now)))
                .collect()
        } else {
            HashMap::new()
        };
        QuerySnapshot {
            scores,
            phrases: model.phrases.values().cloned().collect(),
            suppressed: model.suppressed.clone(),
        }
    }

    fn phrases_for_text(&self, text: &str) -> Vec<UserPhrase> {
        self.inner
            .model
            .read()
            .map(|model| {
                model
                    .phrases
                    .values()
                    .filter(|phrase| phrase.text == text)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn send(&self, event: WriteEvent) {
        let sender = self
            .inner
            .sender
            .lock()
            .ok()
            .and_then(|sender| sender.as_ref().cloned());
        if let Some(sender) = sender {
            if let Err(error) = sender.send(event) {
                if let Ok(mut worker_error) = self.inner.worker_error.lock() {
                    *worker_error = Some(error.to_string());
                }
            }
        }
    }
}

struct QuerySnapshot {
    scores: HashMap<String, i64>,
    phrases: Vec<UserPhrase>,
    suppressed: HashSet<String>,
}

pub struct LearningSource<S> {
    source: S,
    user_data: UserData,
}

impl<S> LearningSource<S> {
    pub fn new(source: S, user_data: UserData) -> Self {
        Self { source, user_data }
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    pub fn user_data(&self) -> &UserData {
        &self.user_data
    }
}

impl<S: CandidateSource> CandidateSource for LearningSource<S> {
    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        if options.limit == 0 {
            return Vec::new();
        }
        let snapshot = self
            .user_data
            .snapshot_for_query(query, options.personalize);
        let expanded_limit = options.limit.saturating_mul(4).clamp(options.limit, 1_000);
        let expanded_options = QueryOptions {
            limit: expanded_limit,
            ..options
        };
        let mut candidates: Vec<PersonalizedResult> = self
            .source
            .query(query, expanded_options)
            .into_iter()
            .enumerate()
            .map(|(base_rank, result)| {
                let personalization_score = snapshot
                    .scores
                    .get(&result.candidate.text)
                    .copied()
                    .unwrap_or(0);
                PersonalizedResult {
                    result: QueryResult {
                        personalization_score,
                        ..result
                    },
                    base_rank,
                }
            })
            .collect();

        for text in snapshot.scores.keys() {
            for candidate in self.source.candidates_for_text(text) {
                if !candidate_allowed(&candidate, options) {
                    continue;
                }
                let Some(query_match) =
                    query_match(query, &candidate.code, candidate.initials_length)
                else {
                    continue;
                };
                let query_length = query.len();
                candidates.push(PersonalizedResult {
                    base_rank: usize::MAX / 2 + candidate.stable_id,
                    result: QueryResult {
                        remaining_code_length: candidate.code.len().saturating_sub(query_length),
                        segment_rank: segment_rank(query_length, candidate.initials_length),
                        candidate,
                        skip_cost: query_match.skip_cost,
                        wildcard_cost: query_match.wildcard_cost,
                        personalization_score: snapshot.scores.get(text).copied().unwrap_or(0),
                    },
                });
            }
        }

        for phrase in snapshot.phrases {
            if !options.script_mode.allows(&phrase.script_class)
                || options
                    .required_initials_length
                    .is_some_and(|length| phrase.initials_length != length)
            {
                continue;
            }
            let Some(query_match) = query_match(query, &phrase.code, phrase.initials_length) else {
                continue;
            };
            let stable_id = stable_user_id(&phrase.text, &phrase.code);
            let candidate = QueryCandidate {
                stable_id,
                text: phrase.text,
                code: phrase.code,
                initials_length: phrase.initials_length,
                kind: "user-phrase".to_owned(),
                frequency: phrase.frequency,
                tier: "user".to_owned(),
                script_class: phrase.script_class,
                source: "user".to_owned(),
                is_primary: true,
                match_cost: 0,
                explanation: "用户词".to_owned(),
            };
            let personalization_score = snapshot
                .scores
                .get(&candidate.text)
                .copied()
                .unwrap_or(10_000);
            candidates.push(PersonalizedResult {
                base_rank: usize::MAX / 4 + stable_id % (usize::MAX / 4),
                result: QueryResult {
                    remaining_code_length: candidate.code.len().saturating_sub(query.len()),
                    segment_rank: segment_rank(query.len(), candidate.initials_length),
                    candidate,
                    skip_cost: query_match.skip_cost,
                    wildcard_cost: query_match.wildcard_cost,
                    personalization_score,
                },
            });
        }

        candidates.retain(|candidate| {
            !snapshot
                .suppressed
                .contains(&candidate.result.candidate.text)
        });
        candidates.sort_unstable_by(personalized_cmp);
        let mut seen = HashSet::with_capacity(options.limit);
        candidates
            .into_iter()
            .filter(|candidate| seen.insert(candidate.result.candidate.text.clone()))
            .map(|candidate| candidate.result)
            .take(options.limit)
            .collect()
    }

    fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        let mut output = self.source.candidates_for_text(text);
        output.extend(
            self.user_data
                .phrases_for_text(text)
                .into_iter()
                .map(|phrase| QueryCandidate {
                    stable_id: stable_user_id(&phrase.text, &phrase.code),
                    text: phrase.text,
                    code: phrase.code,
                    initials_length: phrase.initials_length,
                    kind: "user-phrase".to_owned(),
                    frequency: phrase.frequency,
                    tier: "user".to_owned(),
                    script_class: phrase.script_class,
                    source: "user".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: "用户词".to_owned(),
                }),
        );
        output
    }

    fn record_selection(&self, query: &str, candidate: &QueryCandidate) {
        self.source.record_selection(query, candidate);
        self.user_data.record_selection(query, &candidate.text);
    }
}

struct PersonalizedResult {
    result: QueryResult,
    base_rank: usize,
}

fn personalized_cmp(left: &PersonalizedResult, right: &PersonalizedResult) -> std::cmp::Ordering {
    let left_candidate = &left.result.candidate;
    let right_candidate = &right.result.candidate;
    (
        left.result.skip_cost,
        left.result.wildcard_cost,
        left_candidate.match_cost,
        tier_rank(&left_candidate.tier),
        Reverse(left.result.personalization_score),
        left.base_rank,
        left.result.remaining_code_length,
        left_candidate.stable_id,
        &left_candidate.code,
    )
        .cmp(&(
            right.result.skip_cost,
            right.result.wildcard_cost,
            right_candidate.match_cost,
            tier_rank(&right_candidate.tier),
            Reverse(right.result.personalization_score),
            right.base_rank,
            right.result.remaining_code_length,
            right_candidate.stable_id,
            &right_candidate.code,
        ))
}

fn candidate_allowed(candidate: &QueryCandidate, options: QueryOptions) -> bool {
    options.script_mode.allows(&candidate.script_class)
        && (candidate.tier != "extended" || options.include_extended)
        && (candidate.tier != "proper-name" || options.include_proper_names)
        && options
            .required_initials_length
            .is_none_or(|length| candidate.initials_length == length)
}

fn selection_score(record: &SelectionRecord, now_ms: i64) -> i64 {
    let count_score = ((record.count as f64 + 1.0).ln() * 20_000.0) as i64;
    let age_days = now_ms.saturating_sub(record.last_used_ms).max(0) as f64 / 86_400_000.0;
    let recency_score = ((-age_days / 30.0).exp() * 10_000.0) as i64;
    count_score.saturating_add(recency_score)
}

fn stable_user_id(text: &str, code: &str) -> usize {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.bytes().chain([0]).chain(code.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    hash as usize
}

fn initialize_database(connection: &Connection, path: &Path) -> Result<(), UserDataError> {
    connection.busy_timeout(Duration::from_secs(2))?;
    connection.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        "#,
    )?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > USER_DATA_SCHEMA_VERSION {
        return Err(UserDataError::UnsupportedVersion(version));
    }
    if version > 0 && version < USER_DATA_SCHEMA_VERSION {
        let backup = migration_backup_path(path, version);
        connection.backup(MAIN_DB, &backup, None)?;
    }
    if version == 0 {
        connection.execute_batch(
            r#"
            BEGIN IMMEDIATE;
            CREATE TABLE selections (
                query TEXT NOT NULL,
                text TEXT NOT NULL,
                count INTEGER NOT NULL CHECK (count >= 0),
                last_used_ms INTEGER NOT NULL,
                PRIMARY KEY (query, text)
            ) WITHOUT ROWID;
            CREATE TABLE user_phrases (
                text TEXT NOT NULL,
                code TEXT NOT NULL,
                initials_length INTEGER NOT NULL,
                frequency INTEGER NOT NULL,
                script_class TEXT NOT NULL,
                scheme_version INTEGER NOT NULL CHECK (scheme_version > 0),
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (text, code)
            ) WITHOUT ROWID;
            CREATE INDEX user_phrases_code_idx ON user_phrases(code);
            CREATE TABLE suppressed_candidates (
                text TEXT PRIMARY KEY,
                updated_at_ms INTEGER NOT NULL
            ) WITHOUT ROWID;
            PRAGMA user_version = 2;
            COMMIT;
            "#,
        )?;
    }
    if version == 1 {
        connection.execute_batch(
            r#"
            BEGIN IMMEDIATE;
            ALTER TABLE user_phrases
                ADD COLUMN scheme_version INTEGER NOT NULL DEFAULT 1
                CHECK (scheme_version > 0);
            PRAGMA user_version = 2;
            COMMIT;
            "#,
        )?;
    }
    Ok(())
}

fn migration_backup_path(path: &Path, version: u32) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "user.sqlite3".to_owned());
    path.with_file_name(format!(
        "{file_name}.backup-v{version}-{}.sqlite3",
        unix_time_ms()
    ))
}

fn load_model(connection: &Connection) -> Result<UserModel, UserDataError> {
    let mut model = UserModel::default();
    {
        let mut statement = connection.prepare(
            "SELECT query, text, count, last_used_ms FROM selections ORDER BY query, text",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SelectionRecord {
                query: row.get(0)?,
                text: row.get(1)?,
                count: row.get(2)?,
                last_used_ms: row.get(3)?,
            })
        })?;
        for row in rows {
            let record = row?;
            model
                .selections
                .insert((record.query.clone(), record.text.clone()), record);
        }
    }
    {
        let mut statement = connection.prepare(
            r#"
            SELECT text, code, initials_length, frequency, script_class,
                   scheme_version, created_at_ms, updated_at_ms
            FROM user_phrases
            ORDER BY text, code
            "#,
        )?;
        let rows = statement.query_map([], |row| {
            Ok(UserPhrase {
                text: row.get(0)?,
                code: row.get(1)?,
                initials_length: row.get(2)?,
                frequency: row.get(3)?,
                script_class: row.get(4)?,
                scheme_version: row.get(5)?,
                created_at_ms: row.get(6)?,
                updated_at_ms: row.get(7)?,
            })
        })?;
        for row in rows {
            let phrase = row?;
            phrase.validate()?;
            model
                .phrases
                .insert((phrase.text.clone(), phrase.code.clone()), phrase);
        }
    }
    {
        let mut statement =
            connection.prepare("SELECT text FROM suppressed_candidates ORDER BY text")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        for row in rows {
            model.suppressed.insert(row?);
        }
    }
    Ok(model)
}

fn writer_main(path: PathBuf, receiver: Receiver<WriteEvent>, error: Arc<Mutex<Option<String>>>) {
    let connection = Connection::open(&path).and_then(|connection| {
        connection.busy_timeout(Duration::from_secs(2))?;
        Ok(connection)
    });
    let connection = match connection {
        Ok(connection) => connection,
        Err(open_error) => {
            if let Ok(mut stored) = error.lock() {
                *stored = Some(open_error.to_string());
            }
            return;
        }
    };
    writer_loop(connection, receiver, error);
}

fn writer_loop(
    mut connection: Connection,
    receiver: Receiver<WriteEvent>,
    error: Arc<Mutex<Option<String>>>,
) {
    let mut pending = VecDeque::new();
    loop {
        if pending.is_empty() {
            let Ok(event) = receiver.recv() else {
                break;
            };
            if matches!(event, WriteEvent::Shutdown) {
                break;
            }
            pending.push_back(event);
        }

        let write_result = apply_write_event(
            &mut connection,
            pending.front().expect("pending event must exist"),
        );
        match write_result {
            Ok(()) => {
                if let Some(WriteEvent::Barrier(sender)) = pending.front() {
                    let _ = sender.send(());
                }
                pending.pop_front();
            }
            Err(write_error) if is_transient_lock_error(&write_error) => {
                match receiver.recv_timeout(Duration::from_millis(25)) {
                    Ok(WriteEvent::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                    Ok(event) => pending.push_back(event),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            Err(write_error) => {
                if let Ok(mut stored) = error.lock() {
                    *stored = Some(write_error.to_string());
                }
                pending.pop_front();
            }
        }
    }
}

fn is_transient_lock_error(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(sqlite_error, _)
            if matches!(sqlite_error.code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

fn apply_write_event(connection: &mut Connection, event: &WriteEvent) -> rusqlite::Result<()> {
    match event {
        WriteEvent::Selection {
            query,
            text,
            timestamp_ms,
        } => {
            connection.execute(
                r#"
                INSERT INTO selections(query, text, count, last_used_ms)
                VALUES (?1, ?2, 1, ?3)
                ON CONFLICT(query, text) DO UPDATE SET
                    count = count + 1,
                    last_used_ms = excluded.last_used_ms
                "#,
                params![query, text, timestamp_ms],
            )?;
        }
        WriteEvent::UpsertPhrase(phrase) => {
            connection.execute(
                r#"
                INSERT INTO user_phrases(
                    text, code, initials_length, frequency, script_class,
                    scheme_version, created_at_ms, updated_at_ms
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ON CONFLICT(text, code) DO UPDATE SET
                    initials_length = excluded.initials_length,
                    frequency = excluded.frequency,
                    script_class = excluded.script_class,
                    scheme_version = excluded.scheme_version,
                    updated_at_ms = excluded.updated_at_ms
                "#,
                params![
                    phrase.text,
                    phrase.code,
                    phrase.initials_length,
                    phrase.frequency,
                    phrase.script_class,
                    phrase.scheme_version,
                    phrase.created_at_ms,
                    phrase.updated_at_ms,
                ],
            )?;
        }
        WriteEvent::DeletePhrase { text, code } => {
            connection.execute(
                "DELETE FROM user_phrases WHERE text = ?1 AND code = ?2",
                params![text, code],
            )?;
        }
        WriteEvent::Suppress { text, timestamp_ms } => {
            connection.execute(
                r#"
                INSERT INTO suppressed_candidates(text, updated_at_ms)
                VALUES (?1, ?2)
                ON CONFLICT(text) DO UPDATE SET updated_at_ms = excluded.updated_at_ms
                "#,
                params![text, timestamp_ms],
            )?;
        }
        WriteEvent::Restore { text } => {
            connection.execute(
                "DELETE FROM suppressed_candidates WHERE text = ?1",
                params![text],
            )?;
        }
        WriteEvent::Clear => {
            let transaction = connection.transaction()?;
            transaction.execute("DELETE FROM selections", [])?;
            transaction.execute("DELETE FROM user_phrases", [])?;
            transaction.execute("DELETE FROM suppressed_candidates", [])?;
            transaction.commit()?;
        }
        WriteEvent::ClearLearning => {
            connection.execute("DELETE FROM selections", [])?;
        }
        WriteEvent::Replace(export) => replace_database(connection, export)?,
        WriteEvent::Barrier(_) | WriteEvent::Shutdown => {}
    }
    Ok(())
}

fn replace_database(connection: &mut Connection, export: &UserDataExport) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute("DELETE FROM selections", [])?;
    transaction.execute("DELETE FROM user_phrases", [])?;
    transaction.execute("DELETE FROM suppressed_candidates", [])?;
    for record in &export.selections {
        transaction.execute(
            "INSERT INTO selections(query, text, count, last_used_ms) VALUES (?1, ?2, ?3, ?4)",
            params![record.query, record.text, record.count, record.last_used_ms],
        )?;
    }
    for phrase in &export.phrases {
        transaction.execute(
            r#"
            INSERT INTO user_phrases(
                text, code, initials_length, frequency, script_class,
                scheme_version, created_at_ms, updated_at_ms
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
            params![
                phrase.text,
                phrase.code,
                phrase.initials_length,
                phrase.frequency,
                phrase.script_class,
                phrase.scheme_version,
                phrase.created_at_ms,
                phrase.updated_at_ms,
            ],
        )?;
    }
    let now = unix_time_ms();
    for text in &export.suppressed_candidates {
        transaction.execute(
            "INSERT INTO suppressed_candidates(text, updated_at_ms) VALUES (?1, ?2)",
            params![text, now],
        )?;
    }
    transaction.commit()
}

fn unix_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use wiretype_core::{ScriptMode, segment_rank};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(1);

    #[derive(Clone)]
    struct MockSource;

    impl CandidateSource for MockSource {
        fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
            [
                ("甲", format!("{query}a"), 100),
                ("乙", format!("{query}b"), 90),
            ]
            .into_iter()
            .take(options.limit)
            .enumerate()
            .map(|(stable_id, (text, code, frequency))| QueryResult {
                skip_cost: 0,
                wildcard_cost: 0,
                remaining_code_length: 1,
                segment_rank: segment_rank(query.len(), query.len()),
                personalization_score: 0,
                candidate: QueryCandidate {
                    stable_id,
                    text: text.to_owned(),
                    code,
                    initials_length: query.len(),
                    kind: "character".to_owned(),
                    frequency,
                    tier: "single".to_owned(),
                    script_class: "common".to_owned(),
                    source: "test".to_owned(),
                    is_primary: true,
                    match_cost: 0,
                    explanation: String::new(),
                },
            })
            .collect()
        }

        fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
            self.query(
                "x",
                QueryOptions {
                    limit: 2,
                    script_mode: ScriptMode::All,
                    ..QueryOptions::default()
                },
            )
            .into_iter()
            .map(|result| result.candidate)
            .filter(|candidate| candidate.text == text)
            .collect()
        }
    }

    #[test]
    fn selections_persist_and_promote_candidates() {
        let path = temporary_database("selection");
        {
            let data = UserData::open(&path).unwrap();
            let source = LearningSource::new(MockSource, data.clone());
            for _ in 0..3 {
                source.record_selection(
                    "x",
                    &source.query("x", QueryOptions::default())[1].candidate,
                );
            }
            assert_eq!(
                source.query("x", QueryOptions::default())[0].candidate.text,
                "乙"
            );
            data.flush(Duration::from_secs(2)).unwrap();
        }
        {
            let data = UserData::open(&path).unwrap();
            let source = LearningSource::new(MockSource, data);
            assert_eq!(
                source.query("x", QueryOptions::default())[0].candidate.text,
                "乙"
            );
        }
        remove_database(&path);
    }

    #[test]
    fn user_phrases_suppression_and_json_roundtrip_work() {
        let data = UserData::disabled();
        data.upsert_phrase(UserPhrase::new("自定义", "zdy", 3))
            .unwrap();
        data.upsert_phrase(UserPhrase::new("二字", "yhrx", 2))
            .unwrap();
        data.upsert_phrase(UserPhrase::new("三字词", "yhry", 3))
            .unwrap();
        let source = LearningSource::new(MockSource, data.clone());
        assert_eq!(
            source.query("zdy", QueryOptions::default())[0]
                .candidate
                .text,
            "自定义"
        );
        assert_eq!(
            source.query(
                "yhr",
                QueryOptions {
                    required_initials_length: Some(2),
                    ..QueryOptions::default()
                }
            )[0]
            .candidate
            .text,
            "二字"
        );
        data.suppress_candidate("甲");
        assert!(
            source
                .query("x", QueryOptions::default())
                .iter()
                .all(|candidate| candidate.candidate.text != "甲")
        );
        let json = data.export_json().unwrap();
        data.clear();
        data.import_json(&json).unwrap();
        assert_eq!(
            source.query("zdy", QueryOptions::default())[0]
                .candidate
                .text,
            "自定义"
        );
        source.record_selection(
            "zdy",
            &source.query("zdy", QueryOptions::default())[0].candidate,
        );
        data.clear_learning();
        let after_clear: UserDataExport =
            serde_json::from_str(&data.export_json().unwrap()).unwrap();
        assert!(after_clear.selections.is_empty());
        assert_eq!(after_clear.phrases.len(), 3);
    }

    #[test]
    fn user_phrases_use_relaxed_shape_matching() {
        let data = UserData::disabled();
        data.upsert_phrase(UserPhrase::new("问题", "wtmskyrp", 2))
            .unwrap();
        let source = LearningSource::new(MockSource, data);
        let results = source.query("wtk", QueryOptions::default());
        let problem = results
            .iter()
            .find(|result| result.candidate.text == "问题")
            .unwrap();
        assert_eq!(problem.skip_cost, 2);
    }

    #[test]
    fn corrupt_database_is_reported_without_removing_it() {
        let path = temporary_database("corrupt");
        fs::write(&path, b"not sqlite").unwrap();
        assert!(UserData::open(&path).is_err());
        assert!(path.exists());
        remove_database(&path);
    }

    #[test]
    fn schema_v1_is_backed_up_and_migrated_without_losing_phrases() {
        let path = temporary_database("migration");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                r#"
                CREATE TABLE selections (
                    query TEXT NOT NULL,
                    text TEXT NOT NULL,
                    count INTEGER NOT NULL,
                    last_used_ms INTEGER NOT NULL,
                    PRIMARY KEY (query, text)
                ) WITHOUT ROWID;
                CREATE TABLE user_phrases (
                    text TEXT NOT NULL,
                    code TEXT NOT NULL,
                    initials_length INTEGER NOT NULL,
                    frequency INTEGER NOT NULL,
                    script_class TEXT NOT NULL,
                    created_at_ms INTEGER NOT NULL,
                    updated_at_ms INTEGER NOT NULL,
                    PRIMARY KEY (text, code)
                ) WITHOUT ROWID;
                CREATE INDEX user_phrases_code_idx ON user_phrases(code);
                CREATE TABLE suppressed_candidates (
                    text TEXT PRIMARY KEY,
                    updated_at_ms INTEGER NOT NULL
                ) WITHOUT ROWID;
                INSERT INTO user_phrases VALUES ('自定义', 'zdy', 3, 1, 'common', 1, 1);
                PRAGMA user_version = 1;
                "#,
            )
            .unwrap();
        drop(connection);

        {
            let data = UserData::open(&path).unwrap();
            assert_eq!(data.phrases_for_text("自定义")[0].scheme_version, 1);
        }
        let connection = Connection::open(&path).unwrap();
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, USER_DATA_SCHEMA_VERSION);
        drop(connection);

        let file_name = path.file_name().unwrap().to_string_lossy();
        let backup = path
            .parent()
            .unwrap()
            .read_dir()
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|candidate| {
                candidate.file_name().is_some_and(|name| {
                    name.to_string_lossy()
                        .starts_with(&format!("{file_name}.backup-v1-"))
                })
            })
            .unwrap();
        let backup_connection = Connection::open(&backup).unwrap();
        let backup_version: u32 = backup_connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(backup_version, 1);
        drop(backup_connection);

        let _ = fs::remove_file(backup);
        remove_database(&path);
    }

    #[test]
    fn explicit_backup_is_a_valid_sqlite_snapshot() {
        let path = temporary_database("backup-source");
        let backup = temporary_database("backup-output");
        {
            let data = UserData::open(&path).unwrap();
            data.upsert_phrase(UserPhrase::new("备份", "bf", 2))
                .unwrap();
            data.backup_to(&backup).unwrap();
        }
        let connection = Connection::open(&backup).unwrap();
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM user_phrases", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        drop(connection);
        remove_database(&path);
        remove_database(&backup);
    }

    #[test]
    fn large_dictionary_and_concurrent_learning_survive_persistence() {
        let path = temporary_database("stress");
        let phrases = (0..10_000)
            .map(|index| UserPhrase {
                text: format!("用户词{index}"),
                code: format!("z{}", base26(index, 4)),
                initials_length: 1,
                frequency: (index + 1) as i64,
                script_class: "common".to_owned(),
                scheme_version: 1,
                created_at_ms: 1,
                updated_at_ms: 1,
            })
            .collect::<Vec<_>>();
        let import = UserDataExport {
            version: USER_DATA_EXPORT_VERSION,
            selections: Vec::new(),
            phrases,
            suppressed_candidates: Vec::new(),
        };

        {
            let data = UserData::open(&path).unwrap();
            data.import_json(&serde_json::to_string(&import).unwrap())
                .unwrap();
            let threads = (0..8)
                .map(|worker| {
                    let data = data.clone();
                    std::thread::spawn(move || {
                        for index in 0..250 {
                            data.record_selection(
                                "z",
                                &format!("并发候选{}", (worker + index) % 7),
                            );
                        }
                    })
                })
                .collect::<Vec<_>>();
            for thread in threads {
                thread.join().unwrap();
            }
            data.flush(Duration::from_secs(15)).unwrap();
            let source = LearningSource::new(MockSource, data.clone());
            let results = source.query(
                "z",
                QueryOptions {
                    limit: 20,
                    ..QueryOptions::default()
                },
            );
            assert_eq!(results.len(), 20);
            assert!(
                results
                    .iter()
                    .any(|result| result.candidate.source == "user")
            );
        }

        {
            let data = UserData::open(&path).unwrap();
            let exported: UserDataExport =
                serde_json::from_str(&data.export_json().unwrap()).unwrap();
            assert_eq!(exported.phrases.len(), 10_000);
            assert_eq!(
                exported
                    .selections
                    .iter()
                    .map(|record| record.count)
                    .sum::<u64>(),
                2_000
            );
        }
        remove_database(&path);
    }

    #[test]
    fn long_sqlite_writer_lock_is_retried_without_blocking_input() {
        let path = temporary_database("locked-writer");
        let data = UserData::open(&path).unwrap();
        let lock = Connection::open(&path).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();

        let started = std::time::Instant::now();
        data.record_selection("x", "乙");
        assert!(started.elapsed() < Duration::from_millis(100));
        let exported: UserDataExport = serde_json::from_str(&data.export_json().unwrap()).unwrap();
        assert_eq!(exported.selections[0].text, "乙");

        std::thread::sleep(Duration::from_millis(2_200));
        assert!(data.worker_error().is_none());
        assert!(matches!(
            data.flush(Duration::from_millis(50)),
            Err(UserDataError::FlushTimeout)
        ));

        lock.execute_batch("COMMIT").unwrap();
        data.flush(Duration::from_secs(5)).unwrap();
        drop(lock);
        drop(data);

        let reopened = UserData::open(&path).unwrap();
        let persisted: UserDataExport =
            serde_json::from_str(&reopened.export_json().unwrap()).unwrap();
        assert_eq!(persisted.selections.len(), 1);
        assert_eq!(persisted.selections[0].count, 1);
        drop(reopened);
        remove_database(&path);
    }

    #[test]
    fn sqlite_full_is_reported_while_in_memory_user_data_remains_usable() {
        let path = temporary_database("disk-full");
        {
            let data = UserData::open(&path).unwrap();
            data.flush(Duration::from_secs(2)).unwrap();
        }
        let connection = Connection::open(&path).unwrap();
        connection.busy_timeout(Duration::from_secs(2)).unwrap();
        let page_count: i64 = connection
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        connection
            .pragma_update(None, "max_page_count", page_count)
            .unwrap();

        let (sender, receiver) = mpsc::channel();
        let worker_error = Arc::new(Mutex::new(None));
        let error_for_worker = Arc::clone(&worker_error);
        let worker = thread::spawn(move || writer_loop(connection, receiver, error_for_worker));
        let data = UserData {
            inner: Arc::new(UserDataInner {
                database_path: Some(path.clone()),
                model: RwLock::new(UserModel::default()),
                sender: Mutex::new(Some(sender)),
                worker: Mutex::new(Some(worker)),
                worker_error,
            }),
        };
        let phrase = UserPhrase::new("满".repeat(256 * 1024), "m", 1);
        data.upsert_phrase(phrase).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while data.worker_error().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let error = data.worker_error().expect("SQLite full error must surface");
        assert!(error.contains("full"), "unexpected SQLite error: {error}");
        assert!(matches!(
            data.flush(Duration::from_millis(100)),
            Err(UserDataError::WriterUnavailable(_))
        ));
        let exported: UserDataExport = serde_json::from_str(&data.export_json().unwrap()).unwrap();
        assert_eq!(exported.phrases.len(), 1);
        assert_eq!(exported.phrases[0].code, "m");
        drop(data);
        remove_database(&path);
    }

    #[test]
    fn idle_writer_wakes_and_persists_the_next_selection() {
        let path = temporary_database("idle-wake");
        let data = UserData::open(&path).unwrap();
        data.flush(Duration::from_secs(2)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        data.record_selection("idle", "恢复");
        data.flush(Duration::from_secs(2)).unwrap();
        drop(data);

        let reopened = UserData::open(&path).unwrap();
        let exported: UserDataExport =
            serde_json::from_str(&reopened.export_json().unwrap()).unwrap();
        assert_eq!(exported.selections.len(), 1);
        assert_eq!(exported.selections[0].text, "恢复");
        drop(reopened);
        remove_database(&path);
    }

    #[test]
    fn writer_failure_is_reported_while_the_in_memory_model_stays_usable() {
        let invalid_database = std::env::temp_dir().join(format!(
            "wiretype-user-writer-failure-{}-{}",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&invalid_database).unwrap();
        let (sender, receiver) = mpsc::channel();
        let worker_error = Arc::new(Mutex::new(None));
        let error_for_worker = Arc::clone(&worker_error);
        let path_for_worker = invalid_database.clone();
        let worker = thread::spawn(move || {
            writer_main(path_for_worker, receiver, error_for_worker);
        });
        let data = UserData {
            inner: Arc::new(UserDataInner {
                database_path: Some(invalid_database.clone()),
                model: RwLock::new(UserModel::default()),
                sender: Mutex::new(Some(sender)),
                worker: Mutex::new(Some(worker)),
                worker_error,
            }),
        };

        data.record_selection("private-query", "候选");
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while data.worker_error().is_none() && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(matches!(
            data.flush(Duration::from_millis(100)),
            Err(UserDataError::WriterUnavailable(_))
        ));
        let exported: UserDataExport = serde_json::from_str(&data.export_json().unwrap()).unwrap();
        assert_eq!(exported.selections.len(), 1);
        assert_eq!(exported.selections[0].count, 1);
        drop(data);
        fs::remove_dir_all(invalid_database).unwrap();
    }

    fn temporary_database(label: &str) -> PathBuf {
        let id = NEXT_PATH.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "wiretype-user-{label}-{}-{id}.sqlite3",
            std::process::id()
        ))
    }

    fn remove_database(path: &Path) {
        let _ = fs::remove_file(path);
        let file_name = path.file_name().unwrap().to_string_lossy();
        let _ = fs::remove_file(path.with_file_name(format!("{file_name}-wal")));
        let _ = fs::remove_file(path.with_file_name(format!("{file_name}-shm")));
    }

    fn base26(mut value: usize, length: usize) -> String {
        let mut output = vec![b'a'; length];
        for character in output.iter_mut().rev() {
            *character = b'a' + (value % 26) as u8;
            value /= 26;
        }
        String::from_utf8(output).unwrap()
    }
}
