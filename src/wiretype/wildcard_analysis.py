from __future__ import annotations

import json
import math
import sqlite3
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path
from statistics import fmean, median
from typing import Any, Iterable, Mapping, Sequence

from .query import QueryIndex


@dataclass(frozen=True)
class Target:
    text: str
    code: str
    frequency: int
    initials_length: int
    kind: str


def _percentile(values: Sequence[float], probability: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    index = max(0, math.ceil(probability * len(ordered)) - 1)
    return ordered[index]


def _weighted_rate(rows: Sequence[Mapping[str, Any]], key: str) -> float:
    total = sum(int(row["frequency"]) for row in rows)
    if not total:
        return 0.0
    return sum(
        int(row["frequency"])
        for row in rows
        if bool(row[key])
    ) / total


def _weighted_mean(rows: Sequence[Mapping[str, Any]], key: str) -> float:
    total = sum(int(row["frequency"]) for row in rows)
    if not total:
        return 0.0
    return sum(float(row[key]) * int(row["frequency"]) for row in rows) / total


def _replace_positions(prefix: str, positions: set[int]) -> str:
    return "".join("u" if index in positions else char for index, char in enumerate(prefix))


def _load_targets(database_path: Path, sample_size: int) -> dict[str, list[Target]]:
    connection = sqlite3.connect(
        f"file:{database_path.resolve()}?mode=ro",
        uri=True,
    )
    connection.row_factory = sqlite3.Row
    try:
        characters = [
            Target(
                text=row["character"],
                code=row["code"],
                frequency=row["frequency"] or 1,
                initials_length=1,
                kind="character",
            )
            for row in connection.execute(
                """
                SELECT v.character, v.code, c.frequency
                FROM character_code_variants AS v
                JOIN characters AS c ON c.character = v.character
                WHERE v.is_primary = 1
                  AND c.script_class IN ('common', 'simplified', 'ambiguous')
                  AND c.frequency IS NOT NULL
                ORDER BY c.frequency DESC, c.unicode_codepoint
                LIMIT ?
                """,
                (sample_size,),
            )
        ]
        shaped_characters = [
            Target(
                text=row["character"],
                code=row["code"],
                frequency=row["frequency"],
                initials_length=1,
                kind="character",
            )
            for row in connection.execute(
                """
                SELECT v.character, v.code, c.frequency
                FROM character_code_variants AS v
                JOIN characters AS c ON c.character = v.character
                WHERE v.is_primary = 1
                  AND LENGTH(v.code) >= 2
                  AND c.script_class IN ('common', 'simplified', 'ambiguous')
                  AND c.frequency IS NOT NULL
                ORDER BY c.frequency DESC, c.unicode_codepoint
                LIMIT ?
                """,
                (sample_size,),
            )
        ]
        phrases = [
            Target(
                text=row["word"],
                code=row["code"],
                frequency=row["frequency"],
                initials_length=len(row["initials"]),
                kind="phrase",
            )
            for row in connection.execute(
                """
                SELECT x.word, x.code, x.initials, l.frequency
                FROM phrase_codes AS x
                JOIN jieba_lexicon AS l ON l.word = x.word
                JOIN lexicon_tiers AS t ON t.word = x.word
                JOIN lexicon_scripts AS s ON s.word = x.word
                WHERE x.is_primary = 1
                  AND t.tier = 'core'
                  AND s.script_class IN ('common', 'simplified', 'ambiguous')
                ORDER BY l.frequency DESC, l.frequency_rank
                LIMIT ?
                """,
                (sample_size,),
            )
        ]
        literal_u = [
            Target(
                text=row["text"],
                code=row["code"],
                frequency=row["frequency"],
                initials_length=row["initials_length"],
                kind=row["kind"],
            )
            for row in connection.execute(
                """
                SELECT text, code, frequency, initials_length, kind
                FROM (
                    SELECT v.character AS text, v.code,
                           COALESCE(c.frequency, 1) AS frequency,
                           1 AS initials_length, 'character' AS kind
                    FROM character_code_variants AS v
                    JOIN characters AS c ON c.character = v.character
                    WHERE v.is_primary = 1
                      AND INSTR(SUBSTR(v.code, 1, 5), 'u') > 0
                      AND c.script_class IN ('common', 'simplified', 'ambiguous')
                    UNION ALL
                    SELECT x.word AS text, x.code, l.frequency,
                           LENGTH(x.initials) AS initials_length, 'phrase' AS kind
                    FROM phrase_codes AS x
                    JOIN jieba_lexicon AS l ON l.word = x.word
                    JOIN lexicon_tiers AS t ON t.word = x.word
                    JOIN lexicon_scripts AS s ON s.word = x.word
                    WHERE x.is_primary = 1
                      AND t.tier = 'core'
                      AND INSTR(SUBSTR(x.code, 1, 5), 'u') > 0
                      AND s.script_class IN ('common', 'simplified', 'ambiguous')
                )
                ORDER BY frequency DESC, text
                LIMIT ?
                """,
                (sample_size,),
            )
        ]
    finally:
        connection.close()
    return {
        "characters": characters,
        "shaped_characters": shaped_characters,
        "phrases": phrases,
        "literal_u": literal_u,
    }


def _evaluate_unknown_positions(
    targets: Sequence[Target],
    positions_for_target: Any,
    start_length_for_target: Any,
    budget_for_target: Any,
    result_texts: Any,
) -> list[dict[str, Any]]:
    rows = []
    for target in targets:
        positions = set(positions_for_target(target))
        budget = min(len(target.code), int(budget_for_target(target)))
        exact_query = target.code[:budget]
        wildcard_query = _replace_positions(exact_query, positions)
        exact_results = result_texts(exact_query)
        wildcard_results = result_texts(wildcard_query)
        try:
            rank = wildcard_results.index(target.text) + 1
        except ValueError:
            rank = len(wildcard_results) + 1

        first_length = max(
            max(positions) + 1,
            int(start_length_for_target(target)),
        )
        top5_length = len(target.code) + 1
        for query_length in range(
            first_length,
            min(len(target.code), first_length + 4) + 1,
        ):
            query = _replace_positions(target.code[:query_length], positions)
            current = result_texts(query)
            if target.text in current[:5]:
                top5_length = query_length
                break

        rows.append(
            {
                "text": target.text,
                "code": target.code,
                "frequency": target.frequency,
                "exact_query": exact_query,
                "wildcard_query": wildcard_query,
                "exact_candidates": len(exact_results),
                "wildcard_candidates": len(wildcard_results),
                "candidate_expansion": (
                    len(wildcard_results) / max(1, len(exact_results))
                ),
                "rank": rank,
                "top5": rank <= 5,
                "letters_to_top5": top5_length,
                "extra_letters_to_top5": max(0, top5_length - first_length),
            }
        )
    return rows


def _summarize(rows: Sequence[Mapping[str, Any]]) -> dict[str, Any]:
    expansions = [float(row["candidate_expansion"]) for row in rows]
    candidates = [int(row["wildcard_candidates"]) for row in rows]
    return {
        "sample_count": len(rows),
        "weighted_top5_rate_at_budget": _weighted_rate(rows, "top5"),
        "weighted_letters_to_top5": _weighted_mean(rows, "letters_to_top5"),
        "weighted_extra_letters_to_top5": _weighted_mean(
            rows,
            "extra_letters_to_top5",
        ),
        "candidate_expansion_mean": fmean(expansions) if expansions else 0.0,
        "candidate_expansion_median": median(expansions) if expansions else 0.0,
        "candidate_expansion_p90": _percentile(expansions, 0.9),
        "wildcard_candidates_median": median(candidates) if candidates else 0.0,
        "wildcard_candidates_p90": _percentile(candidates, 0.9),
        "wildcard_candidates_max": max(candidates, default=0),
        "examples": list(rows[:10]),
    }


def analyze_wildcards(
    database_path: Path,
    *,
    sample_size: int = 100,
) -> dict[str, Any]:
    targets = _load_targets(database_path, sample_size)
    index = QueryIndex.from_sqlite(database_path)

    @lru_cache(maxsize=512)
    def result_texts(query: str) -> tuple[str, ...]:
        return tuple(
            result.candidate.text
            for result in index.query(query, limit=None)
        )

    unknown_character_initial = _evaluate_unknown_positions(
        targets["characters"],
        lambda _target: (0,),
        lambda _target: 1,
        lambda target: min(3, len(target.code)),
        result_texts,
    )
    unknown_character_shape = _evaluate_unknown_positions(
        targets["shaped_characters"],
        lambda _target: (1,),
        lambda _target: 2,
        lambda target: min(3, len(target.code)),
        result_texts,
    )
    unknown_phrase_initial = _evaluate_unknown_positions(
        targets["phrases"],
        lambda _target: (1,),
        lambda target: target.initials_length,
        lambda target: min(len(target.code), target.initials_length + 1),
        result_texts,
    )
    two_unknown_phrase_initials = _evaluate_unknown_positions(
        targets["phrases"],
        lambda _target: (0, 1),
        lambda target: target.initials_length,
        lambda target: min(len(target.code), target.initials_length + 2),
        result_texts,
    )

    literal_rows = []
    for target in targets["literal_u"]:
        position = target.code.index("u")
        query = target.code[: position + 1]
        results = index.query(query, limit=None)
        target_result = next(
            (result for result in results if result.candidate.text == target.text),
            None,
        )
        literal_rows.append(
            {
                "text": target.text,
                "code": target.code,
                "query": query,
                "frequency": target.frequency,
                "rank": (
                    next(
                        index
                        for index, result in enumerate(results, start=1)
                        if result.candidate.text == target.text
                    )
                    if target_result is not None
                    else len(results) + 1
                ),
                "wildcard_cost": (
                    target_result.wildcard_cost if target_result is not None else None
                ),
                "literal_cost_zero": (
                    target_result is not None and target_result.wildcard_cost == 0
                ),
                "top5": (
                    target_result is not None
                    and target.text
                    in [result.candidate.text for result in results[:5]]
                ),
                "candidate_count": len(results),
            }
        )

    return {
        "database": database_path.as_posix(),
        "sample_size": sample_size,
        "candidate_count": len(index.candidates),
        "scenarios": {
            "unknown_character_initial": _summarize(unknown_character_initial),
            "unknown_character_shape": _summarize(unknown_character_shape),
            "unknown_phrase_initial": _summarize(unknown_phrase_initial),
            "two_unknown_phrase_initials": _summarize(
                two_unknown_phrase_initials
            ),
            "literal_u": {
                "sample_count": len(literal_rows),
                "literal_cost_zero_rate": _weighted_rate(
                    literal_rows,
                    "literal_cost_zero",
                ),
                "weighted_top5_rate": _weighted_rate(literal_rows, "top5"),
                "examples": literal_rows[:10],
            },
        },
    }


def _format_percent(value: float) -> str:
    return f"{value * 100:.1f}%"


def render_wildcard_report(payload: Mapping[str, Any]) -> str:
    scenarios = payload["scenarios"]
    labels = {
        "unknown_character_initial": "单字读音未知",
        "unknown_character_shape": "单字一个形码未知",
        "unknown_phrase_initial": "词组一个音首未知",
        "two_unknown_phrase_initials": "词组连续两个音首未知",
    }
    lines = [
        "# `u` 通配专项实验",
        "",
        f"- 候选码记录：{payload['candidate_count']:,}",
        f"- 每个场景抽样：{payload['sample_size']:,} 个高频目标",
        "- 排序严格让字面 `u` 成本为 0，通配展开每位成本加 1。",
        "",
        "## 汇总",
        "",
        "| 场景 | 预算内加权 Top 5 | 加权到 Top 5 字母数 | 候选膨胀中位数 | 候选膨胀 P90 | 通配候选 P90 |",
        "| --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for key, label in labels.items():
        row = scenarios[key]
        lines.append(
            f"| {label} | {_format_percent(row['weighted_top5_rate_at_budget'])} | "
            f"{row['weighted_letters_to_top5']:.2f} | "
            f"{row['candidate_expansion_median']:.1f}× | "
            f"{row['candidate_expansion_p90']:.1f}× | "
            f"{row['wildcard_candidates_p90']:.0f} |"
        )
    literal = scenarios["literal_u"]
    lines.extend(
        [
            "",
            "## 字面 `u`",
            "",
            f"- 抽样：{literal['sample_count']:,}",
            f"- 真实字母 `u` 被识别为成本 0：{_format_percent(literal['literal_cost_zero_rate'])}",
            f"- 目标在 Top 5：{_format_percent(literal['weighted_top5_rate'])}",
            "",
            "## 结论",
            "",
            "- `u` 保留为单位置通配符；不会跨越任意长度。",
            "- 字面相同的 `u` 必须先按精确匹配处理，再考虑通配展开。",
            "- 连续两个 `u` 允许使用，但候选膨胀明显，界面应提示继续输入已知形码。",
            "- 不把 `u` 写入正式码表示未知部件；不可命名部件继续采用跳过或完整拼音后备。",
            "",
        ]
    )
    return "\n".join(lines)


def write_wildcard_report(output_dir: Path, payload: Mapping[str, Any]) -> None:
    output_dir.mkdir(parents=True, exist_ok=True)
    (output_dir / "summary.json").write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    (output_dir / "summary.md").write_text(
        render_wildcard_report(payload),
        encoding="utf-8",
    )
