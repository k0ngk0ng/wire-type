from __future__ import annotations

import json
import sqlite3
from pathlib import Path
from typing import Any, Mapping

from .encoding import SCHEME_VERSION
from .query import QueryIndex


CHARACTER_CASES = (
    "明",
    "好",
    "休",
    "上",
    "发",
    "北",
    "学",
    "有",
    "女",
    "想",
    "行",
    "长",
    "重",
    "乐",
    "调",
    "给",
    "街",
    "游",
    "赢",
    "部",
    "照",
)

PHRASE_CASES = (
    "银行",
    "重庆",
    "音乐",
    "长江",
    "长江大桥",
    "重复",
    "朝阳",
    "快乐",
    "行为",
)

LEXICON_CASES = (
    "了",
    "中国",
    "银行",
    "徐志摩",
    "中华人民共和国",
)

SCRIPT_CASES = ("发", "發", "后", "後", "国", "國", "么")

QUERY_CASES = (
    {"name": "single_prefix", "query": "mr"},
    {"name": "unknown_character_initial", "query": "ury"},
    {"name": "literal_u", "query": "yu"},
    {"name": "bank", "query": "yh"},
    {"name": "chongqing", "query": "cq"},
    {"name": "yangtze_bridge", "query": "cjdq"},
    {"name": "chaoyang_primary", "query": "zy"},
    {"name": "chaoyang_alias", "query": "cy"},
    {"name": "mixed_lengths", "query": "xx"},
    {"name": "decomposition_alias", "query": "xmm"},
    {"name": "two_wildcards", "query": "uu"},
    {
        "name": "traditional_mode",
        "query": "f",
        "script_mode": "traditional",
    },
    {"name": "all_scripts", "query": "f", "script_mode": "all"},
    {
        "name": "proper_name_enabled",
        "query": "xzm",
        "include_proper_names": True,
    },
    {
        "name": "extended_enabled",
        "query": "zhrmghg",
        "include_extended": True,
    },
)


def _rows(connection: sqlite3.Connection, query: str, parameters: tuple[Any, ...]) -> list[dict[str, Any]]:
    return [dict(row) for row in connection.execute(query, parameters)]


def build_golden(database_path: Path) -> dict[str, Any]:
    connection = sqlite3.connect(
        f"file:{database_path.resolve()}?mode=ro",
        uri=True,
    )
    connection.row_factory = sqlite3.Row
    try:
        schema_version = connection.execute("PRAGMA user_version").fetchone()[0]
        metadata = {
            row["key"]: row["value"]
            for row in connection.execute(
                "SELECT key, value FROM metadata ORDER BY key"
            )
            if row["key"].startswith("source_")
            or row["key"] in {
                "schema_version",
                "generator_version",
                "dictionary_cjk_count",
                "jieba_cjk_lexicon_count",
            }
        }
        placeholders = ",".join("?" for _ in CHARACTER_CASES)
        character_codes = _rows(
            connection,
            f"""
            SELECT character, variant_index, code, variant_kind,
                   pronunciation, is_primary, is_default, match_cost,
                   source, explanation
            FROM character_code_variants
            WHERE character IN ({placeholders})
            ORDER BY character, variant_index
            """,
            CHARACTER_CASES,
        )
        character_pronunciations = _rows(
            connection,
            f"""
            SELECT character, pronunciation_index, pinyin, initial,
                   source, evidence_frequency, is_primary,
                   is_default, match_cost
            FROM character_pronunciations
            WHERE character IN ({placeholders})
            ORDER BY character, pronunciation_index
            """,
            CHARACTER_CASES,
        )
        phrase_placeholders = ",".join("?" for _ in PHRASE_CASES)
        phrase_codes = _rows(
            connection,
            f"""
            SELECT x.word, x.pronunciation_index, p.syllables_json,
                   x.initials, x.code, x.shape_suffix,
                   p.source, p.source_priority, p.note,
                   x.is_primary, x.match_cost
            FROM phrase_codes AS x
            JOIN phrase_pronunciations AS p
              ON p.word = x.word
             AND p.pronunciation_index = x.pronunciation_index
            WHERE x.word IN ({phrase_placeholders})
            ORDER BY x.word, x.pronunciation_index
            """,
            PHRASE_CASES,
        )
        lexicon_placeholders = ",".join("?" for _ in LEXICON_CASES)
        lexicon = _rows(
            connection,
            f"""
            SELECT l.word, l.frequency, l.part_of_speech,
                   t.tier, s.script_class
            FROM jieba_lexicon AS l
            JOIN lexicon_tiers AS t ON t.word = l.word
            JOIN lexicon_scripts AS s ON s.word = l.word
            WHERE l.word IN ({lexicon_placeholders})
            ORDER BY l.word
            """,
            LEXICON_CASES,
        )
        script_placeholders = ",".join("?" for _ in SCRIPT_CASES)
        scripts = _rows(
            connection,
            f"""
            SELECT character, script_class
            FROM characters
            WHERE character IN ({script_placeholders})
            ORDER BY unicode_codepoint
            """,
            SCRIPT_CASES,
        )
        components = _rows(
            connection,
            """
            SELECT component, normalized_character, normalized_name,
                   code, source, examples_json
            FROM component_normalizations
            ORDER BY component
            """,
            (),
        )
        failures = _rows(
            connection,
            """
            SELECT entry_type, reason, COUNT(*) AS count
            FROM encoding_failures
            GROUP BY entry_type, reason
            ORDER BY entry_type, reason
            """,
            (),
        )
    finally:
        connection.close()

    index = QueryIndex.from_sqlite(database_path)
    query_results = []
    for case in QUERY_CASES:
        options = {
            "script_mode": case.get("script_mode", "simplified"),
            "include_extended": case.get("include_extended", False),
            "include_proper_names": case.get("include_proper_names", False),
        }
        results = index.query(case["query"], limit=10, **options)
        query_results.append(
            {
                **case,
                "results": [
                    {
                        "text": result.candidate.text,
                        "code": result.candidate.code,
                        "kind": result.candidate.kind,
                        "tier": result.candidate.tier,
                        "script_class": result.candidate.script_class,
                        "source": result.candidate.source,
                        "wildcard_cost": result.wildcard_cost,
                        "match_cost": result.candidate.match_cost,
                        "segment_rank": result.segment_rank,
                    }
                    for result in results
                ],
            }
        )

    return {
        "format_version": 1,
        "scheme_version": SCHEME_VERSION,
        "schema_version": schema_version,
        "metadata": metadata,
        "character_codes": character_codes,
        "character_pronunciations": character_pronunciations,
        "phrase_codes": phrase_codes,
        "lexicon": lexicon,
        "scripts": scripts,
        "component_normalizations": components,
        "encoding_failures": failures,
        "queries": query_results,
    }


def write_golden(path: Path, payload: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )


def validate_golden(database_path: Path, golden_path: Path) -> None:
    expected = json.loads(golden_path.read_text(encoding="utf-8"))
    actual = build_golden(database_path)
    if actual != expected:
        raise AssertionError(
            "Golden corpus differs from the current database/reference query. "
            "Review the change before regenerating it."
        )
