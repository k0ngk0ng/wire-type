use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Deserialize;
use serde_json::{Value, json};
use wiretype_core::{
    CandidateSource, EngineEvent, EngineSession, Key, KeyEvent, KeyModifiers, QueryCandidate,
    QueryOptions, QueryResult, ScriptMode,
};
use wiretype_dictionary::{Dictionary, RuntimeDictionary, validate_database};
use wiretype_encoder::verify_database as verify_encoding_database;
use wiretype_user_data::{LearningSource, UserData};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum CliScriptMode {
    Simplified,
    Traditional,
    All,
}

impl From<CliScriptMode> for ScriptMode {
    fn from(value: CliScriptMode) -> Self {
        match value {
            CliScriptMode::Simplified => Self::Simplified,
            CliScriptMode::Traditional => Self::Traditional,
            CliScriptMode::All => Self::All,
        }
    }
}

#[derive(Debug, Parser)]
#[command(name = "wiretype", about = "WireType encoding and query debugger")]
struct Arguments {
    #[arg(long, default_value = "data/wiretype-v4.sqlite3", global = true)]
    database: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Query {
        input: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, value_enum, default_value_t = CliScriptMode::Simplified)]
        script: CliScriptMode,
        #[arg(long)]
        extended: bool,
        #[arg(long)]
        proper_names: bool,
        #[arg(long)]
        json: bool,
    },
    Encode {
        text: String,
        #[arg(long)]
        json: bool,
    },
    Explain {
        text: String,
    },
    Validate,
    EncodingCheck {
        #[arg(long)]
        json: bool,
    },
    Benchmark {
        #[arg(long, default_value_t = 100)]
        iterations: usize,
        #[arg(long, value_delimiter = ',', default_value = "mry,yh,cq,xx,yu,ury,uu")]
        queries: Vec<String>,
        /// Benchmark complete engine keystrokes with this preceding text.
        #[arg(long)]
        surrounding_text: Option<String>,
    },
    GoldenCheck {
        #[arg(long, default_value = "tests/golden/wiretype-v1.json")]
        golden: PathBuf,
    },
    Compile {
        #[arg(long, default_value = "data/wiretype-v1.wtd")]
        output: PathBuf,
        #[arg(long)]
        json: bool,
    },
    ParityCheck {
        #[arg(long, default_value = "data/wiretype-v1.wtd")]
        runtime: PathBuf,
        #[arg(long, default_value_t = 500)]
        samples: usize,
        #[arg(long)]
        json: bool,
    },
    Replay {
        events: PathBuf,
        #[arg(long)]
        user_data: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

enum LoadedDictionary {
    Research(Dictionary),
    Runtime(RuntimeDictionary),
}

impl LoadedDictionary {
    fn open(path: &Path) -> Result<Self> {
        if path.extension().is_some_and(|extension| extension == "wtd") {
            Ok(Self::Runtime(RuntimeDictionary::open(path)?))
        } else {
            Ok(Self::Research(Dictionary::open(path)?))
        }
    }

    fn schema_version(&self) -> i64 {
        match self {
            Self::Research(dictionary) => dictionary.schema_version(),
            Self::Runtime(dictionary) => dictionary.schema_version(),
        }
    }

    fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        match self {
            Self::Research(dictionary) => dictionary
                .candidates_for_text(text)
                .into_iter()
                .cloned()
                .collect(),
            Self::Runtime(dictionary) => dictionary.candidates_for_text(text),
        }
    }

    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        match self {
            Self::Research(dictionary) => dictionary.query(query, options),
            Self::Runtime(dictionary) => dictionary.query(query, options),
        }
    }
}

impl CandidateSource for LoadedDictionary {
    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        LoadedDictionary::query(self, query, options)
    }

    fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        LoadedDictionary::candidates_for_text(self, text)
    }
}

fn main() -> Result<()> {
    let arguments = Arguments::parse();
    match arguments.command {
        Command::Compile { output, json } => {
            let dictionary = Dictionary::open(&arguments.database)?;
            let stats = dictionary.compile_runtime(&output)?;
            let runtime = RuntimeDictionary::open(&output)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!("output={}", output.display());
                println!("format_version={}", stats.format_version);
                println!(
                    "minimum_supported_format_version={}",
                    stats.minimum_supported_format_version
                );
                println!("schema_version={}", stats.schema_version);
                println!("scheme_version={}", stats.scheme_version);
                println!("candidate_count={}", stats.candidate_count);
                println!("file_size={}", stats.file_size);
                println!("string_bytes={}", stats.string_bytes);
                println!("checksum_sha256={}", stats.checksum_sha256);
                println!("validated_candidates={}", runtime.candidate_count());
            }
        }
        Command::ParityCheck {
            runtime,
            samples,
            json,
        } => {
            let dictionary = Dictionary::open(&arguments.database)?;
            let runtime_dictionary = RuntimeDictionary::open(&runtime)?;
            let stats = dictionary.verify_runtime(&runtime_dictionary, samples)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!("candidate_records={}", stats.candidate_records);
                println!("text_lookups={}", stats.text_lookups);
                println!("queries={}", stats.queries);
            }
        }
        Command::Replay {
            events,
            user_data,
            json,
        } => {
            let dictionary = LoadedDictionary::open(&arguments.database)?;
            let user_data = match user_data {
                Some(path) => UserData::open(&path)?,
                None => UserData::disabled(),
            };
            let source = LearningSource::new(dictionary, user_data);
            let events: Vec<EngineEvent> = serde_json::from_str(
                &fs::read_to_string(&events)
                    .with_context(|| format!("failed to read {}", events.display()))?,
            )?;
            let mut session = EngineSession::default();
            let updates: Vec<_> = events
                .into_iter()
                .map(|event| session.handle_event(event, &source))
                .collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&updates)?);
            } else {
                for update in updates {
                    println!(
                        "handled={} preedit={:?} candidates={} commit={:?}",
                        update.handled,
                        update.preedit.text,
                        update.total_candidates,
                        update.commit_text
                    );
                }
            }
        }
        Command::Validate => {
            if arguments
                .database
                .extension()
                .is_some_and(|extension| extension == "wtd")
            {
                let dictionary = RuntimeDictionary::open(&arguments.database)?;
                let validation = dictionary.validation();
                println!("format_version={}", validation.format_version);
                println!(
                    "minimum_supported_format_version={}",
                    validation.minimum_supported_format_version
                );
                println!("schema_version={}", validation.schema_version);
                println!("scheme_version={}", validation.scheme_version);
                println!("candidate_count={}", validation.candidate_count);
                println!("file_size={}", validation.file_size);
                println!("checksum_sha256={}", validation.checksum_sha256);
            } else {
                let (version, integrity, foreign_key_errors) =
                    validate_database(&arguments.database)?;
                let dictionary = Dictionary::open(&arguments.database)?;
                println!("schema_version={version}");
                println!("integrity={integrity}");
                println!("foreign_key_errors={foreign_key_errors}");
                println!("candidate_count={}", dictionary.candidate_count());
                if integrity != "ok" || foreign_key_errors != 0 {
                    bail!("database validation failed");
                }
            }
        }
        Command::EncodingCheck { json } => {
            if arguments
                .database
                .extension()
                .is_some_and(|extension| extension == "wtd")
            {
                bail!("encoding-check requires the research SQLite database");
            }
            let stats = verify_encoding_database(&arguments.database)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
            } else {
                println!("schema_version={}", stats.schema_version);
                println!("characters={}", stats.characters);
                println!(
                    "component_normalizations={}",
                    stats.component_normalizations
                );
                println!("character_variants={}", stats.character_variants);
                println!("phrase_codes={}", stats.phrase_codes);
            }
        }
        command => {
            let dictionary = LoadedDictionary::open(&arguments.database)?;
            run_with_dictionary(command, &dictionary)?;
        }
    }
    Ok(())
}

fn run_with_dictionary(command: Command, dictionary: &LoadedDictionary) -> Result<()> {
    match command {
        Command::Query {
            input,
            limit,
            script,
            extended,
            proper_names,
            json,
        } => {
            let results = dictionary.query(
                &input,
                QueryOptions {
                    limit,
                    script_mode: script.into(),
                    include_extended: extended,
                    include_proper_names: proper_names,
                    personalize: false,
                    required_initials_length: None,
                },
            );
            if json {
                println!("{}", serde_json::to_string_pretty(&results)?);
            } else {
                for (rank, result) in results.iter().enumerate() {
                    println!(
                        "{:>2}  {}\t{}\twildcard={} alias={} tier={} source={}",
                        rank + 1,
                        result.candidate.text,
                        result.candidate.code,
                        result.wildcard_cost,
                        result.candidate.match_cost,
                        result.candidate.tier,
                        result.candidate.source,
                    );
                }
            }
        }
        Command::Encode { text, json } => {
            let rows = dictionary.candidates_for_text(&text);
            if json {
                println!("{}", serde_json::to_string_pretty(&rows)?);
            } else {
                for row in rows {
                    println!(
                        "{}\t{}\tprimary={} default_cost={} source={}",
                        row.text, row.code, row.is_primary, row.match_cost, row.source
                    );
                }
            }
        }
        Command::Explain { text } => {
            for row in dictionary.candidates_for_text(&text) {
                println!("{} {}: {}", row.text, row.code, row.explanation);
            }
        }
        Command::Benchmark {
            iterations,
            queries,
            surrounding_text,
        } => benchmark(
            dictionary,
            iterations,
            &queries,
            surrounding_text.as_deref(),
        ),
        Command::GoldenCheck { golden } => golden_check(dictionary, &golden)?,
        Command::Validate
        | Command::EncodingCheck { .. }
        | Command::Compile { .. }
        | Command::ParityCheck { .. }
        | Command::Replay { .. } => unreachable!(),
    }
    Ok(())
}

fn benchmark(
    dictionary: &LoadedDictionary,
    iterations: usize,
    queries: &[String],
    surrounding_text: Option<&str>,
) {
    let mut samples = Vec::with_capacity(iterations * queries.len());
    if let Some(surrounding_text) = surrounding_text {
        let mut session = EngineSession::default();
        session.handle_event(
            EngineEvent::SetSurroundingText {
                text: surrounding_text.to_owned(),
            },
            dictionary,
        );
        for _ in 0..iterations {
            for query in queries {
                for character in query.chars() {
                    let started = Instant::now();
                    session.handle_event(
                        EngineEvent::Key {
                            event: KeyEvent {
                                key: Key::Character(character),
                                modifiers: KeyModifiers::default(),
                            },
                        },
                        dictionary,
                    );
                    samples.push(started.elapsed().as_nanos() as u64);
                }
                session.handle_event(EngineEvent::Cancel, dictionary);
            }
        }
        println!("mode=contextual-engine-keystroke");
    } else {
        for _ in 0..iterations {
            for query in queries {
                let started = Instant::now();
                let _ = dictionary.query(query, QueryOptions::default());
                samples.push(started.elapsed().as_nanos() as u64);
            }
        }
        println!("mode=dictionary-query");
    }
    samples.sort_unstable();
    let percentile = |value: f64| {
        let index = ((samples.len() as f64 * value).ceil() as usize)
            .saturating_sub(1)
            .min(samples.len().saturating_sub(1));
        samples[index] as f64 / 1_000_000.0
    };
    println!("samples={}", samples.len());
    println!("p50_ms={:.3}", percentile(0.50));
    println!("p95_ms={:.3}", percentile(0.95));
    println!("p99_ms={:.3}", percentile(0.99));
}

#[derive(Debug, Deserialize)]
struct GoldenCorpus {
    schema_version: i64,
    queries: Vec<GoldenQuery>,
}

#[derive(Debug, Deserialize)]
struct GoldenQuery {
    name: String,
    query: String,
    #[serde(default = "default_script_mode")]
    script_mode: String,
    #[serde(default)]
    include_extended: bool,
    #[serde(default)]
    include_proper_names: bool,
    results: Vec<Value>,
}

fn default_script_mode() -> String {
    "simplified".to_owned()
}

fn golden_check(dictionary: &LoadedDictionary, path: &Path) -> Result<()> {
    let corpus: GoldenCorpus = serde_json::from_str(
        &fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?,
    )?;
    if corpus.schema_version != dictionary.schema_version() {
        bail!(
            "golden schema v{} does not match dictionary schema v{}",
            corpus.schema_version,
            dictionary.schema_version()
        );
    }
    for case in corpus.queries {
        let script_mode = match case.script_mode.as_str() {
            "simplified" => ScriptMode::Simplified,
            "traditional" => ScriptMode::Traditional,
            "all" => ScriptMode::All,
            other => bail!("unknown script mode {other:?} in {}", case.name),
        };
        let actual = dictionary.query(
            &case.query,
            QueryOptions {
                limit: 10,
                script_mode,
                include_extended: case.include_extended,
                include_proper_names: case.include_proper_names,
                personalize: false,
                required_initials_length: None,
            },
        );
        let actual: Vec<Value> = actual
            .into_iter()
            .map(|result| {
                json!({
                    "text": result.candidate.text,
                    "code": result.candidate.code,
                    "kind": result.candidate.kind,
                    "tier": result.candidate.tier,
                    "script_class": result.candidate.script_class,
                    "source": result.candidate.source,
                    "wildcard_cost": result.wildcard_cost,
                    "match_cost": result.candidate.match_cost,
                    "segment_rank": result.segment_rank,
                })
            })
            .collect();
        if actual != case.results {
            bail!("golden query {:?} differs", case.name);
        }
    }
    println!("Rust query results match {}", path.display());
    Ok(())
}
