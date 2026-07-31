from __future__ import annotations

import json
import math
import sqlite3
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Mapping, Sequence


CORE_MIN_FREQUENCY = 5
CORE_MIN_LENGTH = 2
CORE_MAX_LENGTH = 4
PREFIX_WORD_LENGTHS = (2, 3, 4)
PREFIX_EXTRA_SHAPES = (0, 1, 2)


@dataclass(frozen=True)
class PhraseEntry:
    word: str
    frequency: int
    frequency_rank: int
    part_of_speech: str
    character_length: int
    code: str


@dataclass(frozen=True)
class CandidateEntry:
    text: str
    frequency: int
    character_length: int
    code: str
    kind: str


def round_robin_phrase_code(
    word: str,
    character_codes: Mapping[str, str],
    *,
    reverse_within_round: bool = False,
) -> str | None:
    codes = [character_codes.get(character) for character in word]
    if any(not code for code in codes):
        return None
    concrete_codes = [str(code) for code in codes]
    initials = "".join(code[0] for code in concrete_codes)
    suffixes = [code[1:] for code in concrete_codes]
    shape_stream: list[str] = []
    max_suffix_length = max((len(suffix) for suffix in suffixes), default=0)
    for suffix_index in range(max_suffix_length):
        indices: Iterable[int]
        if reverse_within_round:
            indices = range(len(suffixes) - 1, -1, -1)
        else:
            indices = range(len(suffixes))
        shape_stream.extend(
            suffixes[index][suffix_index]
            for index in indices
            if suffix_index < len(suffixes[index])
        )
    return initials + "".join(shape_stream)


def percentile(values: Sequence[int], probability: float) -> int:
    if not values:
        return 0
    ordered = sorted(values)
    index = max(0, math.ceil(probability * len(ordered)) - 1)
    return ordered[index]


def _percent(numerator: int | float, denominator: int | float) -> float:
    if not denominator:
        return 0.0
    return float(numerator) / float(denominator)


def _weighted_rate(
    rows: Sequence[tuple[PhraseEntry, int, int]],
    predicate: Any,
) -> float:
    total = sum(entry.frequency for entry, _, _ in rows)
    matched = sum(
        entry.frequency
        for entry, rank, group_size in rows
        if predicate(rank, group_size)
    )
    return _percent(matched, total)


def exact_collision_metrics(entries: Sequence[PhraseEntry]) -> dict[str, Any]:
    groups: dict[str, list[PhraseEntry]] = defaultdict(list)
    for entry in entries:
        groups[entry.code].append(entry)

    ambiguous = [
        entry
        for group in groups.values()
        if len(group) > 1
        for entry in group
    ]
    total_frequency = sum(entry.frequency for entry in entries)
    ambiguous_frequency = sum(entry.frequency for entry in ambiguous)
    largest = sorted(
        groups.items(),
        key=lambda item: (
            -len(item[1]),
            -sum(entry.frequency for entry in item[1]),
            item[0],
        ),
    )[:10]
    return {
        "entry_count": len(entries),
        "distinct_code_count": len(groups),
        "unique_entry_rate": _percent(
            sum(len(group) for group in groups.values() if len(group) == 1),
            len(entries),
        ),
        "ambiguous_entry_rate": _percent(len(ambiguous), len(entries)),
        "frequency_weighted_ambiguous_rate": _percent(
            ambiguous_frequency,
            total_frequency,
        ),
        "group_size_p90": percentile([len(group) for group in groups.values()], 0.9),
        "group_size_p99": percentile([len(group) for group in groups.values()], 0.99),
        "max_group_size": max((len(group) for group in groups.values()), default=0),
        "largest_groups": [
            {
                "code": code,
                "group_size": len(group),
                "entries": [
                    {"word": entry.word, "frequency": entry.frequency}
                    for entry in sorted(
                        group,
                        key=lambda entry: (-entry.frequency, entry.word),
                    )[:10]
                ],
            }
            for code, group in largest
        ],
    }


def build_prefix_groups(
    candidates: Sequence[CandidateEntry],
    lengths: Iterable[int],
) -> dict[int, dict[str, list[CandidateEntry]]]:
    wanted_lengths = tuple(sorted(set(lengths)))
    groups: dict[int, dict[str, list[CandidateEntry]]] = {
        length: defaultdict(list) for length in wanted_lengths
    }
    for candidate in candidates:
        for length in wanted_lengths:
            if len(candidate.code) >= length:
                groups[length][candidate.code[:length]].append(candidate)
    for by_prefix in groups.values():
        for group in by_prefix.values():
            group.sort(
                key=lambda candidate: (
                    -candidate.frequency,
                    candidate.text,
                    candidate.kind,
                )
            )
    return groups


def prefix_candidate_metrics(
    targets: Sequence[PhraseEntry],
    prefix_groups: Mapping[int, Mapping[str, Sequence[CandidateEntry]]],
    *,
    word_length: int,
    extra_shapes: int,
) -> dict[str, Any]:
    query_length = word_length + extra_shapes
    by_prefix = prefix_groups[query_length]
    eligible = [
        entry
        for entry in targets
        if entry.character_length == word_length and len(entry.code) >= query_length
    ]
    unavailable = sum(
        entry.character_length == word_length and len(entry.code) < query_length
        for entry in targets
    )
    rows: list[tuple[PhraseEntry, int, int]] = []
    mixed_length_count = 0
    mixed_length_frequency = 0
    for entry in eligible:
        group = by_prefix[entry.code[:query_length]]
        rank = next(
            index
            for index, candidate in enumerate(group, start=1)
            if candidate.kind == "phrase" and candidate.text == entry.word
        )
        lengths = {candidate.character_length for candidate in group}
        if len(lengths) > 1:
            mixed_length_count += 1
            mixed_length_frequency += entry.frequency
        rows.append((entry, rank, len(group)))

    group_sizes = [group_size for _, _, group_size in rows]
    total_frequency = sum(entry.frequency for entry, _, _ in rows)
    return {
        "word_length": word_length,
        "extra_shapes": extra_shapes,
        "query_length": query_length,
        "eligible_entries": len(eligible),
        "unavailable_entries": unavailable,
        "candidate_p50": percentile(group_sizes, 0.5),
        "candidate_p90": percentile(group_sizes, 0.9),
        "candidate_p99": percentile(group_sizes, 0.99),
        "max_candidates": max(group_sizes, default=0),
        "top1_rate": _percent(sum(rank <= 1 for _, rank, _ in rows), len(rows)),
        "top5_rate": _percent(sum(rank <= 5 for _, rank, _ in rows), len(rows)),
        "weighted_top1_rate": _weighted_rate(rows, lambda rank, _: rank <= 1),
        "weighted_top5_rate": _weighted_rate(rows, lambda rank, _: rank <= 5),
        "weighted_top10_rate": _weighted_rate(rows, lambda rank, _: rank <= 10),
        "mixed_length_rate": _percent(mixed_length_count, len(rows)),
        "weighted_mixed_length_rate": _percent(
            mixed_length_frequency,
            total_frequency,
        ),
    }


def _load_character_codes(
    connection: sqlite3.Connection,
) -> tuple[dict[str, str], dict[str, int]]:
    view_columns = {
        row[1] for row in connection.execute("PRAGMA table_info(character_codebook)")
    }
    code_column = (
        "readable_fallback_code"
        if "readable_fallback_code" in view_columns
        else "pinyin_fallback_code"
    )
    character_codes = {
        row["character"]: row["selected_code"]
        for row in connection.execute(
            f"SELECT character, {code_column} AS selected_code "
            "FROM character_codebook"
        )
        if row["selected_code"]
    }
    character_frequencies = {
        row["character"]: (row["frequency"] or 1)
        for row in connection.execute(
            "SELECT character, frequency FROM characters WHERE encodable = 1"
        )
    }
    return character_codes, character_frequencies


def _load_phrases(
    connection: sqlite3.Connection,
    character_codes: Mapping[str, str],
    *,
    reverse_within_round: bool = False,
) -> tuple[list[dict[str, Any]], list[PhraseEntry]]:
    has_phrase_codebook = connection.execute(
        "SELECT 1 FROM sqlite_master "
        "WHERE type IN ('table', 'view') AND name = 'phrase_codebook'"
    ).fetchone() is not None
    stored_codes: dict[str, tuple[str, str]] = {}
    if has_phrase_codebook:
        stored_codes = {
            row["word"]: (row["initials"], row["code"])
            for row in connection.execute(
                "SELECT word, initials, code FROM phrase_codebook"
            )
        }

    raw_rows: list[dict[str, Any]] = []
    encodable: list[PhraseEntry] = []
    for row in connection.execute(
        "SELECT word, frequency, frequency_rank, part_of_speech, "
        "character_length FROM jieba_phrases"
    ):
        raw = dict(row)
        stored = stored_codes.get(raw["word"])
        if stored is not None:
            initials, stored_code = stored
            if reverse_within_round:
                temporary_code = round_robin_phrase_code(
                    raw["word"],
                    character_codes,
                    reverse_within_round=True,
                )
                shape_suffix = (
                    temporary_code[len(raw["word"]) :]
                    if temporary_code is not None
                    else ""
                )
                code = initials + shape_suffix
            else:
                code = stored_code
        else:
            code = round_robin_phrase_code(
                raw["word"],
                character_codes,
                reverse_within_round=reverse_within_round,
            )
        raw["encodable"] = code is not None
        raw_rows.append(raw)
        if code is not None:
            encodable.append(
                PhraseEntry(
                    word=raw["word"],
                    frequency=raw["frequency"],
                    frequency_rank=raw["frequency_rank"],
                    part_of_speech=raw["part_of_speech"],
                    character_length=raw["character_length"],
                    code=code,
                )
            )
    return raw_rows, encodable


def _distribution_rows(raw_rows: Sequence[Mapping[str, Any]]) -> list[dict[str, Any]]:
    total_entries = len(raw_rows)
    total_frequency = sum(int(row["frequency"]) for row in raw_rows)
    by_length: dict[int, list[Mapping[str, Any]]] = defaultdict(list)
    for row in raw_rows:
        by_length[int(row["character_length"])].append(row)
    return [
        {
            "character_length": length,
            "entry_count": len(rows),
            "entry_rate": _percent(len(rows), total_entries),
            "total_frequency": sum(int(row["frequency"]) for row in rows),
            "frequency_rate": _percent(
                sum(int(row["frequency"]) for row in rows),
                total_frequency,
            ),
        }
        for length, rows in sorted(by_length.items())
    ]


def _frequency_threshold_rows(
    raw_rows: Sequence[Mapping[str, Any]],
) -> list[dict[str, Any]]:
    total_entries = len(raw_rows)
    total_frequency = sum(int(row["frequency"]) for row in raw_rows)
    result = []
    for threshold in (1, 2, 5, 10, 20, 50, 100):
        selected = [row for row in raw_rows if int(row["frequency"]) >= threshold]
        selected_frequency = sum(int(row["frequency"]) for row in selected)
        result.append(
            {
                "minimum_frequency": threshold,
                "entry_count": len(selected),
                "entry_rate": _percent(len(selected), total_entries),
                "total_frequency": selected_frequency,
                "frequency_rate": _percent(selected_frequency, total_frequency),
            }
        )
    return result


def _opaque_first_shape_rows(
    entries: Sequence[PhraseEntry],
    character_codes: Mapping[str, str],
) -> list[dict[str, Any]]:
    rows = []
    for word_length in PREFIX_WORD_LENGTHS:
        selected = [entry for entry in entries if entry.character_length == word_length]
        total_frequency = sum(entry.frequency for entry in selected)
        for character_position in range(word_length):
            affected = [
                entry
                for entry in selected
                if character_codes[entry.word[character_position]][1:2] == "v"
            ]
            rows.append(
                {
                    "word_length": word_length,
                    "character_position": character_position + 1,
                    "entry_count": len(affected),
                    "weighted_rate": _percent(
                        sum(entry.frequency for entry in affected),
                        total_frequency,
                    ),
                    "examples": [
                        {
                            "word": entry.word,
                            "frequency": entry.frequency,
                            "character": entry.word[character_position],
                            "character_code": character_codes[
                                entry.word[character_position]
                            ],
                        }
                        for entry in sorted(
                            affected,
                            key=lambda entry: (-entry.frequency, entry.word),
                        )[:10]
                    ],
                }
            )
    return rows


def _candidate_entries(
    phrases: Sequence[PhraseEntry],
    character_codes: Mapping[str, str],
    character_frequencies: Mapping[str, int],
) -> list[CandidateEntry]:
    result = [
        CandidateEntry(
            text=entry.word,
            frequency=entry.frequency,
            character_length=entry.character_length,
            code=entry.code,
            kind="phrase",
        )
        for entry in phrases
    ]
    result.extend(
        CandidateEntry(
            text=character,
            frequency=character_frequencies.get(character, 1),
            character_length=1,
            code=code,
            kind="character",
        )
        for character, code in character_codes.items()
    )
    return result


def _prefix_metrics_for_entries(
    entries: Sequence[PhraseEntry],
    character_codes: Mapping[str, str],
    character_frequencies: Mapping[str, int],
) -> list[dict[str, Any]]:
    lengths = {
        word_length + extra_shapes
        for word_length in PREFIX_WORD_LENGTHS
        for extra_shapes in PREFIX_EXTRA_SHAPES
    }
    groups = build_prefix_groups(
        _candidate_entries(entries, character_codes, character_frequencies),
        lengths,
    )
    return [
        prefix_candidate_metrics(
            entries,
            groups,
            word_length=word_length,
            extra_shapes=extra_shapes,
        )
        for word_length in PREFIX_WORD_LENGTHS
        for extra_shapes in PREFIX_EXTRA_SHAPES
    ]


def analyze_database(database_path: Path) -> dict[str, Any]:
    connection = sqlite3.connect(
        f"file:{database_path.resolve()}?mode=ro",
        uri=True,
    )
    connection.row_factory = sqlite3.Row
    try:
        schema_version = connection.execute("PRAGMA user_version").fetchone()[0]
        character_codes, character_frequencies = _load_character_codes(connection)
        raw_rows, encodable = _load_phrases(connection, character_codes)
        _, reverse_entries = _load_phrases(
            connection,
            character_codes,
            reverse_within_round=True,
        )
        available_initials: dict[str, set[str]] = defaultdict(set)
        if schema_version >= 3:
            for row in connection.execute(
                "SELECT word, initials FROM phrase_pronunciations"
            ):
                available_initials[row["word"]].add(row["initials"])
    finally:
        connection.close()

    core = [
        entry
        for entry in encodable
        if CORE_MIN_LENGTH <= entry.character_length <= CORE_MAX_LENGTH
        and entry.frequency >= CORE_MIN_FREQUENCY
    ]
    reverse_by_word = {entry.word: entry for entry in reverse_entries}
    reverse_core = [reverse_by_word[entry.word] for entry in core]
    prefix_metrics = _prefix_metrics_for_entries(
        core,
        character_codes,
        character_frequencies,
    )
    reverse_prefix_metrics = _prefix_metrics_for_entries(
        reverse_core,
        character_codes,
        character_frequencies,
    )
    max_reverse_top5_gain = max(
        (
            reverse["weighted_top5_rate"] - forward["weighted_top5_rate"]
            for forward, reverse in zip(prefix_metrics, reverse_prefix_metrics)
        ),
        default=0.0,
    )

    total_frequency = sum(entry.frequency for entry in encodable)
    core_frequency = sum(entry.frequency for entry in core)
    core_names = [entry for entry in core if entry.part_of_speech == "nr"]
    all_names = [entry for entry in encodable if entry.part_of_speech == "nr"]

    expected_initials = {
        "银行": "yh",
        "重庆": "cq",
        "音乐": "yy",
        "长江": "cj",
        "行为": "xw",
        "重复": "cf",
        "快乐": "kl",
        "朝阳": "zy/cy",
    }
    by_word = {entry.word: entry for entry in encodable}
    polyphone_examples = []
    for word, expected in expected_initials.items():
        entry = by_word.get(word)
        if entry is None:
            continue
        expected_set = set(expected.split("/"))
        stored_initials = available_initials.get(
            word,
            {entry.code[: entry.character_length]},
        )
        polyphone_examples.append(
            {
                "word": word,
                "current_initials": entry.code[: entry.character_length],
                "expected_initials": expected,
                "available_initials": sorted(stored_initials),
                "status": (
                    "correct"
                    if expected_set.issubset(stored_initials)
                    else "alias-required"
                    if entry.code[: entry.character_length] in expected_set
                    else "incorrect"
                ),
                "frequency": entry.frequency,
            }
        )

    return {
        "experiment": "jieba-phrase-baseline",
        "database": database_path.as_posix(),
        "schema_version": schema_version,
        "scheme": (
            "word-level initials when available; readable character suffixes "
            "in left-to-right round-robin order"
        ),
        "warning": (
            f"SQLite v{schema_version} 会按人工修订、词级拼音、逐字后备的"
            "优先级生成编码；未被词级来源覆盖的词仍需持续抽查。"
            if schema_version >= 4
            else "SQLite v3 会优先使用词级拼音，并明确标记逐字后备；"
            "尚未被词级词典覆盖的词仍需持续抽查。"
            if schema_version == 3
            else "当前词组音首仍由每个汉字的单一主读音生成；"
            "多音词结果只可作为结构基线。"
        ),
        "counts": {
            "phrase_count": len(raw_rows),
            "encodable_phrase_count": len(encodable),
            "encodable_phrase_rate": _percent(len(encodable), len(raw_rows)),
            "core_entry_count": len(core),
            "core_entry_rate_of_encodable": _percent(len(core), len(encodable)),
            "core_total_frequency": core_frequency,
            "core_frequency_rate_of_encodable": _percent(
                core_frequency,
                total_frequency,
            ),
            "all_person_name_count": len(all_names),
            "core_person_name_count": len(core_names),
        },
        "length_distribution": _distribution_rows(raw_rows),
        "frequency_thresholds": _frequency_threshold_rows(raw_rows),
        "core_exact_collisions": exact_collision_metrics(core),
        "prefix_metrics_with_characters": prefix_metrics,
        "ordering_comparison": {
            "reverse_weighted_top5_max_gain": max_reverse_top5_gain,
            "forward": prefix_metrics,
            "reverse": reverse_prefix_metrics,
        },
        "opaque_first_shapes": _opaque_first_shape_rows(core, character_codes),
        "opaque_components_are_skipped": schema_version >= 3,
        "polyphone_examples": polyphone_examples,
    }


def _format_percent(value: float, digits: int = 1) -> str:
    return f"{value * 100:.{digits}f}%"


def render_markdown(payload: Mapping[str, Any]) -> str:
    counts = payload["counts"]
    exact = payload["core_exact_collisions"]
    prefix_by_key = {
        (row["word_length"], row["extra_shapes"]): row
        for row in payload["prefix_metrics_with_characters"]
    }
    length_rows = payload["length_distribution"]
    threshold_rows = payload["frequency_thresholds"]
    length_2_4_entries = sum(
        row["entry_count"] for row in length_rows if 2 <= row["character_length"] <= 4
    )
    length_2_4_frequency = sum(
        row["total_frequency"]
        for row in length_rows
        if 2 <= row["character_length"] <= 4
    )
    total_entries = sum(row["entry_count"] for row in length_rows)
    total_frequency = sum(row["total_frequency"] for row in length_rows)

    lines = [
        f"# jieba 词组编码基线 v{payload['schema_version']}",
        "",
        f"> {payload['warning']}",
        "",
        "## 数据范围",
        "",
        f"- jieba 多字词：{counts['phrase_count']:,}",
        f"- 可生成当前实验码：{counts['encodable_phrase_count']:,}（{_format_percent(counts['encodable_phrase_rate'], 2)}）",
        f"- 核心词库：{counts['core_entry_count']:,}（2～4 字且频率 ≥ {CORE_MIN_FREQUENCY}）",
        f"- 核心词覆盖当前可编码词频：{_format_percent(counts['core_frequency_rate_of_encodable'], 2)}",
        f"- `nr` 人名：全量 {counts['all_person_name_count']:,}，核心层 {counts['core_person_name_count']:,}",
        "",
        "## 词长分布",
        "",
        "| 字数 | 词条数 | 总频率 |",
        "| ---: | ---: | ---: |",
    ]
    for row in length_rows:
        label = str(row["character_length"])
        lines.append(
            f"| {label} | {row['entry_count']:,} | {row['total_frequency']:,} |"
        )
    lines.extend(
        [
            "",
            f"2～4 字占词条 {_format_percent(_percent(length_2_4_entries, total_entries), 2)}，占总频率 {_format_percent(_percent(length_2_4_frequency, total_frequency), 2)}。",
            "",
            "## 低频词分布",
            "",
            "| 最低词频 | 词条数 | 词条占比 | 频率覆盖 |",
            "| ---: | ---: | ---: | ---: |",
        ]
    )
    for row in threshold_rows:
        if row["minimum_frequency"] not in {5, 10, 20, 50, 100}:
            continue
        lines.append(
            f"| ≥ {row['minimum_frequency']} | {row['entry_count']:,} | "
            f"{_format_percent(row['entry_rate'], 2)} | "
            f"{_format_percent(row['frequency_rate'], 2)} |"
        )
    lines.extend(
        [
            "",
            "大量低频词占据码空间，却几乎不增加频率覆盖，因此需要核心层和扩展层。",
            "",
            "## 真实混合候选下的 Top 5",
            "",
            "候选池包含核心词组和全部可编码单字，不预先告诉查询器目标词长。",
            "",
            "| 词长 | 只输音首 | 再补 1 个形码 | 再补 2 个形码 |",
            "| ---: | ---: | ---: | ---: |",
        ]
    )
    for word_length in PREFIX_WORD_LENGTHS:
        values = [
            _format_percent(
                prefix_by_key[(word_length, extra)]["weighted_top5_rate"],
                1,
            )
            for extra in PREFIX_EXTRA_SHAPES
        ]
        lines.append(
            f"| {word_length} 字 | {values[0]} | {values[1]} | {values[2]} |"
        )
    lines.extend(
        [
            "",
            "## 完整码重码",
            "",
            f"- 核心词唯一全码率：{_format_percent(exact['unique_entry_rate'], 3)}",
            f"- 核心词重码条目率：{_format_percent(exact['ambiguous_entry_rate'], 3)}",
            f"- 频率加权重码率：{_format_percent(exact['frequency_weighted_ambiguous_rate'], 3)}",
            f"- 最大完整同码组：{exact['max_group_size']}",
            "",
            "## 关键回归检查",
            "",
            "### 1. 词级多音字",
            "",
            "| 词 | 主音首 | 已保存音首 | 预期音首 | 状态 |",
            "| --- | --- | --- | --- | --- |",
        ]
    )
    for row in payload["polyphone_examples"]:
        status = {
            "correct": "当前正确",
            "alias-required": "需保存别名",
            "incorrect": "当前错误",
        }[row["status"]]
        lines.append(
            f"| {row['word']} | `{row['current_initials']}` | "
            f"`{'/'.join(row['available_initials'])}` | "
            f"`{row['expected_initials']}` | {status} |"
        )
    lines.extend(
        [
            "",
            "### 2. 不可解释部件",
            "",
        ]
    )
    if payload["opaque_components_are_skipped"]:
        lines.extend(
            [
                f"v{payload['schema_version']} 的 `readable-fallback` 会跳过不可命名部件，不再把占位 `v` 写入正式形码。码中的 `v` 只可能来自拼音 `ü`，例如“女”=`nv`。",
                "",
            ]
        )
    else:
        lines.extend(
            [
                "在二字核心词中，第一个字的首形码为 `v` 的频率加权比例为 "
                f"{_format_percent(next(row['weighted_rate'] for row in payload['opaque_first_shapes'] if row['word_length'] == 2 and row['character_position'] == 1), 2)}；"
                "第二个字为 "
                f"{_format_percent(next(row['weighted_rate'] for row in payload['opaque_first_shapes'] if row['word_length'] == 2 and row['character_position'] == 2), 2)}。",
                "",
            ]
        )
    lines.extend(
        [
            "### 3. 低频词与专名分层",
            "",
            "核心层只占全部可编码词条的 "
            f"{_format_percent(counts['core_entry_rate_of_encodable'], 2)}，却覆盖 "
            f"{_format_percent(counts['core_frequency_rate_of_encodable'], 2)} 的原始词频。低频词和人名应保留，但不应无差别进入默认候选。",
            "",
            "## 排列方向",
            "",
            "把每轮形码改成从右到左，所有测试点中最大的频率加权 Top 5 提升只有 "
            f"{payload['ordering_comparison']['reverse_weighted_top5_max_gain'] * 100:.3f} 个百分点。因此保留更直观的左到右顺序。",
            "",
            "## 结论",
            "",
            "1. 保留“所有音首在前，形码轮流追加”的主体规则；",
            "2. 正式码表必须改用词级拼音；",
            "3. 默认核心层采用 2～4 字且频率 ≥ 5；",
            "4. 人名、低频词和长词进入扩展层；",
            "5. 常规体验重点优化到 `n+2`，不为零重码增加无逻辑补码；",
            "6. 不可解释部件优先跳过；没有可用形码时回退完整拼音。",
            "",
        ]
    )
    return "\n".join(lines)


def write_report(output_dir: Path, payload: Mapping[str, Any]) -> None:
    output_dir.mkdir(parents=True, exist_ok=True)
    (output_dir / "summary.json").write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    (output_dir / "summary.md").write_text(
        render_markdown(payload),
        encoding="utf-8",
    )
