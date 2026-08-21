#[cfg(feature = "research-sqlite")]
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
#[cfg(feature = "research-sqlite")]
use std::ops::Range;
#[cfg(feature = "research-sqlite")]
use std::path::Path;

#[cfg(feature = "research-sqlite")]
use anyhow::{Context, Result, bail};
#[cfg(feature = "research-sqlite")]
use rusqlite::{Connection, OpenFlags};
#[cfg(feature = "research-sqlite")]
use serde::Serialize;
use wiretype_core::{QueryCandidate, QueryOptions, QueryResult};
#[cfg(feature = "research-sqlite")]
use wiretype_core::{
    QueryMatch, RankKey, adjusted_frequency, query_match, query_match_cost, segment_rank, tier_rank,
};

#[cfg_attr(not(feature = "research-sqlite"), allow(dead_code))]
mod runtime;
mod store;

pub use runtime::{
    MIN_SUPPORTED_RUNTIME_FORMAT_VERSION, RUNTIME_FORMAT_VERSION, RuntimeBuildStats,
    RuntimeDictionary, RuntimeValidation, validate_runtime_header_bytes,
};
pub use store::{
    DICTIONARY_STORE_SCHEMA_VERSION, DictionaryInstallResult, DictionaryManifest, DictionaryStore,
};

#[cfg(feature = "research-sqlite")]
#[derive(Clone, Debug, Serialize)]
pub struct RuntimeParityStats {
    pub candidate_records: usize,
    pub text_lookups: usize,
    pub queries: usize,
}

#[cfg(feature = "research-sqlite")]
#[derive(Debug)]
pub struct Dictionary {
    candidates: Vec<QueryCandidate>,
    schema_version: i64,
    all_wildcard_rankings: Vec<Vec<usize>>,
}

#[cfg(feature = "research-sqlite")]
const PRECOMPUTED_ALL_WILDCARD_LENGTH: usize = 4;

#[cfg(feature = "research-sqlite")]
#[derive(Clone, Debug)]
struct IndexedMatch {
    candidate_index: usize,
    skip_cost: usize,
    wildcard_cost: u32,
    remaining_code_length: usize,
    segment_rank: u8,
    rank_key: RankKey,
}

#[cfg(feature = "research-sqlite")]
impl Dictionary {
    pub fn open(path: &Path) -> Result<Self> {
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .with_context(|| format!("failed to open {}", path.display()))?;
        let schema_version: i64 =
            connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if schema_version < 4 {
            bail!("WireType requires SQLite schema v4 or newer, got v{schema_version}");
        }

        let mut candidates = Vec::new();
        let mut stable_id = 0usize;
        {
            let mut statement = connection.prepare(
                r#"
                SELECT
                    v.character,
                    v.code,
                    v.variant_kind,
                    v.source,
                    v.is_primary,
                    v.match_cost,
                    v.explanation,
                    c.frequency,
                    c.script_class
                FROM character_code_variants AS v
                JOIN characters AS c ON c.character = v.character
                WHERE v.is_default = 1
                ORDER BY c.unicode_codepoint, v.variant_index
                "#,
            )?;
            let rows = statement.query_map([], |row| {
                Ok(QueryCandidate {
                    stable_id: 0,
                    text: row.get(0)?,
                    code: row.get(1)?,
                    initials_length: 1,
                    kind: "character".to_owned(),
                    frequency: row.get::<_, Option<i64>>(7)?.unwrap_or(1),
                    tier: "single".to_owned(),
                    script_class: row.get(8)?,
                    source: row.get(3)?,
                    is_primary: row.get::<_, i64>(4)? != 0,
                    match_cost: row.get(5)?,
                    explanation: row.get(6)?,
                })
            })?;
            for row in rows {
                let mut candidate = row?;
                candidate.stable_id = stable_id;
                stable_id += 1;
                candidates.push(candidate);
            }
        }
        {
            let mut statement = connection.prepare(
                r#"
                SELECT
                    x.word,
                    x.code,
                    x.initials,
                    x.is_primary,
                    x.match_cost,
                    p.source,
                    p.note,
                    l.frequency,
                    t.tier,
                    s.script_class
                FROM phrase_codes AS x
                JOIN phrase_pronunciations AS p
                    ON p.word = x.word
                    AND p.pronunciation_index = x.pronunciation_index
                JOIN jieba_lexicon AS l ON l.word = x.word
                JOIN lexicon_tiers AS t ON t.word = x.word
                JOIN lexicon_scripts AS s ON s.word = x.word
                ORDER BY l.frequency_rank, x.pronunciation_index
                "#,
            )?;
            let rows = statement.query_map([], |row| {
                let initials: String = row.get(2)?;
                Ok(QueryCandidate {
                    stable_id: 0,
                    text: row.get(0)?,
                    code: row.get(1)?,
                    initials_length: initials.len(),
                    kind: "phrase".to_owned(),
                    frequency: row.get(7)?,
                    tier: row.get(8)?,
                    script_class: row.get(9)?,
                    source: row.get(5)?,
                    is_primary: row.get::<_, i64>(3)? != 0,
                    match_cost: row.get(4)?,
                    explanation: row.get(6)?,
                })
            })?;
            for row in rows {
                let mut candidate = row?;
                candidate.stable_id = stable_id;
                stable_id += 1;
                candidates.push(candidate);
            }
        }
        candidates.sort_by(|left, right| {
            left.code
                .cmp(&right.code)
                .then(left.stable_id.cmp(&right.stable_id))
        });
        let all_wildcard_rankings =
            Self::build_all_wildcard_rankings(&candidates, PRECOMPUTED_ALL_WILDCARD_LENGTH);
        Ok(Self {
            candidates,
            schema_version,
            all_wildcard_rankings,
        })
    }

    pub fn schema_version(&self) -> i64 {
        self.schema_version
    }

    pub fn candidate_count(&self) -> usize {
        self.candidates.len()
    }

    pub fn compile_runtime(&self, path: &Path) -> Result<RuntimeBuildStats> {
        runtime::compile_runtime_dictionary(path, self.schema_version, &self.candidates)
    }

    pub fn verify_runtime(
        &self,
        runtime: &RuntimeDictionary,
        requested_samples: usize,
    ) -> Result<RuntimeParityStats> {
        runtime.verify_source_candidates(&self.candidates)?;
        let sample_count = requested_samples.min(self.candidates.len());
        let options = [
            QueryOptions::default(),
            QueryOptions {
                script_mode: wiretype_core::ScriptMode::Traditional,
                include_extended: true,
                include_proper_names: true,
                ..QueryOptions::default()
            },
            QueryOptions {
                script_mode: wiretype_core::ScriptMode::All,
                include_extended: true,
                include_proper_names: true,
                ..QueryOptions::default()
            },
        ];
        let mut state = 0x4d59_5df4_d0f3_3173u64;
        let mut sampled_texts = BTreeSet::new();
        let mut queries = BTreeSet::new();

        for _ in 0..sample_count {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let candidate = &self.candidates[(state as usize) % self.candidates.len()];
            sampled_texts.insert(candidate.text.clone());
            let maximum_prefix = candidate.code.len().min(6);
            for length in 1..=maximum_prefix {
                let prefix = candidate.code[..length].to_owned();
                for option_index in 0..options.len() {
                    queries.insert((prefix.clone(), option_index));
                }

                let mut one_wildcard = prefix.as_bytes().to_vec();
                one_wildcard[(state as usize) % length] = b'u';
                let one_wildcard =
                    String::from_utf8(one_wildcard).expect("WireType codes are validated ASCII");
                for option_index in 0..options.len() {
                    queries.insert((one_wildcard.clone(), option_index));
                }

                if length >= 2 {
                    let mut two_wildcards = prefix.as_bytes().to_vec();
                    two_wildcards[0] = b'u';
                    two_wildcards[length - 1] = b'u';
                    let two_wildcards = String::from_utf8(two_wildcards)
                        .expect("WireType codes are validated ASCII");
                    for option_index in 0..options.len() {
                        queries.insert((two_wildcards.clone(), option_index));
                    }
                }
            }
            if candidate.initials_length >= 2
                && candidate.code.len() > candidate.initials_length + 1
            {
                let mut relaxed = candidate.code.as_bytes()[..candidate.initials_length].to_vec();
                relaxed.push(candidate.code.as_bytes()[candidate.initials_length + 1]);
                let relaxed =
                    String::from_utf8(relaxed).expect("WireType codes are validated ASCII");
                for option_index in 0..options.len() {
                    queries.insert((relaxed.clone(), option_index));
                }
            }
        }

        for text in &sampled_texts {
            let expected: Vec<_> = self
                .candidates_for_text(text)
                .into_iter()
                .cloned()
                .collect();
            let actual = runtime.candidates_for_text(text);
            if expected != actual {
                bail!("runtime text lookup differs for {text:?}");
            }
        }
        for (query, option_index) in &queries {
            let expected = self.query(query, options[*option_index]);
            let actual = runtime.query(query, options[*option_index]);
            if expected != actual {
                bail!(
                    "runtime query differs for {query:?}, option set {}",
                    option_index
                );
            }
        }

        Ok(RuntimeParityStats {
            candidate_records: self.candidates.len(),
            text_lookups: sampled_texts.len(),
            queries: queries.len(),
        })
    }

    pub fn candidates_for_text(&self, text: &str) -> Vec<&QueryCandidate> {
        let mut rows: Vec<_> = self
            .candidates
            .iter()
            .filter(|candidate| candidate.text == text)
            .collect();
        rows.sort_by_key(|candidate| {
            (
                candidate.match_cost,
                !candidate.is_primary,
                candidate.stable_id,
            )
        });
        rows
    }

    pub fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        let normalized = query.to_ascii_lowercase();
        if normalized.is_empty()
            || !normalized
                .bytes()
                .all(|character| character.is_ascii_lowercase())
        {
            return Vec::new();
        }

        if options.limit == 0 {
            return Vec::new();
        }

        let query_length = normalized.len();
        if query_length <= PRECOMPUTED_ALL_WILDCARD_LENGTH
            && normalized.bytes().all(|character| character == b'u')
        {
            return self.query_all_wildcards(query_length, options);
        }

        let wildcard_count = normalized
            .bytes()
            .filter(|character| *character == b'u')
            .count() as u32;
        let prefix_groups = (wildcard_count <= 2)
            .then(|| Self::expanded_prefix_groups(&normalized, wildcard_count as usize));
        let mut ordered: BTreeMap<RankKey, IndexedMatch> = BTreeMap::new();
        let mut retained_by_text: HashMap<&str, RankKey> = HashMap::new();

        for wildcard_cost in 0..=wildcard_count {
            if let Some(groups) = &prefix_groups {
                for prefix in &groups[wildcard_cost as usize] {
                    for candidate_index in self.prefix_range(prefix) {
                        self.retain_candidate(
                            candidate_index,
                            QueryMatch {
                                skip_cost: 0,
                                wildcard_cost,
                            },
                            query_length,
                            options,
                            &mut ordered,
                            &mut retained_by_text,
                        );
                    }
                }
            } else {
                for (candidate_index, candidate) in self.candidates.iter().enumerate() {
                    if query_match_cost(&normalized, &candidate.code) == Some(wildcard_cost) {
                        self.retain_candidate(
                            candidate_index,
                            QueryMatch {
                                skip_cost: 0,
                                wildcard_cost,
                            },
                            query_length,
                            options,
                            &mut ordered,
                            &mut retained_by_text,
                        );
                    }
                }
            }

            if ordered.len() == options.limit {
                break;
            }
        }

        if ordered.len() < options.limit && normalized.bytes().any(|character| character != b'u') {
            self.retain_relaxed_candidates(
                &normalized,
                options,
                &mut ordered,
                &mut retained_by_text,
            );
        }

        ordered
            .into_values()
            .map(|matched| QueryResult {
                candidate: self.candidates[matched.candidate_index].clone(),
                skip_cost: matched.skip_cost,
                wildcard_cost: matched.wildcard_cost,
                remaining_code_length: matched.remaining_code_length,
                segment_rank: matched.segment_rank,
                personalization_score: 0,
            })
            .collect()
    }

    fn retain_candidate<'a>(
        &'a self,
        candidate_index: usize,
        query_match: QueryMatch,
        query_length: usize,
        options: QueryOptions,
        ordered: &mut BTreeMap<RankKey, IndexedMatch>,
        retained_by_text: &mut HashMap<&'a str, RankKey>,
    ) {
        let candidate = &self.candidates[candidate_index];
        if !options.script_mode.allows(&candidate.script_class)
            || (candidate.tier == "extended" && !options.include_extended)
            || (candidate.tier == "proper-name" && !options.include_proper_names)
            || options
                .required_initials_length
                .is_some_and(|length| candidate.initials_length != length)
        {
            return;
        }
        let segment_rank = segment_rank(query_length, candidate.initials_length);
        let remaining_code_length = candidate.code.len().saturating_sub(query_length);
        let rank_key = candidate_rank_key(candidate, query_length, query_match);
        let current = IndexedMatch {
            candidate_index,
            skip_cost: query_match.skip_cost,
            wildcard_cost: query_match.wildcard_cost,
            remaining_code_length,
            segment_rank,
            rank_key,
        };

        if let Some(previous_key) = retained_by_text.get(candidate.text.as_str()).cloned() {
            if previous_key <= current.rank_key {
                return;
            }
            ordered.remove(&previous_key);
        } else if ordered.len() == options.limit {
            let worst_key = ordered
                .last_key_value()
                .map(|(key, _)| key.clone())
                .expect("non-empty when the result limit is reached");
            if worst_key <= current.rank_key {
                return;
            }
            let removed = ordered
                .remove(&worst_key)
                .expect("the worst retained candidate must exist");
            retained_by_text.remove(self.candidates[removed.candidate_index].text.as_str());
        }

        retained_by_text.insert(candidate.text.as_str(), current.rank_key.clone());
        ordered.insert(current.rank_key.clone(), current);
    }

    fn retain_relaxed_candidates<'a>(
        &'a self,
        query: &str,
        options: QueryOptions,
        ordered: &mut BTreeMap<RankKey, IndexedMatch>,
        retained_by_text: &mut HashMap<&'a str, RankKey>,
    ) {
        for initials_length in 2..query.len() {
            if options
                .required_initials_length
                .is_some_and(|required| required != initials_length)
            {
                continue;
            }
            let initials_query = &query[..initials_length];
            let wildcard_count = initials_query
                .bytes()
                .filter(|character| *character == b'u')
                .count();
            if wildcard_count <= 2 {
                let groups = Self::expanded_prefix_groups(initials_query, wildcard_count);
                for prefix in groups.iter().flatten() {
                    for candidate_index in self.prefix_range(prefix) {
                        let candidate = &self.candidates[candidate_index];
                        if candidate.initials_length != initials_length {
                            continue;
                        }
                        let Some(query_match) =
                            query_match(query, &candidate.code, candidate.initials_length)
                        else {
                            continue;
                        };
                        if query_match.skip_cost == 0 {
                            continue;
                        }
                        self.retain_candidate(
                            candidate_index,
                            query_match,
                            query.len(),
                            options,
                            ordered,
                            retained_by_text,
                        );
                    }
                }
            } else {
                for (candidate_index, candidate) in self.candidates.iter().enumerate() {
                    if candidate.initials_length != initials_length {
                        continue;
                    }
                    let Some(query_match) =
                        query_match(query, &candidate.code, candidate.initials_length)
                    else {
                        continue;
                    };
                    if query_match.skip_cost == 0 {
                        continue;
                    }
                    self.retain_candidate(
                        candidate_index,
                        query_match,
                        query.len(),
                        options,
                        ordered,
                        retained_by_text,
                    );
                }
            }
        }
    }

    fn build_all_wildcard_rankings(
        candidates: &[QueryCandidate],
        maximum_length: usize,
    ) -> Vec<Vec<usize>> {
        let mut output = vec![Vec::new(); maximum_length + 1];
        for (query_length, slot) in output.iter_mut().enumerate().skip(1) {
            let query = "u".repeat(query_length);
            let mut ranked: Vec<_> = candidates
                .iter()
                .enumerate()
                .filter_map(|(index, candidate)| {
                    query_match_cost(&query, &candidate.code).map(|wildcard_cost| {
                        (
                            candidate_rank_key(
                                candidate,
                                query_length,
                                QueryMatch {
                                    skip_cost: 0,
                                    wildcard_cost,
                                },
                            ),
                            index,
                        )
                    })
                })
                .collect();
            ranked.sort_unstable_by(|left, right| left.0.cmp(&right.0));
            *slot = ranked.into_iter().map(|(_, index)| index).collect();
        }
        output
    }

    fn query_all_wildcards(&self, query_length: usize, options: QueryOptions) -> Vec<QueryResult> {
        let query = "u".repeat(query_length);
        let mut seen = HashSet::with_capacity(options.limit);
        let mut output = Vec::with_capacity(options.limit);
        for candidate_index in &self.all_wildcard_rankings[query_length] {
            let candidate = &self.candidates[*candidate_index];
            if !options.script_mode.allows(&candidate.script_class)
                || (candidate.tier == "extended" && !options.include_extended)
                || (candidate.tier == "proper-name" && !options.include_proper_names)
                || options
                    .required_initials_length
                    .is_some_and(|length| candidate.initials_length != length)
                || !seen.insert(candidate.text.as_str())
            {
                continue;
            }
            output.push(QueryResult {
                candidate: candidate.clone(),
                skip_cost: 0,
                wildcard_cost: query_match_cost(&query, &candidate.code)
                    .expect("precomputed all-wildcard entries must match"),
                remaining_code_length: candidate.code.len().saturating_sub(query_length),
                segment_rank: segment_rank(query_length, candidate.initials_length),
                personalization_score: 0,
            });
            if output.len() == options.limit {
                break;
            }
        }
        output
    }

    fn expanded_prefix_groups(query: &str, wildcard_count: usize) -> Vec<Vec<String>> {
        let mut prefixes = vec![(String::new(), 0u32)];
        for character in query.bytes() {
            if character != b'u' {
                for (prefix, _) in &mut prefixes {
                    prefix.push(character as char);
                }
                continue;
            }
            let mut expanded = Vec::with_capacity(prefixes.len() * 26);
            for (prefix, cost) in prefixes {
                for letter in b'a'..=b'z' {
                    let mut concrete = prefix.clone();
                    concrete.push(letter as char);
                    expanded.push((concrete, cost + u32::from(letter != b'u')));
                }
            }
            prefixes = expanded;
        }

        let mut groups = vec![Vec::new(); wildcard_count + 1];
        for (prefix, wildcard_cost) in prefixes {
            groups[wildcard_cost as usize].push(prefix);
        }
        groups
    }

    fn prefix_range(&self, prefix: &str) -> Range<usize> {
        let start = self
            .candidates
            .partition_point(|candidate| candidate.code.as_str() < prefix);
        let mut end_prefix = prefix.to_owned();
        end_prefix.push(char::MAX);
        let end = self
            .candidates
            .partition_point(|candidate| candidate.code.as_str() <= end_prefix.as_str());
        start..end
    }
}

#[cfg(feature = "research-sqlite")]
fn candidate_rank_key(
    candidate: &QueryCandidate,
    query_length: usize,
    query_match: QueryMatch,
) -> RankKey {
    let segment_rank = segment_rank(query_length, candidate.initials_length);
    RankKey {
        skip_cost: query_match.skip_cost,
        wildcard_cost: query_match.wildcard_cost,
        match_cost: candidate.match_cost,
        tier_rank: tier_rank(&candidate.tier),
        negative_adjusted_frequency: -adjusted_frequency(candidate.frequency, segment_rank),
        segment_rank,
        remaining_code_length: candidate.code.len().saturating_sub(query_length),
        stable_id: candidate.stable_id,
    }
}

#[cfg(feature = "research-sqlite")]
impl wiretype_core::CandidateSource for Dictionary {
    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        Dictionary::query(self, query, options)
    }

    fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        Dictionary::candidates_for_text(self, text)
            .into_iter()
            .cloned()
            .collect()
    }
}

impl wiretype_core::CandidateSource for RuntimeDictionary {
    fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        RuntimeDictionary::query(self, query, options)
    }

    fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        RuntimeDictionary::candidates_for_text(self, text)
    }
}

#[cfg(feature = "research-sqlite")]
pub fn validate_database(path: &Path) -> Result<(i64, String, usize)> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let version = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    let foreign_key_errors: usize = connection
        .prepare("PRAGMA foreign_key_check")?
        .query_map([], |_| Ok(()))?
        .count();
    Ok((version, integrity, foreign_key_errors))
}

#[cfg(all(test, feature = "research-sqlite"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use wiretype_core::ScriptMode;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(1);

    fn candidate(stable_id: usize, text: &str, code: &str, frequency: i64) -> QueryCandidate {
        QueryCandidate {
            stable_id,
            text: text.to_owned(),
            code: code.to_owned(),
            initials_length: 1,
            kind: "character".to_owned(),
            frequency,
            tier: "single".to_owned(),
            script_class: "common".to_owned(),
            source: "test".to_owned(),
            is_primary: true,
            match_cost: 0,
            explanation: String::new(),
        }
    }

    #[test]
    fn literal_u_wins() {
        let mut candidates = vec![
            candidate(0, "月", "yue", 10),
            candidate(1, "亚", "yae", 100),
        ];
        candidates.sort_by(|left, right| left.code.cmp(&right.code));
        let dictionary = Dictionary {
            candidates,
            schema_version: 4,
            all_wildcard_rankings: Vec::new(),
        };
        let results = dictionary.query(
            "yu",
            QueryOptions {
                script_mode: ScriptMode::All,
                ..QueryOptions::default()
            },
        );
        assert_eq!(results[0].candidate.text, "月");
        assert_eq!(results[0].wildcard_cost, 0);
        assert_eq!(results[1].wildcard_cost, 1);
    }

    #[test]
    fn relaxed_phrase_shape_matching_preserves_exact_prefix_priority() {
        let mut exact = candidate(0, "外套款", "wtka", 1);
        exact.initials_length = 2;
        exact.kind = "phrase".to_owned();
        exact.tier = "core".to_owned();
        let mut problem = candidate(1, "问题", "wtmskyrp", 100_000);
        problem.initials_length = 2;
        problem.kind = "phrase".to_owned();
        problem.tier = "core".to_owned();
        let mut candidates = vec![exact, problem];
        candidates.sort_by(|left, right| left.code.cmp(&right.code));
        let dictionary = Dictionary {
            candidates,
            schema_version: 4,
            all_wildcard_rankings: Vec::new(),
        };

        let results = dictionary.query(
            "wtk",
            QueryOptions {
                script_mode: ScriptMode::All,
                ..QueryOptions::default()
            },
        );
        assert_eq!(results[0].candidate.text, "外套款");
        let problem = results
            .iter()
            .find(|result| result.candidate.text == "问题")
            .unwrap();
        assert_eq!(problem.skip_cost, 2);

        let results = dictionary.query(
            "wtrp",
            QueryOptions {
                script_mode: ScriptMode::All,
                ..QueryOptions::default()
            },
        );
        assert_eq!(results[0].candidate.text, "问题");
        assert_eq!(results[0].skip_cost, 4);
    }

    #[test]
    fn randomized_queries_preserve_research_and_runtime_parity() {
        let mut candidates = (0..256)
            .map(|stable_id| {
                let code = base26_code(stable_id, 5);
                QueryCandidate {
                    stable_id,
                    text: format!("候选{stable_id}"),
                    code,
                    initials_length: stable_id % 4 + 1,
                    kind: if stable_id % 5 == 0 {
                        "character".to_owned()
                    } else {
                        "phrase".to_owned()
                    },
                    frequency: 10_000 - stable_id as i64,
                    tier: match stable_id % 4 {
                        0 => "single",
                        1 => "core",
                        2 => "proper-name",
                        _ => "extended",
                    }
                    .to_owned(),
                    script_class: match stable_id % 4 {
                        0 => "common",
                        1 => "simplified",
                        2 => "traditional",
                        _ => "ambiguous",
                    }
                    .to_owned(),
                    source: "randomized-test".to_owned(),
                    is_primary: stable_id % 3 != 0,
                    match_cost: (stable_id % 3) as u32,
                    explanation: String::new(),
                }
            })
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| {
            left.code
                .cmp(&right.code)
                .then(left.stable_id.cmp(&right.stable_id))
        });
        let dictionary = Dictionary {
            all_wildcard_rankings: Dictionary::build_all_wildcard_rankings(
                &candidates,
                PRECOMPUTED_ALL_WILDCARD_LENGTH,
            ),
            candidates,
            schema_version: 4,
        };
        let path = std::env::temp_dir().join(format!(
            "wiretype-random-parity-{}-{}.wtd",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        dictionary.compile_runtime(&path).unwrap();
        let runtime = RuntimeDictionary::open(&path).unwrap();

        let mut random = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..5_000 {
            random = next_random(random);
            let query = random_query(random);
            random = next_random(random);
            let options = QueryOptions {
                limit: (random as usize >> 3) % 24,
                script_mode: match random % 3 {
                    0 => ScriptMode::Simplified,
                    1 => ScriptMode::Traditional,
                    _ => ScriptMode::All,
                },
                include_extended: random & 0x10 != 0,
                include_proper_names: random & 0x20 != 0,
                personalize: false,
                required_initials_length: (random & 0x40 != 0).then_some((random as usize % 5) + 1),
            };
            assert_eq!(
                dictionary.query(&query, options),
                runtime.query(&query, options),
                "query={query:?}, options={options:?}"
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    fn next_random(value: u64) -> u64 {
        value
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407)
    }

    fn random_query(mut random: u64) -> String {
        let length = (random as usize % 9).min(8);
        let mut query = String::new();
        for _ in 0..length {
            random = next_random(random);
            query.push(match random % 34 {
                0 => '\'',
                1 => '0',
                2 => '中',
                3 => 'U',
                _ => char::from(b'a' + (random % 26) as u8),
            });
        }
        query
    }

    fn base26_code(mut value: usize, length: usize) -> String {
        let mut output = vec![b'a'; length];
        for character in output.iter_mut().rev() {
            *character = b'a' + (value % 26) as u8;
            value /= 26;
        }
        String::from_utf8(output).unwrap()
    }
}
