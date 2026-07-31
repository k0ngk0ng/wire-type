from __future__ import annotations

import json
import os
import sqlite3
from collections import Counter, defaultdict
from dataclasses import dataclass, replace
from functools import lru_cache
from pathlib import Path
from typing import Any, Mapping, Sequence

from .data_sources import (
    CharacterCodeVariantEntry,
    JiebaLexiconEntry,
    ManualPhrasePronunciationEntry,
    PhrasePronunciationEntry,
    ScriptMappingEntry,
    is_cjk_character,
    source_manifest,
)
from .encoding import (
    COMPONENT_NORMALIZATIONS,
    EncodingEngine,
    SCHEME_VERSION,
    pinyin_initial,
    pinyin_spelling,
    primary_pinyin,
)
from .evaluation import (
    PRIMARY_SCHEMES,
    CharacterEntry,
    Scheme,
    all_schemes,
    codes_for_scheme,
    evaluate_scheme,
)


SCHEMA_VERSION = 4

SCOPE_DEFINITIONS = (
    (
        "all-encodable",
        "字形词典中所有能生成音首的汉字；每个字权重相同",
        "uniform",
    ),
    (
        "frequency-known",
        "同时具有 jieba 单字频率的全部可编码汉字",
        "jieba-frequency",
    ),
    ("top-3500", "按 jieba 单字频率排序的前 3,500 个可编码汉字", "jieba-frequency"),
    ("top-500", "按 jieba 单字频率排序的前 500 个可编码汉字", "jieba-frequency"),
)


@dataclass(frozen=True)
class CharacterPronunciationRecord:
    pinyin: str
    initial: str
    source: str
    evidence_frequency: int
    evidence_share: float
    is_primary: bool
    is_default: bool
    match_cost: int


@dataclass(frozen=True)
class PhrasePronunciationRecord:
    syllables: tuple[str, ...]
    source: str
    source_priority: int
    note: str
    is_primary: bool


@dataclass(frozen=True)
class _SegmentedPhrasePronunciation:
    syllables: tuple[str, ...]
    manual_segments: tuple[str, ...]
    manual_character_count: int
    segment_length_score: int


SCHEMA_SQL = """
PRAGMA foreign_keys = ON;
PRAGMA user_version = 4;

CREATE TABLE metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE characters (
    character TEXT PRIMARY KEY,
    unicode_codepoint INTEGER NOT NULL,
    script_class TEXT NOT NULL CHECK (
        script_class IN (
            'common', 'simplified', 'traditional', 'ambiguous',
            'compatibility', 'component'
        )
    ),
    primary_pinyin TEXT,
    pinyin_aliases_json TEXT NOT NULL,
    initial TEXT,
    radical TEXT,
    decomposition TEXT,
    definition TEXT,
    frequency INTEGER,
    frequency_rank INTEGER,
    encodable INTEGER NOT NULL CHECK (encodable IN (0, 1)),
    shallow_components_json TEXT NOT NULL,
    terminal_components_json TEXT NOT NULL,
    progressive_components_json TEXT NOT NULL
) WITHOUT ROWID;

CREATE INDEX characters_script_class_idx
ON characters(script_class, frequency_rank);

CREATE INDEX characters_frequency_rank_idx
ON characters(frequency_rank)
WHERE frequency_rank IS NOT NULL;

CREATE INDEX characters_initial_idx
ON characters(initial);

CREATE TABLE character_pronunciations (
    character TEXT NOT NULL REFERENCES characters(character),
    pronunciation_index INTEGER NOT NULL,
    pinyin TEXT NOT NULL,
    initial TEXT NOT NULL,
    source TEXT NOT NULL,
    evidence_frequency INTEGER NOT NULL,
    evidence_share REAL NOT NULL CHECK (evidence_share >= 0 AND evidence_share <= 1),
    is_primary INTEGER NOT NULL CHECK (is_primary IN (0, 1)),
    is_default INTEGER NOT NULL CHECK (is_default IN (0, 1)),
    match_cost INTEGER NOT NULL CHECK (match_cost >= 0),
    PRIMARY KEY (character, pronunciation_index),
    UNIQUE (character, pinyin)
) WITHOUT ROWID;

CREATE INDEX character_pronunciations_initial_idx
ON character_pronunciations(initial, is_default, match_cost);

CREATE TABLE jieba_lexicon (
    word TEXT PRIMARY KEY,
    frequency INTEGER NOT NULL,
    frequency_rank INTEGER NOT NULL,
    part_of_speech TEXT NOT NULL,
    character_length INTEGER NOT NULL CHECK (character_length > 0),
    is_single_character INTEGER NOT NULL CHECK (is_single_character IN (0, 1))
) WITHOUT ROWID;

CREATE INDEX jieba_lexicon_kind_rank_idx
ON jieba_lexicon(is_single_character, frequency_rank);

CREATE INDEX jieba_lexicon_length_rank_idx
ON jieba_lexicon(character_length, frequency_rank);

CREATE TABLE phrase_pronunciations (
    word TEXT NOT NULL REFERENCES jieba_lexicon(word),
    pronunciation_index INTEGER NOT NULL,
    syllables_json TEXT NOT NULL,
    initials TEXT NOT NULL,
    source TEXT NOT NULL,
    source_priority INTEGER NOT NULL,
    note TEXT NOT NULL,
    is_primary INTEGER NOT NULL CHECK (is_primary IN (0, 1)),
    PRIMARY KEY (word, pronunciation_index)
) WITHOUT ROWID;

CREATE INDEX phrase_pronunciations_initials_idx
ON phrase_pronunciations(initials, is_primary);

CREATE TABLE lexicon_tiers (
    word TEXT PRIMARY KEY REFERENCES jieba_lexicon(word),
    tier TEXT NOT NULL CHECK (tier IN ('single', 'core', 'extended', 'proper-name')),
    reason TEXT NOT NULL
) WITHOUT ROWID;

CREATE INDEX lexicon_tiers_tier_idx
ON lexicon_tiers(tier, word);

CREATE TABLE script_variants (
    source_character TEXT NOT NULL,
    target_character TEXT NOT NULL,
    relation TEXT NOT NULL CHECK (
        relation IN ('simplified-to-traditional', 'traditional-to-simplified')
    ),
    target_index INTEGER NOT NULL,
    source_name TEXT NOT NULL,
    PRIMARY KEY (source_character, target_character, relation)
) WITHOUT ROWID;

CREATE INDEX script_variants_target_idx
ON script_variants(target_character, relation);

CREATE TABLE lexicon_scripts (
    word TEXT PRIMARY KEY REFERENCES jieba_lexicon(word),
    script_class TEXT NOT NULL CHECK (
        script_class IN ('common', 'simplified', 'traditional', 'mixed', 'ambiguous')
    ),
    reason TEXT NOT NULL
) WITHOUT ROWID;

CREATE INDEX lexicon_scripts_class_idx
ON lexicon_scripts(script_class, word);

CREATE TABLE component_normalizations (
    component TEXT PRIMARY KEY,
    normalized_character TEXT NOT NULL,
    normalized_name TEXT NOT NULL,
    code TEXT NOT NULL,
    notes TEXT NOT NULL,
    source TEXT NOT NULL,
    examples_json TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE schemes (
    name TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    strategy TEXT NOT NULL,
    max_suffix INTEGER,
    is_primary INTEGER NOT NULL CHECK (is_primary IN (0, 1))
) WITHOUT ROWID;

CREATE TABLE codes (
    character TEXT NOT NULL REFERENCES characters(character),
    scheme TEXT NOT NULL REFERENCES schemes(name),
    code TEXT NOT NULL,
    code_length INTEGER NOT NULL,
    PRIMARY KEY (character, scheme)
) WITHOUT ROWID;

CREATE INDEX codes_scheme_code_idx
ON codes(scheme, code);

CREATE TABLE character_code_variants (
    character TEXT NOT NULL REFERENCES characters(character),
    variant_index INTEGER NOT NULL,
    code TEXT NOT NULL,
    initial TEXT NOT NULL,
    shape_suffix TEXT NOT NULL,
    variant_kind TEXT NOT NULL CHECK (
        variant_kind IN ('primary', 'pronunciation-alias', 'decomposition-alias')
    ),
    pronunciation TEXT NOT NULL,
    components_json TEXT NOT NULL,
    source TEXT NOT NULL,
    is_primary INTEGER NOT NULL CHECK (is_primary IN (0, 1)),
    is_default INTEGER NOT NULL CHECK (is_default IN (0, 1)),
    match_cost INTEGER NOT NULL CHECK (match_cost >= 0),
    explanation TEXT NOT NULL,
    PRIMARY KEY (character, variant_index),
    UNIQUE (character, code, variant_kind, pronunciation, components_json)
) WITHOUT ROWID;

CREATE INDEX character_code_variants_code_idx
ON character_code_variants(code, is_default, match_cost);

CREATE TABLE phrase_codes (
    word TEXT NOT NULL REFERENCES jieba_lexicon(word),
    pronunciation_index INTEGER NOT NULL,
    code TEXT NOT NULL,
    code_length INTEGER NOT NULL,
    initials TEXT NOT NULL,
    shape_suffix TEXT NOT NULL,
    scheme_version TEXT NOT NULL,
    match_cost INTEGER NOT NULL CHECK (match_cost >= 0),
    is_primary INTEGER NOT NULL CHECK (is_primary IN (0, 1)),
    PRIMARY KEY (word, pronunciation_index),
    FOREIGN KEY (word, pronunciation_index)
        REFERENCES phrase_pronunciations(word, pronunciation_index)
) WITHOUT ROWID;

CREATE INDEX phrase_codes_code_idx
ON phrase_codes(code, is_primary, match_cost);

CREATE TABLE encoding_failures (
    entry_type TEXT NOT NULL CHECK (entry_type IN ('character', 'phrase')),
    text TEXT NOT NULL,
    reason TEXT NOT NULL,
    details TEXT NOT NULL,
    PRIMARY KEY (entry_type, text)
) WITHOUT ROWID;

CREATE TABLE scopes (
    name TEXT PRIMARY KEY,
    description TEXT NOT NULL,
    weighting TEXT NOT NULL
) WITHOUT ROWID;

CREATE TABLE scope_members (
    scope TEXT NOT NULL REFERENCES scopes(name),
    character TEXT NOT NULL REFERENCES characters(character),
    rank INTEGER NOT NULL,
    weight INTEGER NOT NULL,
    PRIMARY KEY (scope, character)
) WITHOUT ROWID;

CREATE INDEX scope_members_scope_rank_idx
ON scope_members(scope, rank);

CREATE TABLE scheme_stats (
    scope TEXT NOT NULL REFERENCES scopes(name),
    scheme TEXT NOT NULL REFERENCES schemes(name),
    entry_count INTEGER NOT NULL,
    distinct_code_count INTEGER NOT NULL,
    mean_code_length REAL NOT NULL,
    code_space_repeat_rate REAL NOT NULL,
    unique_entry_rate REAL NOT NULL,
    weighted_ambiguous_rate REAL NOT NULL,
    exact_group_p90 INTEGER NOT NULL,
    max_exact_group_size INTEGER NOT NULL,
    weighted_top1_at_2 REAL NOT NULL,
    weighted_top1_at_3 REAL NOT NULL,
    weighted_top5_at_2 REAL NOT NULL,
    weighted_top5_at_3 REAL NOT NULL,
    weighted_top5_at_4 REAL NOT NULL,
    metrics_json TEXT NOT NULL,
    PRIMARY KEY (scope, scheme)
) WITHOUT ROWID;

CREATE TABLE collision_groups (
    scope TEXT NOT NULL REFERENCES scopes(name),
    scheme TEXT NOT NULL REFERENCES schemes(name),
    code TEXT NOT NULL,
    group_size INTEGER NOT NULL,
    total_weight INTEGER NOT NULL,
    characters_json TEXT NOT NULL,
    PRIMARY KEY (scope, scheme, code)
) WITHOUT ROWID;

CREATE INDEX collision_groups_largest_idx
ON collision_groups(scope, scheme, group_size DESC, total_weight DESC);

CREATE VIEW jieba_phrases AS
SELECT word, frequency, frequency_rank, part_of_speech, character_length
FROM jieba_lexicon
WHERE is_single_character = 0;

CREATE VIEW character_codebook AS
SELECT
    c.character,
    c.script_class,
    c.primary_pinyin,
    c.initial,
    c.radical,
    c.decomposition,
    c.frequency,
    c.frequency_rank,
    MAX(CASE WHEN x.scheme = 'sound' THEN x.code END) AS sound_code,
    MAX(CASE WHEN x.scheme = 'shallow-full' THEN x.code END) AS shallow_code,
    MAX(CASE WHEN x.scheme = 'terminal-full' THEN x.code END) AS terminal_code,
    MAX(CASE WHEN x.scheme = 'progressive-full' THEN x.code END) AS progressive_code,
    MAX(CASE WHEN x.scheme = 'pinyin-fallback-full' THEN x.code END) AS pinyin_fallback_code,
    MAX(CASE WHEN x.scheme = 'readable-fallback-full' THEN x.code END) AS readable_fallback_code
FROM characters AS c
LEFT JOIN codes AS x ON x.character = c.character
GROUP BY c.character;

CREATE VIEW phrase_codebook AS
SELECT
    l.word,
    l.frequency,
    l.frequency_rank,
    l.part_of_speech,
    l.character_length,
    t.tier,
    s.script_class,
    p.syllables_json,
    p.initials,
    p.source AS pronunciation_source,
    p.source_priority,
    p.note AS pronunciation_note,
    x.code,
    x.shape_suffix,
    x.scheme_version,
    x.match_cost
FROM jieba_lexicon AS l
JOIN lexicon_tiers AS t ON t.word = l.word
JOIN lexicon_scripts AS s ON s.word = l.word
JOIN phrase_pronunciations AS p
    ON p.word = l.word AND p.is_primary = 1
JOIN phrase_codes AS x
    ON x.word = p.word
   AND x.pronunciation_index = p.pronunciation_index
   AND x.is_primary = 1
WHERE l.is_single_character = 0;
"""


COMMON_READING_MIN_EVIDENCE = 300
COMMON_READING_MIN_SHARE = 0.005
RARE_READING_MIN_EVIDENCE = 5


def _script_sets(
    script_mapping_rows: Sequence[ScriptMappingEntry],
) -> tuple[set[str], set[str]]:
    simplified = {
        row.source_character
        for row in script_mapping_rows
        if row.relation == "simplified-to-traditional"
        and row.source_character != row.target_character
    }
    traditional = {
        row.source_character
        for row in script_mapping_rows
        if row.relation == "traditional-to-simplified"
        and row.source_character != row.target_character
    }
    return simplified, traditional


def _classify_character_script(
    character: str,
    *,
    encodable: bool,
    simplified: set[str],
    traditional: set[str],
) -> str:
    codepoint = ord(character)
    if 0xF900 <= codepoint <= 0xFAFF:
        return "compatibility"
    if not encodable:
        return "component"
    in_simplified = character in simplified
    in_traditional = character in traditional
    if in_simplified and in_traditional:
        return "ambiguous"
    if in_simplified:
        return "simplified"
    if in_traditional:
        return "traditional"
    return "common"


def _build_character_pronunciation_records(
    records: Mapping[str, Mapping[str, Any]],
    lexicon_rows: Sequence[JiebaLexiconEntry],
    phrase_pronunciation_rows: Sequence[PhrasePronunciationEntry],
) -> dict[str, list[CharacterPronunciationRecord]]:
    word_frequency = {entry.word: entry.frequency for entry in lexicon_rows}
    evidence: dict[str, Counter[str]] = defaultdict(Counter)
    for entry in phrase_pronunciation_rows:
        frequency = word_frequency.get(entry.word)
        if frequency is None:
            continue
        for character, syllable in zip(entry.word, entry.syllables):
            spelling = pinyin_spelling(syllable)
            if spelling:
                evidence[character][spelling] += frequency

    result: dict[str, list[CharacterPronunciationRecord]] = {}
    for character, record in records.items():
        if not is_cjk_character(character):
            continue
        primary = pinyin_spelling(primary_pinyin(record))
        primary_initial = pinyin_initial(primary)
        total_evidence = sum(evidence[character].values())
        rows: list[CharacterPronunciationRecord] = []
        if primary and primary_initial:
            rows.append(
                CharacterPronunciationRecord(
                    pinyin=primary,
                    initial=primary_initial,
                    source="make-me-a-hanzi",
                    evidence_frequency=evidence[character].get(primary, 0),
                    evidence_share=(
                        evidence[character].get(primary, 0) / total_evidence
                        if total_evidence
                        else 0.0
                    ),
                    is_primary=True,
                    is_default=True,
                    match_cost=0,
                )
            )
        for spelling, frequency in evidence[character].most_common():
            if spelling == primary or frequency < RARE_READING_MIN_EVIDENCE:
                continue
            initial = pinyin_initial(spelling)
            if initial is None:
                continue
            evidence_share = frequency / total_evidence if total_evidence else 0.0
            is_default = (
                frequency >= COMMON_READING_MIN_EVIDENCE
                and evidence_share >= COMMON_READING_MIN_SHARE
            )
            rows.append(
                CharacterPronunciationRecord(
                    pinyin=spelling,
                    initial=initial,
                    source="phrase-pinyin-data-derived",
                    evidence_frequency=frequency,
                    evidence_share=evidence_share,
                    is_primary=False,
                    is_default=is_default,
                    match_cost=1 if is_default else 3,
                )
            )
        if rows:
            result[character] = rows
    return result


def _build_dictionary_entries(
    records: Mapping[str, Mapping[str, Any]],
    frequency_rows: Sequence[tuple[str, int]],
    engine: EncodingEngine,
    character_pronunciations: Mapping[
        str, Sequence[CharacterPronunciationRecord]
    ],
) -> tuple[list[CharacterEntry], dict[str, int], dict[str, int]]:
    frequency_by_character = dict(frequency_rows)
    frequency_rank = {
        character: rank
        for rank, (character, _) in enumerate(frequency_rows, start=1)
    }
    entries: list[CharacterEntry] = []
    for character in sorted(records, key=ord):
        if not is_cjk_character(character):
            continue
        initial = engine.character_initial(character)
        if not initial:
            continue
        record = records[character]
        pronunciations = tuple(
            row.pinyin
            for row in character_pronunciations.get(character, ())
            if row.is_default
        )
        entries.append(
            CharacterEntry(
                rank=len(entries) + 1,
                source_rank=frequency_rank.get(character, 0),
                character=character,
                frequency=frequency_by_character.get(character, 1),
                pinyin=primary_pinyin(record) or "",
                pinyin_aliases=pronunciations[1:],
                initial=initial,
                radical=str(record.get("radical") or ""),
                decomposition=str(record.get("decomposition") or ""),
                shallow_components=engine.shallow_components(character),
                terminal_components=engine.terminal_components(character),
                progressive_components=engine.progressive_components(character),
            )
        )
    return entries, frequency_by_character, frequency_rank


def _scope_entries(
    all_entries: Sequence[CharacterEntry],
    frequency_by_character: Mapping[str, int],
    frequency_rank: Mapping[str, int],
) -> dict[str, list[CharacterEntry]]:
    by_character = {entry.character: entry for entry in all_entries}
    ranked = [
        by_character[character]
        for character, _ in sorted(
            frequency_by_character.items(),
            key=lambda item: (-item[1], item[0]),
        )
        if character in by_character
    ]

    uniform = [
        replace(entry, rank=rank, source_rank=0, frequency=1)
        for rank, entry in enumerate(all_entries, start=1)
    ]
    frequency_known = [
        replace(
            entry,
            rank=rank,
            source_rank=frequency_rank[entry.character],
            frequency=frequency_by_character[entry.character],
        )
        for rank, entry in enumerate(ranked, start=1)
    ]
    return {
        "all-encodable": uniform,
        "frequency-known": frequency_known,
        "top-3500": frequency_known[:3500],
        "top-500": frequency_known[:500],
    }


def _metadata_rows(
    records: Mapping[str, Mapping[str, Any]],
    all_entries: Sequence[CharacterEntry],
    frequency_by_character: Mapping[str, int],
    lexicon_rows: Sequence[JiebaLexiconEntry],
    phrase_pronunciation_rows: Sequence[PhrasePronunciationEntry],
    manual_phrase_pronunciation_rows: Sequence[ManualPhrasePronunciationEntry],
    character_pronunciations: Mapping[
        str, Sequence[CharacterPronunciationRecord]
    ],
    script_mapping_rows: Sequence[ScriptMappingEntry],
    character_code_variant_rows: Sequence[CharacterCodeVariantEntry],
) -> list[tuple[str, str]]:
    cjk_count = sum(1 for character in records if is_cjk_character(character))
    rows = {
        "schema_version": str(SCHEMA_VERSION),
        "dictionary_cjk_count": str(cjk_count),
        "encodable_character_count": str(len(all_entries)),
        "frequency_known_count": str(
            sum(1 for entry in all_entries if entry.character in frequency_by_character)
        ),
        "jieba_cjk_lexicon_count": str(len(lexicon_rows)),
        "jieba_cjk_phrase_count": str(
            sum(1 for entry in lexicon_rows if len(entry.word) > 1)
        ),
        "phrase_pinyin_source_row_count": str(len(phrase_pronunciation_rows)),
        "manual_phrase_pronunciation_row_count": str(
            len(manual_phrase_pronunciation_rows)
        ),
        "character_pronunciation_row_count": str(
            sum(len(rows) for rows in character_pronunciations.values())
        ),
        "default_character_alias_count": str(
            sum(
                not row.is_primary and row.is_default
                for rows in character_pronunciations.values()
                for row in rows
            )
        ),
        "script_mapping_row_count": str(len(script_mapping_rows)),
        "manual_character_code_variant_row_count": str(
            len(character_code_variant_rows)
        ),
        "generator_version": "wiretype-python-v4",
        "frequency_semantics": (
            "characters.frequency is the raw jieba frequency of the standalone "
            "single-character dictionary entry; phrase frequencies are not added"
        ),
        "scope_note": (
            "all-encodable uses uniform weights; other scopes use standalone "
            "jieba single-character frequencies"
        ),
    }
    for source in source_manifest():
        prefix = source.name.lower().replace(" ", "_").replace(".", "_")
        rows[f"source_{prefix}_commit"] = source.commit
        rows[f"source_{prefix}_sha256"] = source.sha256
        rows[f"source_{prefix}_license"] = source.license_name
        rows[f"source_{prefix}_distribution_class"] = source.distribution_class
        rows[f"source_{prefix}_distribution_note"] = source.distribution_note
    return sorted(rows.items())


def _insert_jieba_lexicon(
    connection: sqlite3.Connection,
    lexicon_rows: Sequence[JiebaLexiconEntry],
) -> None:
    connection.executemany(
        "INSERT INTO jieba_lexicon VALUES (?, ?, ?, ?, ?, ?)",
        [
            (
                entry.word,
                entry.frequency,
                rank,
                entry.part_of_speech,
                len(entry.word),
                int(len(entry.word) == 1),
            )
            for rank, entry in enumerate(
                sorted(lexicon_rows, key=lambda item: (-item.frequency, item.word)),
                start=1,
            )
        ],
    )


def _insert_lexicon_tiers(
    connection: sqlite3.Connection,
    lexicon_rows: Sequence[JiebaLexiconEntry],
) -> None:
    person_name_tags = {"nr", "nrt", "nrfg"}
    other_proper_name_tags = {"ns", "nt", "nz"}
    rows = []
    for entry in lexicon_rows:
        core_eligible = 2 <= len(entry.word) <= 4 and entry.frequency >= 5
        if len(entry.word) == 1:
            tier = "single"
            reason = "single-character entry"
        elif entry.part_of_speech in person_name_tags:
            tier = "proper-name"
            reason = f"jieba person-name part of speech {entry.part_of_speech}"
        elif core_eligible:
            tier = "core"
            reason = "2-4 characters and frequency >= 5"
        elif entry.part_of_speech in other_proper_name_tags:
            tier = "proper-name"
            reason = f"jieba proper-name part of speech {entry.part_of_speech}"
        else:
            tier = "extended"
            reason = "low frequency or longer than 4 characters"
        rows.append((entry.word, tier, reason))
    connection.executemany("INSERT INTO lexicon_tiers VALUES (?, ?, ?)", rows)


def _insert_script_variants(
    connection: sqlite3.Connection,
    script_mapping_rows: Sequence[ScriptMappingEntry],
) -> None:
    connection.executemany(
        "INSERT INTO script_variants VALUES (?, ?, ?, ?, ?)",
        [
            (
                row.source_character,
                row.target_character,
                row.relation,
                row.target_index,
                "OpenCC 1.4.1",
            )
            for row in script_mapping_rows
        ],
    )


def _word_script_class(
    word: str,
    character_script_classes: Mapping[str, str],
) -> tuple[str, str]:
    classes = {character_script_classes.get(character, "common") for character in word}
    if "ambiguous" in classes:
        return "ambiguous", "contains a character valid in multiple script roles"
    has_simplified = "simplified" in classes
    has_traditional = "traditional" in classes
    if has_simplified and has_traditional:
        return "mixed", "contains both simplified-only and traditional-only characters"
    if has_simplified:
        return "simplified", "contains at least one simplified-only character"
    if has_traditional:
        return "traditional", "contains at least one traditional-only character"
    return "common", "contains no script-exclusive character"


def _insert_lexicon_scripts(
    connection: sqlite3.Connection,
    lexicon_rows: Sequence[JiebaLexiconEntry],
    character_script_classes: Mapping[str, str],
) -> None:
    rows = []
    for entry in lexicon_rows:
        script_class, reason = _word_script_class(
            entry.word,
            character_script_classes,
        )
        rows.append((entry.word, script_class, reason))
    connection.executemany("INSERT INTO lexicon_scripts VALUES (?, ?, ?)", rows)


def _insert_character_pronunciations(
    connection: sqlite3.Connection,
    character_pronunciations: Mapping[
        str, Sequence[CharacterPronunciationRecord]
    ],
) -> None:
    connection.executemany(
        "INSERT INTO character_pronunciations VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [
            (
                character,
                index,
                row.pinyin,
                row.initial,
                row.source,
                row.evidence_frequency,
                row.evidence_share,
                int(row.is_primary),
                int(row.is_default),
                row.match_cost,
            )
            for character, rows in sorted(character_pronunciations.items())
            for index, row in enumerate(rows)
        ],
    )


def _insert_component_normalizations(
    connection: sqlite3.Connection,
    engine: EncodingEngine,
    records: Mapping[str, Mapping[str, Any]],
    frequency_rank: Mapping[str, int],
) -> None:
    rows = []
    for component, (normalized, name, notes) in sorted(
        COMPONENT_NORMALIZATIONS.items()
    ):
        code = engine.character_initial(normalized)
        if code is None:
            continue
        examples = sorted(
            (
                character
                for character, record in records.items()
                if component in str(record.get("decomposition") or "")
                and is_cjk_character(character)
            ),
            key=lambda character: (frequency_rank.get(character, 10**9), ord(character)),
        )[:5]
        rows.append(
            (
                component,
                normalized,
                name,
                code,
                notes,
                "wiretype-curated-components-v1",
                json.dumps(examples, ensure_ascii=False),
            )
        )
    connection.executemany(
        "INSERT INTO component_normalizations VALUES (?, ?, ?, ?, ?, ?, ?)",
        rows,
    )


def _shape_suffix_for_word(
    word: str,
    character_codes: Mapping[str, str],
) -> str:
    suffixes = [character_codes.get(character, "")[1:] for character in word]
    output: list[str] = []
    for suffix_index in range(max((len(value) for value in suffixes), default=0)):
        output.extend(
            value[suffix_index]
            for value in suffixes
            if suffix_index < len(value)
        )
    return "".join(output)


def _manual_segment_pronunciation(
    word: str,
    segments_by_initial: Mapping[str, Sequence[ManualPhrasePronunciationEntry]],
    records: Mapping[str, Mapping[str, Any]],
) -> _SegmentedPhrasePronunciation | None:
    @lru_cache(maxsize=None)
    def solve(index: int) -> _SegmentedPhrasePronunciation | None:
        if index == len(word):
            return _SegmentedPhrasePronunciation((), (), 0, 0)

        candidates: list[_SegmentedPhrasePronunciation] = []
        for segment in segments_by_initial.get(word[index], ()):  # longest first
            if not word.startswith(segment.word, index):
                continue
            rest = solve(index + len(segment.word))
            if rest is None:
                continue
            candidates.append(
                _SegmentedPhrasePronunciation(
                    syllables=segment.syllables + rest.syllables,
                    manual_segments=(segment.word,) + rest.manual_segments,
                    manual_character_count=len(segment.word)
                    + rest.manual_character_count,
                    segment_length_score=len(segment.word) ** 2
                    + rest.segment_length_score,
                )
            )

        fallback = primary_pinyin(records.get(word[index]))
        if fallback and pinyin_initial(fallback):
            rest = solve(index + 1)
            if rest is not None:
                candidates.append(
                    _SegmentedPhrasePronunciation(
                        syllables=(fallback,) + rest.syllables,
                        manual_segments=rest.manual_segments,
                        manual_character_count=rest.manual_character_count,
                        segment_length_score=rest.segment_length_score,
                    )
                )

        if not candidates:
            return None
        return max(
            candidates,
            key=lambda candidate: (
                candidate.manual_character_count,
                candidate.segment_length_score,
                -len(candidate.manual_segments),
            ),
        )

    result = solve(0)
    if result is None or result.manual_character_count == 0:
        return None
    return result


def _build_phrase_pronunciation_records(
    lexicon_rows: Sequence[JiebaLexiconEntry],
    phrase_pronunciation_rows: Sequence[PhrasePronunciationEntry],
    manual_phrase_pronunciation_rows: Sequence[ManualPhrasePronunciationEntry],
    records: Mapping[str, Mapping[str, Any]],
) -> dict[str, list[PhrasePronunciationRecord]]:
    lexicon_words = {entry.word for entry in lexicon_rows if len(entry.word) > 1}
    imported: dict[str, list[tuple[str, ...]]] = defaultdict(list)
    for entry in phrase_pronunciation_rows:
        if entry.word not in lexicon_words or entry.syllables in imported[entry.word]:
            continue
        if any(pinyin_initial(syllable) is None for syllable in entry.syllables):
            continue
        imported[entry.word].append(entry.syllables)

    all_manual: dict[str, list[ManualPhrasePronunciationEntry]] = defaultdict(list)
    for entry in manual_phrase_pronunciation_rows:
        all_manual[entry.word].append(entry)
    for word, rows in all_manual.items():
        primary_count = sum(row.is_primary for row in rows)
        if primary_count != 1:
            raise ValueError(
                f"Manual pronunciations for {word!r} require exactly one primary row"
            )
    manual = {
        word: rows for word, rows in all_manual.items() if word in lexicon_words
    }
    segments_by_initial: dict[str, list[ManualPhrasePronunciationEntry]] = defaultdict(list)
    for segment_word, rows in all_manual.items():
        if len(segment_word) <= 1 or len(rows) != 1:
            continue
        segment = rows[0]
        if not segment.is_primary:
            continue
        segment_initials = tuple(
            pinyin_initial(syllable) for syllable in segment.syllables
        )
        fallback_initials = tuple(
            pinyin_initial(primary_pinyin(records.get(character)))
            for character in segment_word
        )
        if segment_initials == fallback_initials:
            continue
        segments_by_initial[segment_word[0]].append(segment)
    for segments in segments_by_initial.values():
        segments.sort(key=lambda segment: (-len(segment.word), segment.word))

    result: dict[str, list[PhrasePronunciationRecord]] = {}
    for word in sorted(lexicon_words):
        if manual.get(word):
            ordered = sorted(manual[word], key=lambda row: not row.is_primary)
            result[word] = [
                PhrasePronunciationRecord(
                    syllables=row.syllables,
                    source="manual-override",
                    source_priority=0,
                    note=row.note,
                    is_primary=row.is_primary,
                )
                for row in ordered
            ]
            continue
        if imported.get(word):
            result[word] = [
                PhrasePronunciationRecord(
                    syllables=syllables,
                    source="phrase-pinyin-data",
                    source_priority=10,
                    note="pinned phrase pronunciation source",
                    is_primary=index == 0,
                )
                for index, syllables in enumerate(imported[word])
            ]
            continue
        segmented = _manual_segment_pronunciation(word, segments_by_initial, records)
        if segmented is not None:
            result[word] = [
                PhrasePronunciationRecord(
                    syllables=segmented.syllables,
                    source="manual-segment-fallback",
                    source_priority=15,
                    note=(
                        "composed from unambiguous manual segments: "
                        + ", ".join(segmented.manual_segments)
                    ),
                    is_primary=True,
                )
            ]
            continue
        fallback = tuple(primary_pinyin(records.get(character)) or "" for character in word)
        if all(fallback) and all(pinyin_initial(syllable) for syllable in fallback):
            result[word] = [
                PhrasePronunciationRecord(
                    syllables=fallback,
                    source="character-fallback",
                    source_priority=20,
                    note="composed from primary character pronunciations",
                    is_primary=True,
                )
            ]
    return result


def _insert_phrase_pronunciations_and_codes(
    connection: sqlite3.Connection,
    phrase_records: Mapping[str, Sequence[PhrasePronunciationRecord]],
    character_codes: Mapping[str, str],
) -> tuple[int, int, int, int, int]:
    pronunciation_rows = []
    code_rows = []
    source_word_count = 0
    manual_word_count = 0
    manual_segment_word_count = 0
    for word, pronunciations in phrase_records.items():
        if pronunciations and pronunciations[0].source == "phrase-pinyin-data":
            source_word_count += 1
        if pronunciations and pronunciations[0].source == "manual-override":
            manual_word_count += 1
        if pronunciations and pronunciations[0].source == "manual-segment-fallback":
            manual_segment_word_count += 1
        shape_suffix = _shape_suffix_for_word(word, character_codes)
        for index, pronunciation in enumerate(pronunciations):
            initials = "".join(
                pinyin_initial(syllable) or ""
                for syllable in pronunciation.syllables
            )
            is_primary = int(pronunciation.is_primary)
            match_cost = 0 if pronunciation.is_primary else 1
            pronunciation_rows.append(
                (
                    word,
                    index,
                    json.dumps(pronunciation.syllables, ensure_ascii=False),
                    initials,
                    pronunciation.source,
                    pronunciation.source_priority,
                    pronunciation.note,
                    is_primary,
                )
            )
            code = initials + shape_suffix
            code_rows.append(
                (
                    word,
                    index,
                    code,
                    len(code),
                    initials,
                    shape_suffix,
                    SCHEME_VERSION,
                    match_cost,
                    is_primary,
                )
            )
    connection.executemany(
        "INSERT INTO phrase_pronunciations VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        pronunciation_rows,
    )
    connection.executemany(
        "INSERT INTO phrase_codes VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        code_rows,
    )
    return (
        len(pronunciation_rows),
        len(code_rows),
        source_word_count,
        manual_word_count,
        manual_segment_word_count,
    )


def _insert_characters(
    connection: sqlite3.Connection,
    records: Mapping[str, Mapping[str, Any]],
    frequency_by_character: Mapping[str, int],
    frequency_rank: Mapping[str, int],
    engine: EncodingEngine,
    character_pronunciations: Mapping[
        str, Sequence[CharacterPronunciationRecord]
    ],
    character_script_classes: Mapping[str, str],
) -> None:
    rows = []
    for character in sorted(records, key=ord):
        if not is_cjk_character(character):
            continue
        record = records[character]
        pronunciations = tuple(
            row.pinyin
            for row in character_pronunciations.get(character, ())
            if row.is_default and not row.is_primary
        )
        initial = engine.character_initial(character)
        rows.append(
            (
                character,
                ord(character),
                character_script_classes[character],
                primary_pinyin(record),
                json.dumps(pronunciations, ensure_ascii=False),
                initial,
                str(record.get("radical") or ""),
                str(record.get("decomposition") or ""),
                str(record.get("definition") or ""),
                frequency_by_character.get(character),
                frequency_rank.get(character),
                int(initial is not None),
                json.dumps(engine.shallow_components(character), ensure_ascii=False),
                json.dumps(engine.terminal_components(character), ensure_ascii=False),
                json.dumps(engine.progressive_components(character), ensure_ascii=False),
            )
        )
    connection.executemany(
        """
        INSERT INTO characters VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        rows,
    )


def _insert_character_code_variants(
    connection: sqlite3.Connection,
    records: Mapping[str, Mapping[str, Any]],
    engine: EncodingEngine,
    character_codes: Mapping[str, str],
    character_pronunciations: Mapping[
        str, Sequence[CharacterPronunciationRecord]
    ],
    manual_variants: Sequence[CharacterCodeVariantEntry],
) -> tuple[int, int, int]:
    manual_by_character: dict[str, list[CharacterCodeVariantEntry]] = defaultdict(list)
    for row in manual_variants:
        manual_by_character[row.character].append(row)

    output = []
    primary_count = 0
    pronunciation_alias_count = 0
    decomposition_alias_count = 0
    for character in sorted(character_codes, key=ord):
        primary_code = character_codes[character]
        primary_pronunciation = pinyin_spelling(primary_pinyin(records.get(character)))
        readable_components = tuple(
            component
            for component in engine.progressive_components(character)
            if engine.readable_component_code(component) is not None
        )
        index = 0
        output.append(
            (
                character,
                index,
                primary_code,
                primary_code[0],
                primary_code[1:],
                "primary",
                primary_pronunciation,
                json.dumps(readable_components, ensure_ascii=False),
                "wiretype-v1-readable-fallback",
                1,
                1,
                0,
                "primary readable character code",
            )
        )
        primary_count += 1
        index += 1

        component_codes = tuple(
            engine.readable_component_code(component)
            for component in engine.progressive_components(character)
        )
        readable_shape = "".join(code for code in component_codes if code is not None)
        for pronunciation in character_pronunciations.get(character, ())[1:]:
            if pronunciation.initial == primary_code[0]:
                continue
            if readable_shape:
                alias_code = pronunciation.initial + readable_shape
            else:
                alias_code = pronunciation.pinyin
            output.append(
                (
                    character,
                    index,
                    alias_code,
                    pronunciation.initial,
                    alias_code[1:],
                    "pronunciation-alias",
                    pronunciation.pinyin,
                    json.dumps(readable_components, ensure_ascii=False),
                    pronunciation.source,
                    0,
                    int(pronunciation.is_default),
                    pronunciation.match_cost,
                    (
                        "common pronunciation alias"
                        if pronunciation.is_default
                        else "rare pronunciation alias; disabled by default"
                    ),
                )
            )
            pronunciation_alias_count += 1
            index += 1

        for variant in manual_by_character.get(character, ()):
            shape_codes = []
            for component in variant.components:
                code = engine.readable_component_code(component)
                if code is None:
                    raise ValueError(
                        f"Manual code variant for {character!r} has opaque "
                        f"component {component!r}"
                    )
                shape_codes.append(code)
            alias_code = primary_code[0] + "".join(shape_codes)
            if alias_code == primary_code:
                continue
            output.append(
                (
                    character,
                    index,
                    alias_code,
                    primary_code[0],
                    alias_code[1:],
                    "decomposition-alias",
                    primary_pronunciation,
                    json.dumps(variant.components, ensure_ascii=False),
                    "wiretype-manual-character-variants-v1",
                    0,
                    1,
                    1,
                    variant.note,
                )
            )
            decomposition_alias_count += 1
            index += 1

    connection.executemany(
        "INSERT INTO character_code_variants VALUES "
        "(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        output,
    )
    return primary_count, pronunciation_alias_count, decomposition_alias_count


def _insert_encoding_failures(
    connection: sqlite3.Connection,
    records: Mapping[str, Mapping[str, Any]],
    lexicon_rows: Sequence[JiebaLexiconEntry],
    phrase_records: Mapping[str, Sequence[PhrasePronunciationRecord]],
    engine: EncodingEngine,
) -> tuple[int, int]:
    rows = []
    character_failure_count = 0
    phrase_failure_count = 0
    for character, record in sorted(records.items(), key=lambda item: ord(item[0])):
        if not is_cjk_character(character) or engine.character_initial(character):
            continue
        rows.append(
            (
                "character",
                character,
                "missing-primary-pinyin",
                json.dumps(
                    {
                        "pinyin": record.get("pinyin", []),
                        "decomposition": record.get("decomposition", ""),
                    },
                    ensure_ascii=False,
                ),
            )
        )
        character_failure_count += 1
    for entry in lexicon_rows:
        if len(entry.word) == 1 or entry.word in phrase_records:
            continue
        missing_characters = [
            character
            for character in entry.word
            if not engine.character_initial(character)
        ]
        rows.append(
            (
                "phrase",
                entry.word,
                "missing-character-pronunciation",
                json.dumps(
                    {"characters": missing_characters},
                    ensure_ascii=False,
                ),
            )
        )
        phrase_failure_count += 1
    connection.executemany(
        "INSERT INTO encoding_failures VALUES (?, ?, ?, ?)",
        rows,
    )
    return character_failure_count, phrase_failure_count


def _insert_collision_groups(
    connection: sqlite3.Connection,
    scope: str,
    scheme: str,
    entries: Sequence[CharacterEntry],
    codes: Mapping[str, str],
) -> None:
    groups: dict[str, list[CharacterEntry]] = defaultdict(list)
    for entry in entries:
        groups[codes[entry.character]].append(entry)
    rows = []
    for code, group in groups.items():
        if len(group) <= 1:
            continue
        ordered = sorted(group, key=lambda entry: (-entry.frequency, entry.rank))
        rows.append(
            (
                scope,
                scheme,
                code,
                len(group),
                sum(entry.frequency for entry in group),
                json.dumps([entry.character for entry in ordered], ensure_ascii=False),
            )
        )
    connection.executemany(
        "INSERT INTO collision_groups VALUES (?, ?, ?, ?, ?, ?)",
        rows,
    )


def build_database(
    path: Path,
    records: Mapping[str, Mapping[str, Any]],
    frequency_rows: Sequence[tuple[str, int]],
    lexicon_rows: Sequence[JiebaLexiconEntry] = (),
    phrase_pronunciation_rows: Sequence[PhrasePronunciationEntry] = (),
    manual_phrase_pronunciation_rows: Sequence[
        ManualPhrasePronunciationEntry
    ] = (),
    script_mapping_rows: Sequence[ScriptMappingEntry] = (),
    character_code_variant_rows: Sequence[CharacterCodeVariantEntry] = (),
) -> dict[str, Any]:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    if temporary.exists():
        temporary.unlink()

    engine = EncodingEngine(records)
    character_pronunciations = _build_character_pronunciation_records(
        records,
        lexicon_rows,
        phrase_pronunciation_rows,
    )
    simplified_characters, traditional_characters = _script_sets(
        script_mapping_rows
    )
    character_script_classes = {
        character: _classify_character_script(
            character,
            encodable=engine.character_initial(character) is not None,
            simplified=simplified_characters,
            traditional=traditional_characters,
        )
        for character in records
        if is_cjk_character(character)
    }
    all_entries, frequency_by_character, frequency_rank = _build_dictionary_entries(
        records,
        frequency_rows,
        engine,
        character_pronunciations,
    )
    scopes = _scope_entries(
        all_entries,
        frequency_by_character,
        frequency_rank,
    )
    schemes = all_schemes()
    primary_names = {scheme.name for scheme in PRIMARY_SCHEMES}
    all_codes = {
        scheme.name: codes_for_scheme(all_entries, engine, scheme)
        for scheme in schemes
    }

    payload: dict[str, Any] = {
        "database": str(path),
        "dictionary_cjk_count": sum(
            1 for character in records if is_cjk_character(character)
        ),
        "encodable_character_count": len(all_entries),
        "frequency_known_count": sum(
            1 for entry in all_entries if entry.character in frequency_by_character
        ),
        "jieba_cjk_lexicon_count": len(lexicon_rows),
        "jieba_cjk_phrase_count": sum(
            1 for entry in lexicon_rows if len(entry.word) > 1
        ),
        "phrase_pronunciation_source_row_count": len(phrase_pronunciation_rows),
        "manual_phrase_pronunciation_source_row_count": len(
            manual_phrase_pronunciation_rows
        ),
        "script_mapping_source_row_count": len(script_mapping_rows),
        "character_pronunciation_count": sum(
            len(rows) for rows in character_pronunciations.values()
        ),
        "default_character_alias_count": sum(
            not row.is_primary and row.is_default
            for rows in character_pronunciations.values()
            for row in rows
        ),
        "scopes": {},
    }

    connection = sqlite3.connect(temporary)
    try:
        connection.executescript(SCHEMA_SQL)
        connection.executemany(
            "INSERT INTO metadata(key, value) VALUES (?, ?)",
            _metadata_rows(
                records,
                all_entries,
                frequency_by_character,
                lexicon_rows,
                phrase_pronunciation_rows,
                manual_phrase_pronunciation_rows,
                character_pronunciations,
                script_mapping_rows,
                character_code_variant_rows,
            ),
        )
        _insert_characters(
            connection,
            records,
            frequency_by_character,
            frequency_rank,
            engine,
            character_pronunciations,
            character_script_classes,
        )
        _insert_character_pronunciations(connection, character_pronunciations)
        _insert_jieba_lexicon(connection, lexicon_rows)
        _insert_lexicon_tiers(connection, lexicon_rows)
        _insert_script_variants(connection, script_mapping_rows)
        _insert_lexicon_scripts(
            connection,
            lexicon_rows,
            character_script_classes,
        )
        _insert_component_normalizations(
            connection,
            engine,
            records,
            frequency_rank,
        )
        connection.executemany(
            "INSERT INTO schemes VALUES (?, ?, ?, ?, ?)",
            [
                (
                    scheme.name,
                    scheme.label,
                    scheme.strategy,
                    scheme.max_shape,
                    int(scheme.name in primary_names),
                )
                for scheme in schemes
            ],
        )
        phrase_records = _build_phrase_pronunciation_records(
            lexicon_rows,
            phrase_pronunciation_rows,
            manual_phrase_pronunciation_rows,
            records,
        )
        (
            payload["phrase_pronunciation_count"],
            payload["phrase_code_count"],
            payload["phrase_pinyin_word_count"],
            payload["manual_phrase_word_count"],
            payload["manual_segment_phrase_word_count"],
        ) = _insert_phrase_pronunciations_and_codes(
            connection,
            phrase_records,
            all_codes["readable-fallback-full"],
        )
        connection.execute(
            "INSERT INTO metadata(key, value) VALUES (?, ?)",
            (
                "manual_segment_phrase_word_count",
                str(payload["manual_segment_phrase_word_count"]),
            ),
        )
        connection.executemany(
            "INSERT INTO scopes VALUES (?, ?, ?)",
            SCOPE_DEFINITIONS,
        )
        connection.executemany(
            "INSERT INTO codes VALUES (?, ?, ?, ?)",
            [
                (character, scheme.name, code, len(code))
                for scheme in schemes
                for character, code in all_codes[scheme.name].items()
            ],
        )
        (
            payload["primary_character_code_count"],
            payload["character_pronunciation_alias_code_count"],
            payload["character_decomposition_alias_code_count"],
        ) = _insert_character_code_variants(
            connection,
            records,
            engine,
            all_codes["readable-fallback-full"],
            character_pronunciations,
            character_code_variant_rows,
        )
        (
            payload["character_encoding_failure_count"],
            payload["phrase_encoding_failure_count"],
        ) = _insert_encoding_failures(
            connection,
            records,
            lexicon_rows,
            phrase_records,
            engine,
        )

        for scope_name, entries in scopes.items():
            connection.executemany(
                "INSERT INTO scope_members VALUES (?, ?, ?, ?)",
                [
                    (scope_name, entry.character, entry.rank, entry.frequency)
                    for entry in entries
                ],
            )
            scope_payload: dict[str, Any] = {
                "entry_count": len(entries),
                "schemes": {},
            }
            for scheme in schemes:
                subset_codes = {
                    entry.character: all_codes[scheme.name][entry.character]
                    for entry in entries
                }
                metrics = evaluate_scheme(entries, subset_codes)
                scope_payload["schemes"][scheme.name] = {
                    "label": scheme.label,
                    **metrics,
                }
                connection.execute(
                    """
                    INSERT INTO scheme_stats VALUES (
                        ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?
                    )
                    """,
                    (
                        scope_name,
                        scheme.name,
                        metrics["entry_count"],
                        metrics["distinct_code_count"],
                        metrics["mean_code_length"],
                        metrics["code_space_repeat_rate"],
                        metrics["unique_entry_rate"],
                        metrics["frequency_weighted_ambiguous_rate"],
                        metrics["exact_group_size_p90"],
                        metrics["max_exact_group_size"],
                        metrics["prefix"]["2"]["weighted_top1_rate"],
                        metrics["prefix"]["3"]["weighted_top1_rate"],
                        metrics["prefix"]["2"]["weighted_top5_rate"],
                        metrics["prefix"]["3"]["weighted_top5_rate"],
                        metrics["prefix"]["4"]["weighted_top5_rate"],
                        json.dumps(metrics, ensure_ascii=False),
                    ),
                )
                if scheme.name in primary_names:
                    _insert_collision_groups(
                        connection,
                        scope_name,
                        scheme.name,
                        entries,
                        subset_codes,
                    )
            payload["scopes"][scope_name] = scope_payload

        connection.commit()
        connection.execute("ANALYZE")
        connection.execute("VACUUM")
        connection.commit()
    except Exception:
        connection.close()
        if temporary.exists():
            temporary.unlink()
        raise
    else:
        connection.close()

    os.replace(temporary, path)
    return payload


def _percent(value: float) -> str:
    return f"{value * 100:.1f}%"


def render_database_report(payload: Mapping[str, Any]) -> str:
    lines = [
        "# 全量汉字 SQLite 编码比较",
        "",
        "> 数据源覆盖常用简体和繁体汉字，不代表 Unicode 中所有历史及扩展区表意文字。",
        "",
        "## 数据库内容",
        "",
        f"- 汉字记录：{payload['dictionary_cjk_count']:,}",
        f"- 可生成编码：{payload['encodable_character_count']:,}",
        f"- 同时有 jieba 单字独立词频：{payload['frequency_known_count']:,}",
        f"- jieba 中文词条：{payload['jieba_cjk_lexicon_count']:,}",
        f"- 其中多字词组：{payload['jieba_cjk_phrase_count']:,}",
        f"- 词级拼音覆盖词数：{payload.get('phrase_pinyin_word_count', 0):,}",
        f"- 人工词级读音覆盖词数：{payload.get('manual_phrase_word_count', 0):,}",
        "- 人工短语片段修复的复合词数："
        f"{payload.get('manual_segment_phrase_word_count', 0):,}",
        f"- 生成词组主码及别名码：{payload.get('phrase_code_count', 0):,}",
        f"- 单字读音记录：{payload.get('character_pronunciation_count', 0):,}",
        f"- 默认单字读音别名：{payload.get('default_character_alias_count', 0):,}",
        f"- 人工拆分别名码：{payload.get('character_decomposition_alias_code_count', 0):,}",
        f"- 简繁映射记录：{payload.get('script_mapping_source_row_count', 0):,}",
        f"- 无法编码汉字：{payload.get('character_encoding_failure_count', 0):,}",
        f"- 无法编码词组：{payload.get('phrase_encoding_failure_count', 0):,}",
        "- 编码方案、范围成员、汇总指标和主要重码组均已写入 SQLite。",
        "",
        "## 四个比较范围",
        "",
        "| 范围 | 字数 | 权重 |",
        "| --- | ---: | --- |",
        f"| 全部可编码汉字 | {payload['scopes']['all-encodable']['entry_count']:,} | 每字相同 |",
        f"| 有频率记录 | {payload['scopes']['frequency-known']['entry_count']:,} | jieba 单字独立词频 |",
        f"| 高频 3,500 | {payload['scopes']['top-3500']['entry_count']:,} | jieba 单字独立词频 |",
        f"| 高频 500 | {payload['scopes']['top-500']['entry_count']:,} | jieba 单字独立词频 |",
        "",
        "## 全码重码比较",
        "",
        "| 范围 | 方案 | 平均码长 | 不同编码 | 唯一码率 | 频率加权重码率 | P90 同码组 | 最大同码组 |",
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for scope_name, scope_label in (
        ("all-encodable", "全部"),
        ("frequency-known", "有频率"),
        ("top-3500", "前 3,500"),
        ("top-500", "前 500"),
    ):
        results = payload["scopes"][scope_name]["schemes"]
        for scheme in PRIMARY_SCHEMES:
            item = results[scheme.name]
            lines.append(
                "| {scope} | {label} | {length:.2f} | {distinct:,} | {unique} | {ambiguous} | {p90} | {maximum} |".format(
                    scope=scope_label,
                    label=scheme.label,
                    length=item["mean_code_length"],
                    distinct=item["distinct_code_count"],
                    unique=_percent(item["unique_entry_rate"]),
                    ambiguous=_percent(item["frequency_weighted_ambiguous_rate"]),
                    p90=item["exact_group_size_p90"],
                    maximum=item["max_exact_group_size"],
                )
            )

    lines.extend(
        [
            "",
            "## 前缀输入比较",
            "",
            "下面使用有实际频率的 7,000 多个字；比只看 500 字更接近完整字库带来的候选压力。",
            "",
            "| 方案 | Top 1 @2 | Top 1 @3 | Top 5 @2 | Top 5 @3 | Top 5 @4 |",
            "| --- | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    frequency_results = payload["scopes"]["frequency-known"]["schemes"]
    for scheme in PRIMARY_SCHEMES:
        item = frequency_results[scheme.name]
        lines.append(
            "| {label} | {top12} | {top13} | {top52} | {top53} | {top54} |".format(
                label=scheme.label,
                top12=_percent(item["prefix"]["2"]["weighted_top1_rate"]),
                top13=_percent(item["prefix"]["3"]["weighted_top1_rate"]),
                top52=_percent(item["prefix"]["2"]["weighted_top5_rate"]),
                top53=_percent(item["prefix"]["3"]["weighted_top5_rate"]),
                top54=_percent(item["prefix"]["4"]["weighted_top5_rate"]),
            )
        )

    preferred = frequency_results["pinyin-fallback-full"]
    lines.extend(
        [
            "",
            "## 当前观察",
            "",
            (
                f"- 在全部 {payload['encodable_character_count']:,} 个可编码字中，拼音后备方案的唯一全码率为 "
                f"{_percent(payload['scopes']['all-encodable']['schemes']['pinyin-fallback-full']['unique_entry_rate'])}。"
            ),
            (
                f"- 在有频率记录的完整集合中，拼音后备方案输入 3 个字母后的 Top 5 覆盖为 "
                f"{_percent(preferred['prefix']['3']['weighted_top5_rate'])}。"
            ),
            "- 高频 500 的漂亮数字会随着字库扩大而下降，因此后续决策应以 3,500 字和频率全集为主。",
            "- SQLite 中保留了每个具体重码组，可以继续人工检查是拆分问题、同音问题，还是只能交给上下文排序。",
            "",
            "## 常用查询",
            "",
            "```sql",
            "-- 查看一个字的全部主要编码",
            "SELECT * FROM character_codebook WHERE character = '明';",
            "",
            "-- 查看有频率全集中，拼音后备方案最大的重码组",
            "SELECT code, group_size, characters_json",
            "FROM collision_groups",
            "WHERE scope = 'frequency-known'",
            "  AND scheme = 'pinyin-fallback-full'",
            "ORDER BY group_size DESC, total_weight DESC",
            "LIMIT 20;",
            "",
            "-- 比较各方案",
            "SELECT scope, scheme, unique_entry_rate, weighted_top5_at_3",
            "FROM scheme_stats",
            "ORDER BY scope, scheme;",
            "```",
            "",
        ]
    )
    return "\n".join(lines)


def write_database_report(
    report_dir: Path,
    payload: Mapping[str, Any],
) -> None:
    report_dir.mkdir(parents=True, exist_ok=True)
    (report_dir / "summary.md").write_text(
        render_database_report(payload), encoding="utf-8"
    )
    (report_dir / "summary.json").write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
