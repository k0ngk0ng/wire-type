use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use memmap2::{Mmap, MmapOptions};
use serde::Serialize;
use sha2::{Digest, Sha256};
use wiretype_core::{
    QueryCandidate, QueryMatch, QueryOptions, QueryResult, RankKey, adjusted_frequency,
    query_match, query_match_cost, segment_rank, tier_rank,
};

const MAGIC: &[u8; 8] = b"WTYPEIDX";
pub const RUNTIME_FORMAT_VERSION: u32 = 1;
pub const MIN_SUPPORTED_RUNTIME_FORMAT_VERSION: u32 = 1;
const HEADER_SIZE: usize = 192;
const RECORD_SIZE: usize = 56;
const MAX_ALL_WILDCARD_LENGTH: usize = 4;
const CHECKSUM_OFFSET: usize = 144;
const CHECKSUM_LENGTH: usize = 32;
const SCHEME_VERSION_OFFSET: usize = 176;
const CURRENT_SCHEME_VERSION: u32 = 1;
const MIN_SUPPORTED_SCHEME_VERSION: u32 = 1;
const MAX_RUNTIME_FILE_BYTES: u64 = 1_073_741_824;

const STABLE_ID_OFFSET: usize = 0;
const TEXT_OFFSET_OFFSET: usize = 4;
const TEXT_LENGTH_OFFSET: usize = 8;
const CODE_OFFSET_OFFSET: usize = 12;
const CODE_LENGTH_OFFSET: usize = 16;
const SOURCE_OFFSET_OFFSET: usize = 20;
const SOURCE_LENGTH_OFFSET: usize = 24;
const EXPLANATION_OFFSET_OFFSET: usize = 28;
const EXPLANATION_LENGTH_OFFSET: usize = 32;
const INITIALS_LENGTH_OFFSET: usize = 36;
const MATCH_COST_OFFSET: usize = 40;
const FREQUENCY_OFFSET: usize = 44;
const KIND_OFFSET: usize = 52;
const TIER_OFFSET: usize = 53;
const SCRIPT_OFFSET: usize = 54;
const FLAGS_OFFSET: usize = 55;

#[derive(Clone, Debug, Serialize)]
pub struct RuntimeBuildStats {
    pub format_version: u32,
    pub minimum_supported_format_version: u32,
    pub schema_version: i64,
    pub scheme_version: u32,
    pub candidate_count: usize,
    pub file_size: usize,
    pub string_bytes: usize,
    pub checksum_sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RuntimeValidation {
    pub format_version: u32,
    pub minimum_supported_format_version: u32,
    pub schema_version: i64,
    pub scheme_version: u32,
    pub candidate_count: usize,
    pub file_size: usize,
    pub checksum_sha256: String,
}

#[derive(Clone, Debug)]
struct RuntimeHeader {
    schema_version: i64,
    scheme_version: u32,
    candidate_count: usize,
    records_offset: usize,
    strings_offset: usize,
    strings_length: usize,
    text_index_offset: usize,
    text_index_count: usize,
    wildcard_offsets: [usize; MAX_ALL_WILDCARD_LENGTH],
    wildcard_counts: [usize; MAX_ALL_WILDCARD_LENGTH],
    file_length: usize,
    checksum: [u8; CHECKSUM_LENGTH],
}

#[derive(Debug)]
pub struct RuntimeDictionary {
    data: Mmap,
    header: RuntimeHeader,
}

#[derive(Clone, Debug)]
struct RuntimeMatch {
    candidate_index: usize,
    skip_cost: usize,
    wildcard_cost: u32,
    remaining_code_length: usize,
    segment_rank: u8,
    rank_key: RankKey,
}

#[derive(Clone, Copy)]
struct CandidateView<'a> {
    dictionary: &'a RuntimeDictionary,
    index: usize,
}

#[derive(Default)]
struct StringTable {
    bytes: Vec<u8>,
    entries: HashMap<String, (u32, u32)>,
}

impl StringTable {
    fn intern(&mut self, value: &str) -> Result<(u32, u32)> {
        if value.is_empty() {
            return Ok((0, 0));
        }
        if let Some(entry) = self.entries.get(value) {
            return Ok(*entry);
        }
        let offset =
            u32::try_from(self.bytes.len()).context("runtime string table exceeds 4 GiB")?;
        let length = u32::try_from(value.len()).context("runtime string exceeds 4 GiB")?;
        self.bytes.extend_from_slice(value.as_bytes());
        self.entries.insert(value.to_owned(), (offset, length));
        Ok((offset, length))
    }
}

impl RuntimeDictionary {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)
            .with_context(|| format!("failed to open runtime dictionary {}", path.display()))?;
        let file_length = file
            .metadata()
            .with_context(|| format!("failed to inspect runtime dictionary {}", path.display()))?
            .len();
        ensure!(
            file_length <= MAX_RUNTIME_FILE_BYTES,
            "runtime dictionary exceeds the 1 GiB safety limit"
        );
        // SAFETY: The mapping is read-only and owns its OS mapping independently
        // of the File handle. RuntimeDictionary never mutates or truncates it.
        let data = unsafe { MmapOptions::new().map(&file) }
            .with_context(|| format!("failed to map runtime dictionary {}", path.display()))?;
        let header = parse_header(&data)?;
        let dictionary = Self { data, header };
        dictionary.validate_structure()?;
        Ok(dictionary)
    }

    pub fn schema_version(&self) -> i64 {
        self.header.schema_version
    }

    pub fn scheme_version(&self) -> u32 {
        self.header.scheme_version
    }

    pub fn candidate_count(&self) -> usize {
        self.header.candidate_count
    }

    pub fn validation(&self) -> RuntimeValidation {
        RuntimeValidation {
            format_version: RUNTIME_FORMAT_VERSION,
            minimum_supported_format_version: MIN_SUPPORTED_RUNTIME_FORMAT_VERSION,
            schema_version: self.header.schema_version,
            scheme_version: self.header.scheme_version,
            candidate_count: self.header.candidate_count,
            file_size: self.header.file_length,
            checksum_sha256: checksum_hex(&self.header.checksum),
        }
    }

    pub(crate) fn verify_source_candidates(&self, candidates: &[QueryCandidate]) -> Result<()> {
        ensure!(
            candidates.len() == self.candidate_count(),
            "runtime candidate count differs from source"
        );
        for (index, expected) in candidates.iter().enumerate() {
            let actual = self.candidate(index);
            ensure!(
                actual.stable_id() == expected.stable_id,
                "stable id differs at {index}"
            );
            ensure!(actual.text() == expected.text, "text differs at {index}");
            ensure!(actual.code() == expected.code, "code differs at {index}");
            ensure!(
                actual.initials_length() == expected.initials_length,
                "initials length differs at {index}"
            );
            ensure!(actual.kind() == expected.kind, "kind differs at {index}");
            ensure!(
                actual.frequency() == expected.frequency,
                "frequency differs at {index}"
            );
            ensure!(actual.tier() == expected.tier, "tier differs at {index}");
            ensure!(
                actual.script_class() == expected.script_class,
                "script class differs at {index}"
            );
            ensure!(
                actual.source() == expected.source,
                "source differs at {index}"
            );
            ensure!(
                actual.is_primary() == expected.is_primary,
                "primary flag differs at {index}"
            );
            ensure!(
                actual.match_cost() == expected.match_cost,
                "match cost differs at {index}"
            );
            ensure!(
                actual.explanation() == expected.explanation,
                "explanation differs at {index}"
            );
        }
        Ok(())
    }

    pub fn candidates_for_text(&self, text: &str) -> Vec<QueryCandidate> {
        let start = self.text_index_partition_point(|candidate_text| candidate_text < text);
        let end = self.text_index_partition_point(|candidate_text| candidate_text <= text);
        (start..end)
            .map(|position| self.candidate(self.text_index_at(position)).to_owned())
            .collect()
    }

    pub fn query(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        let normalized = query.to_ascii_lowercase();
        if normalized.is_empty()
            || options.limit == 0
            || !normalized
                .bytes()
                .all(|character| character.is_ascii_lowercase())
        {
            return Vec::new();
        }

        let query_length = normalized.len();
        if query_length <= MAX_ALL_WILDCARD_LENGTH
            && normalized.bytes().all(|character| character == b'u')
        {
            return self.query_all_wildcards(query_length, options);
        }

        let wildcard_count = normalized
            .bytes()
            .filter(|character| *character == b'u')
            .count() as u32;
        if wildcard_count <= 2 {
            return self.query_prefix_groups(&normalized, wildcard_count, options);
        }
        self.query_scanned_wildcards(&normalized, options)
    }

    fn query_prefix_groups(
        &self,
        query: &str,
        wildcard_count: u32,
        options: QueryOptions,
    ) -> Vec<QueryResult> {
        let query_length = query.len();
        let groups = expanded_prefix_groups(query, wildcard_count as usize);
        let mut ordered: BTreeMap<RankKey, RuntimeMatch> = BTreeMap::new();
        let mut retained_by_text: HashMap<&str, RankKey> = HashMap::new();

        for wildcard_cost in 0..=wildcard_count {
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
            if ordered.len() == options.limit {
                break;
            }
        }
        if ordered.len() < options.limit && query.bytes().any(|character| character != b'u') {
            self.retain_relaxed_candidates(query, options, &mut ordered, &mut retained_by_text);
        }
        self.matches_to_results(ordered.into_values())
    }

    fn query_scanned_wildcards(&self, query: &str, options: QueryOptions) -> Vec<QueryResult> {
        let mut ordered: BTreeMap<RankKey, RuntimeMatch> = BTreeMap::new();
        let mut retained_by_text: HashMap<&str, RankKey> = HashMap::new();

        for candidate_index in 0..self.candidate_count() {
            let candidate = self.candidate(candidate_index);
            let Some(wildcard_cost) = query_match_cost(query, candidate.code()) else {
                continue;
            };
            self.retain_candidate(
                candidate_index,
                QueryMatch {
                    skip_cost: 0,
                    wildcard_cost,
                },
                query.len(),
                options,
                &mut ordered,
                &mut retained_by_text,
            );
        }
        if ordered.len() < options.limit && query.bytes().any(|character| character != b'u') {
            self.retain_relaxed_candidates(query, options, &mut ordered, &mut retained_by_text);
        }
        self.matches_to_results(ordered.into_values())
    }

    fn query_all_wildcards(&self, query_length: usize, options: QueryOptions) -> Vec<QueryResult> {
        let query = "u".repeat(query_length);
        let mut seen = HashSet::with_capacity(options.limit);
        let mut output = Vec::with_capacity(options.limit);
        for position in 0..self.header.wildcard_counts[query_length - 1] {
            let candidate_index = self.wildcard_index_at(query_length, position);
            let candidate = self.candidate(candidate_index);
            if !candidate.allowed(options) || !seen.insert(candidate.text()) {
                continue;
            }
            output.push(QueryResult {
                candidate: candidate.to_owned(),
                skip_cost: 0,
                wildcard_cost: query_match_cost(&query, candidate.code())
                    .expect("validated all-wildcard entry must match"),
                remaining_code_length: candidate.code().len().saturating_sub(query_length),
                segment_rank: segment_rank(query_length, candidate.initials_length()),
                personalization_score: 0,
            });
            if output.len() == options.limit {
                break;
            }
        }
        output
    }

    fn retain_candidate<'a>(
        &'a self,
        candidate_index: usize,
        query_match: QueryMatch,
        query_length: usize,
        options: QueryOptions,
        ordered: &mut BTreeMap<RankKey, RuntimeMatch>,
        retained_by_text: &mut HashMap<&'a str, RankKey>,
    ) {
        let candidate = self.candidate(candidate_index);
        if !candidate.allowed(options) {
            return;
        }
        let segment_rank = segment_rank(query_length, candidate.initials_length());
        let remaining_code_length = candidate.code().len().saturating_sub(query_length);
        let rank_key = runtime_rank_key(candidate, query_length, query_match);
        let current = RuntimeMatch {
            candidate_index,
            skip_cost: query_match.skip_cost,
            wildcard_cost: query_match.wildcard_cost,
            remaining_code_length,
            segment_rank,
            rank_key,
        };

        if let Some(previous_key) = retained_by_text.get(candidate.text()).cloned() {
            if previous_key <= current.rank_key {
                return;
            }
            ordered.remove(&previous_key);
        } else if ordered.len() == options.limit {
            let worst_key = ordered
                .last_key_value()
                .map(|(key, _)| key.clone())
                .expect("non-empty when result limit is reached");
            if worst_key <= current.rank_key {
                return;
            }
            let removed = ordered
                .remove(&worst_key)
                .expect("worst retained runtime candidate must exist");
            retained_by_text.remove(self.candidate(removed.candidate_index).text());
        }

        retained_by_text.insert(candidate.text(), current.rank_key.clone());
        ordered.insert(current.rank_key.clone(), current);
    }

    fn retain_relaxed_candidates<'a>(
        &'a self,
        query: &str,
        options: QueryOptions,
        ordered: &mut BTreeMap<RankKey, RuntimeMatch>,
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
                let groups = expanded_prefix_groups(initials_query, wildcard_count);
                for prefix in groups.iter().flatten() {
                    for candidate_index in self.prefix_range(prefix) {
                        let candidate = self.candidate(candidate_index);
                        if candidate.initials_length() != initials_length {
                            continue;
                        }
                        let Some(query_match) =
                            query_match(query, candidate.code(), candidate.initials_length())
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
                for candidate_index in 0..self.candidate_count() {
                    let candidate = self.candidate(candidate_index);
                    if candidate.initials_length() != initials_length {
                        continue;
                    }
                    let Some(query_match) =
                        query_match(query, candidate.code(), candidate.initials_length())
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

    fn matches_to_results(
        &self,
        matches: impl IntoIterator<Item = RuntimeMatch>,
    ) -> Vec<QueryResult> {
        matches
            .into_iter()
            .map(|matched| QueryResult {
                candidate: self.candidate(matched.candidate_index).to_owned(),
                skip_cost: matched.skip_cost,
                wildcard_cost: matched.wildcard_cost,
                remaining_code_length: matched.remaining_code_length,
                segment_rank: matched.segment_rank,
                personalization_score: 0,
            })
            .collect()
    }

    fn candidate(&self, index: usize) -> CandidateView<'_> {
        debug_assert!(index < self.header.candidate_count);
        CandidateView {
            dictionary: self,
            index,
        }
    }

    fn prefix_range(&self, prefix: &str) -> Range<usize> {
        let start = partition_point(self.header.candidate_count, |index| {
            self.candidate(index).code() < prefix
        });
        let mut end_prefix = prefix.to_owned();
        end_prefix.push(char::MAX);
        let end = partition_point(self.header.candidate_count, |index| {
            self.candidate(index).code() <= end_prefix.as_str()
        });
        start..end
    }

    fn text_index_at(&self, position: usize) -> usize {
        let offset = self.header.text_index_offset + position * 4;
        read_u32(&self.data, offset) as usize
    }

    fn text_index_partition_point(&self, mut predicate: impl FnMut(&str) -> bool) -> usize {
        partition_point(self.header.text_index_count, |position| {
            predicate(self.candidate(self.text_index_at(position)).text())
        })
    }

    fn wildcard_index_at(&self, query_length: usize, position: usize) -> usize {
        let offset = self.header.wildcard_offsets[query_length - 1] + position * 4;
        read_u32(&self.data, offset) as usize
    }

    fn validate_structure(&self) -> Result<()> {
        ensure!(
            self.header.text_index_count == self.header.candidate_count,
            "runtime text index count does not match candidate count"
        );
        let mut previous_code: Option<&str> = None;
        for index in 0..self.header.candidate_count {
            let candidate = self.candidate(index);
            candidate.validate()?;
            if let Some(previous) = previous_code {
                ensure!(
                    previous <= candidate.code(),
                    "runtime candidates are not code-sorted"
                );
            }
            previous_code = Some(candidate.code());
        }

        let mut previous_text: Option<&str> = None;
        for position in 0..self.header.text_index_count {
            let index = self.text_index_at(position);
            ensure!(
                index < self.header.candidate_count,
                "runtime text index is out of range"
            );
            let text = self.candidate(index).text();
            if let Some(previous) = previous_text {
                ensure!(previous <= text, "runtime text index is not sorted");
            }
            previous_text = Some(text);
        }

        for query_length in 1..=MAX_ALL_WILDCARD_LENGTH {
            let query = "u".repeat(query_length);
            let mut previous_key: Option<RankKey> = None;
            for position in 0..self.header.wildcard_counts[query_length - 1] {
                let index = self.wildcard_index_at(query_length, position);
                ensure!(
                    index < self.header.candidate_count,
                    "runtime wildcard index is out of range"
                );
                let candidate = self.candidate(index);
                let cost = query_match_cost(&query, candidate.code())
                    .context("runtime wildcard index contains a non-match")?;
                let key = runtime_rank_key(
                    candidate,
                    query_length,
                    QueryMatch {
                        skip_cost: 0,
                        wildcard_cost: cost,
                    },
                );
                if let Some(previous) = &previous_key {
                    ensure!(previous <= &key, "runtime wildcard ranking is not sorted");
                }
                previous_key = Some(key);
            }
        }
        Ok(())
    }
}

/// Validates the complete WTD header and section directory against an
/// arbitrary byte slice. This pure entry point is used by continuous fuzzing;
/// successful full-file loading still additionally validates every candidate,
/// text index and wildcard ranking through [`RuntimeDictionary::open`].
pub fn validate_runtime_header_bytes(data: &[u8]) -> Result<()> {
    parse_header(data).map(|_| ())
}

impl<'a> CandidateView<'a> {
    fn record_offset(self) -> usize {
        self.dictionary.header.records_offset + self.index * RECORD_SIZE
    }

    fn stable_id(self) -> usize {
        read_u32(
            &self.dictionary.data,
            self.record_offset() + STABLE_ID_OFFSET,
        ) as usize
    }

    fn text(self) -> &'a str {
        self.string(TEXT_OFFSET_OFFSET, TEXT_LENGTH_OFFSET)
    }

    fn code(self) -> &'a str {
        self.string(CODE_OFFSET_OFFSET, CODE_LENGTH_OFFSET)
    }

    fn source(self) -> &'a str {
        self.string(SOURCE_OFFSET_OFFSET, SOURCE_LENGTH_OFFSET)
    }

    fn explanation(self) -> &'a str {
        self.string(EXPLANATION_OFFSET_OFFSET, EXPLANATION_LENGTH_OFFSET)
    }

    fn string(self, relative_offset_field: usize, length_field: usize) -> &'a str {
        let record = self.record_offset();
        let relative = read_u32(&self.dictionary.data, record + relative_offset_field) as usize;
        let length = read_u32(&self.dictionary.data, record + length_field) as usize;
        let start = self.dictionary.header.strings_offset + relative;
        std::str::from_utf8(&self.dictionary.data[start..start + length])
            .expect("runtime strings are validated at open")
    }

    fn initials_length(self) -> usize {
        read_u32(
            &self.dictionary.data,
            self.record_offset() + INITIALS_LENGTH_OFFSET,
        ) as usize
    }

    fn match_cost(self) -> u32 {
        read_u32(
            &self.dictionary.data,
            self.record_offset() + MATCH_COST_OFFSET,
        )
    }

    fn frequency(self) -> i64 {
        read_i64(
            &self.dictionary.data,
            self.record_offset() + FREQUENCY_OFFSET,
        )
    }

    fn kind(self) -> &'static str {
        match self.dictionary.data[self.record_offset() + KIND_OFFSET] {
            0 => "character",
            1 => "phrase",
            _ => "invalid",
        }
    }

    fn tier(self) -> &'static str {
        match self.dictionary.data[self.record_offset() + TIER_OFFSET] {
            0 => "single",
            1 => "core",
            2 => "proper-name",
            3 => "extended",
            _ => "invalid",
        }
    }

    fn script_class(self) -> &'static str {
        match self.dictionary.data[self.record_offset() + SCRIPT_OFFSET] {
            0 => "common",
            1 => "simplified",
            2 => "traditional",
            3 => "ambiguous",
            4 => "compatibility",
            5 => "component",
            6 => "mixed",
            _ => "invalid",
        }
    }

    fn is_primary(self) -> bool {
        self.dictionary.data[self.record_offset() + FLAGS_OFFSET] & 1 != 0
    }

    fn allowed(self, options: QueryOptions) -> bool {
        options.script_mode.allows(self.script_class())
            && (self.tier() != "extended" || options.include_extended)
            && (self.tier() != "proper-name" || options.include_proper_names)
            && options
                .required_initials_length
                .is_none_or(|length| self.initials_length() == length)
    }

    fn to_owned(self) -> QueryCandidate {
        QueryCandidate {
            stable_id: self.stable_id(),
            text: self.text().to_owned(),
            code: self.code().to_owned(),
            initials_length: self.initials_length(),
            kind: self.kind().to_owned(),
            frequency: self.frequency(),
            tier: self.tier().to_owned(),
            script_class: self.script_class().to_owned(),
            source: self.source().to_owned(),
            is_primary: self.is_primary(),
            match_cost: self.match_cost(),
            explanation: self.explanation().to_owned(),
        }
    }

    fn validate(self) -> Result<()> {
        let record = self.record_offset();
        for (offset_field, length_field, label) in [
            (TEXT_OFFSET_OFFSET, TEXT_LENGTH_OFFSET, "text"),
            (CODE_OFFSET_OFFSET, CODE_LENGTH_OFFSET, "code"),
            (SOURCE_OFFSET_OFFSET, SOURCE_LENGTH_OFFSET, "source"),
            (
                EXPLANATION_OFFSET_OFFSET,
                EXPLANATION_LENGTH_OFFSET,
                "explanation",
            ),
        ] {
            let relative = read_u32(&self.dictionary.data, record + offset_field) as usize;
            let length = read_u32(&self.dictionary.data, record + length_field) as usize;
            ensure!(
                relative
                    .checked_add(length)
                    .is_some_and(|end| end <= self.dictionary.header.strings_length),
                "runtime candidate {label} is outside the string table"
            );
            let start = self.dictionary.header.strings_offset + relative;
            std::str::from_utf8(&self.dictionary.data[start..start + length])
                .with_context(|| format!("runtime candidate {label} is not UTF-8"))?;
        }
        ensure!(!self.text().is_empty(), "runtime candidate text is empty");
        ensure!(
            !self.code().is_empty()
                && self
                    .code()
                    .bytes()
                    .all(|character| character.is_ascii_lowercase()),
            "runtime candidate code is invalid"
        );
        ensure!(
            self.kind() != "invalid",
            "runtime candidate kind is invalid"
        );
        ensure!(
            self.tier() != "invalid",
            "runtime candidate tier is invalid"
        );
        ensure!(
            self.script_class() != "invalid",
            "runtime candidate script class is invalid"
        );
        Ok(())
    }
}

pub(crate) fn compile_runtime_dictionary(
    path: &Path,
    schema_version: i64,
    candidates: &[QueryCandidate],
) -> Result<RuntimeBuildStats> {
    ensure!(
        schema_version >= 4,
        "runtime dictionary requires schema v4 or newer"
    );
    ensure!(
        !candidates.is_empty(),
        "cannot compile an empty runtime dictionary"
    );
    ensure!(
        candidates.windows(2).all(|pair| {
            pair[0].code < pair[1].code
                || (pair[0].code == pair[1].code && pair[0].stable_id <= pair[1].stable_id)
        }),
        "runtime source candidates must be sorted by code"
    );

    let mut strings = StringTable::default();
    let mut records = Vec::with_capacity(candidates.len() * RECORD_SIZE);
    for candidate in candidates {
        let mut record = [0u8; RECORD_SIZE];
        put_u32(
            &mut record,
            STABLE_ID_OFFSET,
            u32::try_from(candidate.stable_id).context("stable id exceeds runtime format")?,
        );
        put_string_fields(
            &mut record,
            TEXT_OFFSET_OFFSET,
            TEXT_LENGTH_OFFSET,
            strings.intern(&candidate.text)?,
        );
        put_string_fields(
            &mut record,
            CODE_OFFSET_OFFSET,
            CODE_LENGTH_OFFSET,
            strings.intern(&candidate.code)?,
        );
        put_string_fields(
            &mut record,
            SOURCE_OFFSET_OFFSET,
            SOURCE_LENGTH_OFFSET,
            strings.intern(&candidate.source)?,
        );
        put_string_fields(
            &mut record,
            EXPLANATION_OFFSET_OFFSET,
            EXPLANATION_LENGTH_OFFSET,
            strings.intern(&candidate.explanation)?,
        );
        put_u32(
            &mut record,
            INITIALS_LENGTH_OFFSET,
            u32::try_from(candidate.initials_length)
                .context("initials length exceeds runtime format")?,
        );
        put_u32(&mut record, MATCH_COST_OFFSET, candidate.match_cost);
        put_i64(&mut record, FREQUENCY_OFFSET, candidate.frequency);
        record[KIND_OFFSET] = encode_kind(&candidate.kind)?;
        record[TIER_OFFSET] = encode_tier(&candidate.tier)?;
        record[SCRIPT_OFFSET] = encode_script(&candidate.script_class)?;
        record[FLAGS_OFFSET] = u8::from(candidate.is_primary);
        records.extend_from_slice(&record);
    }

    let mut text_index: Vec<usize> = (0..candidates.len()).collect();
    text_index.sort_unstable_by(|left, right| {
        let left = &candidates[*left];
        let right = &candidates[*right];
        left.text
            .cmp(&right.text)
            .then(left.match_cost.cmp(&right.match_cost))
            .then(right.is_primary.cmp(&left.is_primary))
            .then(left.stable_id.cmp(&right.stable_id))
    });
    let wildcard_rankings = build_all_wildcard_rankings(candidates);

    let records_offset = HEADER_SIZE;
    let strings_offset = records_offset + records.len();
    let text_index_offset = strings_offset + strings.bytes.len();
    let mut wildcard_offsets = [0usize; MAX_ALL_WILDCARD_LENGTH];
    let mut cursor = text_index_offset + text_index.len() * 4;
    for (index, ranking) in wildcard_rankings.iter().enumerate() {
        wildcard_offsets[index] = cursor;
        cursor += ranking.len() * 4;
    }

    let mut output = vec![0u8; HEADER_SIZE];
    output.extend_from_slice(&records);
    output.extend_from_slice(&strings.bytes);
    append_indices(&mut output, &text_index)?;
    for ranking in &wildcard_rankings {
        append_indices(&mut output, ranking)?;
    }

    output[0..8].copy_from_slice(MAGIC);
    put_u32(&mut output, 8, RUNTIME_FORMAT_VERSION);
    put_u32(&mut output, 12, HEADER_SIZE as u32);
    put_u32(
        &mut output,
        16,
        u32::try_from(schema_version).context("schema version exceeds runtime format")?,
    );
    put_u32(&mut output, 20, RECORD_SIZE as u32);
    put_u32(
        &mut output,
        24,
        u32::try_from(candidates.len()).context("candidate count exceeds runtime format")?,
    );
    put_u32(&mut output, 28, MAX_ALL_WILDCARD_LENGTH as u32);
    put_u64(&mut output, 32, records_offset as u64);
    put_u64(&mut output, 40, strings_offset as u64);
    put_u64(&mut output, 48, strings.bytes.len() as u64);
    put_u64(&mut output, 56, text_index_offset as u64);
    put_u64(&mut output, 64, text_index.len() as u64);
    for (index, offset) in wildcard_offsets.iter().enumerate() {
        put_u64(&mut output, 72 + index * 8, *offset as u64);
    }
    for (index, ranking) in wildcard_rankings.iter().enumerate() {
        put_u64(&mut output, 104 + index * 8, ranking.len() as u64);
    }
    let output_length = output.len() as u64;
    put_u64(&mut output, 136, output_length);
    put_u32(&mut output, SCHEME_VERSION_OFFSET, CURRENT_SCHEME_VERSION);
    let checksum: [u8; CHECKSUM_LENGTH] = Sha256::digest(&output[HEADER_SIZE..]).into();
    output[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_LENGTH].copy_from_slice(&checksum);

    write_atomically(path, &output)?;
    Ok(RuntimeBuildStats {
        format_version: RUNTIME_FORMAT_VERSION,
        minimum_supported_format_version: MIN_SUPPORTED_RUNTIME_FORMAT_VERSION,
        schema_version,
        scheme_version: CURRENT_SCHEME_VERSION,
        candidate_count: candidates.len(),
        file_size: output.len(),
        string_bytes: strings.bytes.len(),
        checksum_sha256: checksum_hex(&checksum),
    })
}

fn parse_header(data: &[u8]) -> Result<RuntimeHeader> {
    ensure!(
        data.len() >= HEADER_SIZE,
        "runtime dictionary header is truncated"
    );
    ensure!(&data[0..8] == MAGIC, "runtime dictionary magic is invalid");
    let format_version = read_u32(data, 8);
    ensure!(
        format_version >= MIN_SUPPORTED_RUNTIME_FORMAT_VERSION,
        "runtime dictionary format v{format_version} is older than minimum supported v{MIN_SUPPORTED_RUNTIME_FORMAT_VERSION}; rebuild it from the research SQLite database or use the bundled dictionary"
    );
    ensure!(
        format_version <= RUNTIME_FORMAT_VERSION,
        "runtime dictionary format v{format_version} is newer than maximum supported v{RUNTIME_FORMAT_VERSION}; update WireType before installing it"
    );
    ensure!(
        read_u32(data, 12) as usize == HEADER_SIZE,
        "runtime dictionary header size is invalid"
    );
    ensure!(
        read_u32(data, 20) as usize == RECORD_SIZE,
        "runtime dictionary record size is invalid"
    );
    ensure!(
        read_u32(data, 28) as usize == MAX_ALL_WILDCARD_LENGTH,
        "runtime dictionary wildcard directory is invalid"
    );
    let scheme_version = read_u32(data, SCHEME_VERSION_OFFSET);
    ensure!(
        scheme_version >= MIN_SUPPORTED_SCHEME_VERSION,
        "runtime dictionary encoding scheme v{scheme_version} is older than minimum supported v{MIN_SUPPORTED_SCHEME_VERSION}"
    );
    ensure!(
        scheme_version <= CURRENT_SCHEME_VERSION,
        "runtime dictionary encoding scheme v{scheme_version} is newer than maximum supported v{CURRENT_SCHEME_VERSION}"
    );

    let file_length = usize::try_from(read_u64(data, 136)).context("runtime file is too large")?;
    ensure!(
        file_length == data.len(),
        "runtime dictionary length does not match header"
    );
    let mut checksum = [0u8; CHECKSUM_LENGTH];
    checksum.copy_from_slice(&data[CHECKSUM_OFFSET..CHECKSUM_OFFSET + CHECKSUM_LENGTH]);
    let actual: [u8; CHECKSUM_LENGTH] = Sha256::digest(&data[HEADER_SIZE..]).into();
    ensure!(checksum == actual, "runtime dictionary checksum mismatch");

    let candidate_count = read_u32(data, 24) as usize;
    let records_offset =
        usize::try_from(read_u64(data, 32)).context("records offset is too large")?;
    let strings_offset =
        usize::try_from(read_u64(data, 40)).context("strings offset is too large")?;
    let strings_length =
        usize::try_from(read_u64(data, 48)).context("strings length is too large")?;
    let text_index_offset =
        usize::try_from(read_u64(data, 56)).context("text index offset is too large")?;
    let text_index_count =
        usize::try_from(read_u64(data, 64)).context("text index count is too large")?;
    let mut wildcard_offsets = [0usize; MAX_ALL_WILDCARD_LENGTH];
    let mut wildcard_counts = [0usize; MAX_ALL_WILDCARD_LENGTH];
    for index in 0..MAX_ALL_WILDCARD_LENGTH {
        wildcard_offsets[index] = usize::try_from(read_u64(data, 72 + index * 8))
            .context("wildcard offset is too large")?;
        wildcard_counts[index] = usize::try_from(read_u64(data, 104 + index * 8))
            .context("wildcard count is too large")?;
    }

    checked_section(
        records_offset,
        candidate_count,
        RECORD_SIZE,
        data.len(),
        "records",
    )?;
    checked_section(strings_offset, strings_length, 1, data.len(), "strings")?;
    checked_section(
        text_index_offset,
        text_index_count,
        4,
        data.len(),
        "text index",
    )?;
    for index in 0..MAX_ALL_WILDCARD_LENGTH {
        checked_section(
            wildcard_offsets[index],
            wildcard_counts[index],
            4,
            data.len(),
            "wildcard ranking",
        )?;
    }

    Ok(RuntimeHeader {
        schema_version: read_u32(data, 16) as i64,
        scheme_version,
        candidate_count,
        records_offset,
        strings_offset,
        strings_length,
        text_index_offset,
        text_index_count,
        wildcard_offsets,
        wildcard_counts,
        file_length,
        checksum,
    })
}

fn build_all_wildcard_rankings(
    candidates: &[QueryCandidate],
) -> [Vec<usize>; MAX_ALL_WILDCARD_LENGTH] {
    std::array::from_fn(|index| {
        let query_length = index + 1;
        let query = "u".repeat(query_length);
        let mut ranked: Vec<_> = candidates
            .iter()
            .enumerate()
            .filter_map(|(candidate_index, candidate)| {
                query_match_cost(&query, &candidate.code).map(|wildcard_cost| {
                    (
                        owned_rank_key(
                            candidate,
                            query_length,
                            QueryMatch {
                                skip_cost: 0,
                                wildcard_cost,
                            },
                        ),
                        candidate_index,
                    )
                })
            })
            .collect();
        ranked.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        ranked
            .into_iter()
            .map(|(_, candidate_index)| candidate_index)
            .collect()
    })
}

fn owned_rank_key(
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

fn runtime_rank_key(
    candidate: CandidateView<'_>,
    query_length: usize,
    query_match: QueryMatch,
) -> RankKey {
    let segment_rank = segment_rank(query_length, candidate.initials_length());
    RankKey {
        skip_cost: query_match.skip_cost,
        wildcard_cost: query_match.wildcard_cost,
        match_cost: candidate.match_cost(),
        tier_rank: tier_rank(candidate.tier()),
        negative_adjusted_frequency: -adjusted_frequency(candidate.frequency(), segment_rank),
        segment_rank,
        remaining_code_length: candidate.code().len().saturating_sub(query_length),
        stable_id: candidate.stable_id(),
    }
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

fn encode_kind(value: &str) -> Result<u8> {
    match value {
        "character" => Ok(0),
        "phrase" => Ok(1),
        _ => bail!("unsupported runtime candidate kind {value:?}"),
    }
}

fn encode_tier(value: &str) -> Result<u8> {
    match value {
        "single" => Ok(0),
        "core" => Ok(1),
        "proper-name" => Ok(2),
        "extended" => Ok(3),
        _ => bail!("unsupported runtime candidate tier {value:?}"),
    }
}

fn encode_script(value: &str) -> Result<u8> {
    match value {
        "common" => Ok(0),
        "simplified" => Ok(1),
        "traditional" => Ok(2),
        "ambiguous" => Ok(3),
        "compatibility" => Ok(4),
        "component" => Ok(5),
        "mixed" => Ok(6),
        _ => bail!("unsupported runtime script class {value:?}"),
    }
}

fn checked_section(
    offset: usize,
    count: usize,
    item_size: usize,
    file_length: usize,
    label: &str,
) -> Result<()> {
    let length = count
        .checked_mul(item_size)
        .with_context(|| format!("runtime {label} length overflow"))?;
    ensure!(
        offset
            .checked_add(length)
            .is_some_and(|end| end <= file_length),
        "runtime {label} is outside the file"
    );
    Ok(())
}

fn append_indices(output: &mut Vec<u8>, indices: &[usize]) -> Result<()> {
    for index in indices {
        output.extend_from_slice(
            &u32::try_from(*index)
                .context("runtime candidate index exceeds format")?
                .to_le_bytes(),
        );
    }
    Ok(())
}

fn put_string_fields(
    output: &mut [u8],
    offset_field: usize,
    length_field: usize,
    value: (u32, u32),
) {
    put_u32(output, offset_field, value.0);
    put_u32(output, length_field, value.1);
}

fn put_u32(output: &mut [u8], offset: usize, value: u32) {
    output[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(output: &mut [u8], offset: usize, value: u64) {
    output[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn put_i64(output: &mut [u8], offset: usize, value: i64) {
    output[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(input: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        input[offset..offset + 4]
            .try_into()
            .expect("checked u32 range"),
    )
}

fn read_u64(input: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(
        input[offset..offset + 8]
            .try_into()
            .expect("checked u64 range"),
    )
}

fn read_i64(input: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes(
        input[offset..offset + 8]
            .try_into()
            .expect("checked i64 range"),
    )
}

fn partition_point(length: usize, mut predicate: impl FnMut(usize) -> bool) -> usize {
    let mut left = 0usize;
    let mut right = length;
    while left < right {
        let middle = left + (right - left) / 2;
        if predicate(middle) {
            left = middle + 1;
        } else {
            right = middle;
        }
    }
    left
}

fn checksum_hex(checksum: &[u8; CHECKSUM_LENGTH]) -> String {
    checksum.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn write_atomically(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .context("runtime dictionary output path has no file name")?;
    let temporary = path.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    let result = (|| -> Result<()> {
        let mut file = File::create(&temporary)
            .with_context(|| format!("failed to create {}", temporary.display()))?;
        file.write_all(data)?;
        file.sync_all()?;
        replace_file(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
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
        fs::remove_file(destination)
            .with_context(|| format!("failed to replace {}", destination.display()))?;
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
    use wiretype_core::ScriptMode;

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
            explanation: "test".to_owned(),
        }
    }

    #[test]
    fn compiled_runtime_preserves_queries_and_text_lookup() {
        let mut candidates = vec![
            candidate(0, "月", "yue", 10),
            candidate(1, "亚", "yae", 100),
            candidate(2, "明", "mry", 50),
        ];
        candidates.sort_by(|left, right| left.code.cmp(&right.code));
        let path = temporary_path("roundtrip");
        compile_runtime_dictionary(&path, 4, &candidates).unwrap();
        let runtime = RuntimeDictionary::open(&path).unwrap();
        let results = runtime.query(
            "yu",
            QueryOptions {
                script_mode: ScriptMode::All,
                ..QueryOptions::default()
            },
        );
        assert_eq!(results[0].candidate.text, "月");
        assert_eq!(results[0].wildcard_cost, 0);
        assert_eq!(runtime.candidates_for_text("明")[0].code, "mry");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn compiled_runtime_supports_relaxed_phrase_shape_matching() {
        let mut exact = candidate(0, "外套款", "wtka", 1);
        exact.initials_length = 2;
        exact.kind = "phrase".to_owned();
        exact.tier = "core".to_owned();
        let mut problem = candidate(1, "问题", "wtmskyrp", 100_000);
        problem.initials_length = 2;
        problem.kind = "phrase".to_owned();
        problem.tier = "core".to_owned();
        let path = temporary_path("relaxed-shape");
        compile_runtime_dictionary(&path, 4, &[exact, problem]).unwrap();
        let runtime = RuntimeDictionary::open(&path).unwrap();

        let results = runtime.query(
            "wtk",
            QueryOptions {
                script_mode: ScriptMode::All,
                ..QueryOptions::default()
            },
        );
        assert_eq!(results[0].candidate.text, "外套款");
        assert_eq!(results[1].candidate.text, "问题");
        assert_eq!(results[1].skip_cost, 2);
        assert_eq!(
            runtime.query(
                "wtrp",
                QueryOptions {
                    script_mode: ScriptMode::All,
                    ..QueryOptions::default()
                },
            )[0]
            .candidate
            .text,
            "问题"
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn query_can_require_an_exact_initials_length() {
        let mut two = candidate(0, "二字", "yhrx", 100);
        two.initials_length = 2;
        two.kind = "phrase".to_owned();
        two.tier = "core".to_owned();
        let mut three = candidate(1, "三字词", "yhry", 200);
        three.initials_length = 3;
        three.kind = "phrase".to_owned();
        three.tier = "core".to_owned();
        let path = temporary_path("initials-length");
        compile_runtime_dictionary(&path, 4, &[two, three]).unwrap();
        let runtime = RuntimeDictionary::open(&path).unwrap();

        let results = runtime.query(
            "yhr",
            QueryOptions {
                script_mode: ScriptMode::All,
                required_initials_length: Some(2),
                ..QueryOptions::default()
            },
        );
        assert_eq!(
            results
                .iter()
                .map(|result| result.candidate.text.as_str())
                .collect::<Vec<_>>(),
            ["二字"]
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn checksum_rejects_damage() {
        let candidates = vec![candidate(0, "明", "mry", 50)];
        let path = temporary_path("damage");
        compile_runtime_dictionary(&path, 4, &candidates).unwrap();
        let mut data = fs::read(&path).unwrap();
        let last = data.len() - 1;
        data[last] ^= 1;
        fs::write(&path, data).unwrap();
        assert!(RuntimeDictionary::open(&path).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn format_and_scheme_compatibility_boundaries_are_explicit() {
        let path = temporary_path("compatibility-boundaries");
        compile_runtime_dictionary(&path, 4, &[candidate(0, "明", "mry", 50)]).unwrap();
        let original = fs::read(&path).unwrap();

        let mut older_format = original.clone();
        put_u32(&mut older_format, 8, 0);
        fs::write(&path, older_format).unwrap();
        let error = RuntimeDictionary::open(&path).unwrap_err().to_string();
        assert!(error.contains("older than minimum supported v1"));

        let mut newer_format = original.clone();
        put_u32(&mut newer_format, 8, RUNTIME_FORMAT_VERSION + 1);
        fs::write(&path, newer_format).unwrap();
        let error = RuntimeDictionary::open(&path).unwrap_err().to_string();
        assert!(error.contains("newer than maximum supported v1"));

        let mut older_scheme = original.clone();
        put_u32(&mut older_scheme, SCHEME_VERSION_OFFSET, 0);
        fs::write(&path, older_scheme).unwrap();
        let error = RuntimeDictionary::open(&path).unwrap_err().to_string();
        assert!(error.contains("encoding scheme v0 is older"));

        let mut newer_scheme = original;
        put_u32(
            &mut newer_scheme,
            SCHEME_VERSION_OFFSET,
            CURRENT_SCHEME_VERSION + 1,
        );
        fs::write(&path, newer_scheme).unwrap();
        let error = RuntimeDictionary::open(&path).unwrap_err().to_string();
        assert!(error.contains("encoding scheme v2 is newer"));

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn arbitrary_byte_streams_never_panic_the_runtime_header_parser() {
        let mut random = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..10_000 {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let length = (random as usize) % 1_024;
            let mut bytes = vec![0u8; length];
            for byte in &mut bytes {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                *byte = random as u8;
            }
            assert!(std::panic::catch_unwind(|| parse_header(&bytes)).is_ok());
        }
    }

    fn temporary_path(label: &str) -> std::path::PathBuf {
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("test")
            .replace(':', "_");
        std::env::temp_dir().join(format!(
            "wiretype-{label}-{}-{}.wtd",
            std::process::id(),
            thread_name,
        ))
    }
}
