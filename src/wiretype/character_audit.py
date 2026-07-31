from __future__ import annotations

import csv
import io
import json
import sqlite3
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Sequence


AUDIT_VERSION = 1


@dataclass(frozen=True)
class AuditRow:
    audit_index: int
    frequency_rank: int
    character: str
    frequency: int
    primary_pinyin: str
    decomposition: str
    primary_code: str
    components: tuple[str, ...]
    normalized_components: tuple[str, ...]
    components_needing_name_review: tuple[str, ...]
    full_code_collision_size: int
    default_pronunciation_count: int
    decomposition_aliases: tuple[str, ...]
    risk_flags: tuple[str, ...]
    priority: str
    engineering_status: str
    participant_status: str = "pending"


def build_audit(database: Path, limit: int = 3_500) -> tuple[list[AuditRow], dict]:
    if limit <= 0:
        raise ValueError("limit must be positive")
    connection = sqlite3.connect(database)
    connection.row_factory = sqlite3.Row
    try:
        normalizations = {
            row["component"]: row["normalized_character"]
            for row in connection.execute(
                "SELECT component, normalized_character FROM component_normalizations"
            )
        }
        common_standalone = {
            row["character"]
            for row in connection.execute(
                """
                SELECT character
                FROM characters
                WHERE frequency_rank IS NOT NULL AND encodable = 1
                ORDER BY frequency_rank, character
                LIMIT ?
                """,
                (limit,),
            )
        }
        aliases: dict[str, list[str]] = defaultdict(list)
        for row in connection.execute(
            """
            SELECT character, code
            FROM character_code_variants
            WHERE variant_kind = 'decomposition-alias'
            ORDER BY character, variant_index
            """
        ):
            aliases[row["character"]].append(row["code"])
        pronunciation_counts = {
            row["character"]: row["count"]
            for row in connection.execute(
                """
                SELECT character, COUNT(*) AS count
                FROM character_pronunciations
                WHERE is_default = 1
                GROUP BY character
                """
            )
        }
        collision_sizes = {
            row["code"]: row["count"]
            for row in connection.execute(
                """
                SELECT code, COUNT(DISTINCT character) AS count
                FROM character_code_variants
                WHERE is_primary = 1
                GROUP BY code
                """
            )
        }
        source_rows = list(
            connection.execute(
                """
                SELECT
                    c.frequency_rank,
                    c.character,
                    c.frequency,
                    c.primary_pinyin,
                    c.decomposition,
                    v.code,
                    v.components_json
                FROM characters AS c
                JOIN character_code_variants AS v
                  ON v.character = c.character AND v.is_primary = 1
                WHERE c.frequency_rank IS NOT NULL AND c.encodable = 1
                ORDER BY c.frequency_rank, c.character
                LIMIT ?
                """,
                (limit,),
            )
        )
    finally:
        connection.close()

    output: list[AuditRow] = []
    reviewed_component_counts: Counter[str] = Counter()
    reviewed_component_examples: dict[str, list[str]] = defaultdict(list)
    for audit_index, source in enumerate(source_rows, start=1):
        components = tuple(json.loads(source["components_json"]))
        normalized = tuple(
            f"{component}→{normalizations[component]}"
            for component in components
            if component in normalizations
        )
        needs_review = tuple(
            component
            for component in components
            if component not in normalizations and component not in common_standalone
        )
        for component in dict.fromkeys(needs_review):
            reviewed_component_counts[component] += 1
            if len(reviewed_component_examples[component]) < 8:
                reviewed_component_examples[component].append(source["character"])

        collision_size = collision_sizes[source["code"]]
        default_pronunciations = pronunciation_counts.get(source["character"], 1)
        character_aliases = tuple(aliases.get(source["character"], ()))
        flags: list[str] = []
        if needs_review:
            flags.append("component-name-review")
        if "?" in source["decomposition"] or "？" in source["decomposition"]:
            flags.append("unknown-ids")
        if not components:
            flags.append("full-pinyin-fallback")
        if character_aliases:
            flags.append("manual-decomposition-alias")
        if default_pronunciations > 1:
            flags.append("multiple-default-pronunciations")
        if collision_size > 1:
            flags.append("full-code-collision")
        if len(source["code"]) > 8:
            flags.append("long-full-code")

        frequency_rank = int(source["frequency_rank"])
        if needs_review and audit_index <= 500:
            priority = "P0"
        elif needs_review:
            priority = "P1"
        elif flags:
            priority = "P2"
        else:
            priority = "P3"
        if character_aliases:
            engineering_status = "reviewed-alias-present"
        elif needs_review:
            engineering_status = "needs-component-name-review"
        else:
            engineering_status = "mechanically-checked"

        output.append(
            AuditRow(
                audit_index=audit_index,
                frequency_rank=frequency_rank,
                character=source["character"],
                frequency=int(source["frequency"]),
                primary_pinyin=source["primary_pinyin"],
                decomposition=source["decomposition"],
                primary_code=source["code"],
                components=components,
                normalized_components=normalized,
                components_needing_name_review=needs_review,
                full_code_collision_size=collision_size,
                default_pronunciation_count=default_pronunciations,
                decomposition_aliases=character_aliases,
                risk_flags=tuple(flags),
                priority=priority,
                engineering_status=engineering_status,
            )
        )

    priority_counts = Counter(row.priority for row in output)
    flag_counts = Counter(flag for row in output for flag in row.risk_flags)
    stats = {
        "audit_version": AUDIT_VERSION,
        "limit": limit,
        "row_count": len(output),
        "priority_counts": dict(sorted(priority_counts.items())),
        "flag_counts": dict(sorted(flag_counts.items())),
        "components_needing_name_review": [
            {
                "component": component,
                "count": count,
                "examples": reviewed_component_examples[component],
            }
            for component, count in sorted(
                reviewed_component_counts.items(),
                key=lambda item: (-item[1], ord(item[0])),
            )
        ],
    }
    return output, stats


def render_tsv(rows: Sequence[AuditRow]) -> str:
    output = io.StringIO()
    writer = csv.writer(output, delimiter="\t", lineterminator="\n")
    writer.writerow(
        [
            "audit_index",
            "frequency_rank",
            "character",
            "frequency",
            "primary_pinyin",
            "decomposition",
            "primary_code",
            "components",
            "normalized_components",
            "components_needing_name_review",
            "full_code_collision_size",
            "default_pronunciation_count",
            "decomposition_aliases",
            "risk_flags",
            "priority",
            "engineering_status",
            "participant_status",
        ]
    )
    for row in rows:
        writer.writerow(
            [
                row.audit_index,
                row.frequency_rank,
                row.character,
                row.frequency,
                row.primary_pinyin,
                row.decomposition,
                row.primary_code,
                " ".join(row.components),
                " ".join(row.normalized_components),
                " ".join(row.components_needing_name_review),
                row.full_code_collision_size,
                row.default_pronunciation_count,
                " ".join(row.decomposition_aliases),
                ",".join(row.risk_flags),
                row.priority,
                row.engineering_status,
                row.participant_status,
            ]
        )
    return output.getvalue()


def render_markdown(rows: Sequence[AuditRow], stats: dict) -> str:
    priority = stats["priority_counts"]
    flags = stats["flag_counts"]
    lines = [
        "# 高频 3,500 字工程审查清单 v1",
        "",
        "日期：2026-07-30。",
        "",
        "## 结论",
        "",
        f"已把 SQLite 中频率最高的 {len(rows):,} 个可编码汉字逐项展开到 TSV。",
        "这完成的是工程清单和风险分层，不是真人自然拆分测试；TSV 的 "
        "`participant_status` 因此统一保留为 `pending`。",
        "",
        "当前实现会把词典中有拼音的部件视为可读。为了避免把这一技术条件误当成普通用户一定会命名，审查又采用了更保守的启发式：部件若既不在版本化归一表中，也不属于本清单内的高频独立字，就标记 `component-name-review`。",
        "",
        "| 优先级 | 数量 | 含义 |",
        "| --- | ---: | --- |",
        f"| P0 | {priority.get('P0', 0):,} | 前 500 字中存在需确认名称的部件 |",
        f"| P1 | {priority.get('P1', 0):,} | 其余高频字中存在需确认名称的部件 |",
        f"| P2 | {priority.get('P2', 0):,} | 拼音后备、碰撞、多音、人工别名或长码等专项 |",
        f"| P3 | {priority.get('P3', 0):,} | 当前规则下无额外自动风险标记 |",
        "",
        "主要标记：",
        "",
        f"- 需确认部件名称：{flags.get('component-name-review', 0):,} 字；",
        f"- 完整拼音后备：{flags.get('full-pinyin-fallback', 0):,} 字；",
        f"- IDS 含未知片段：{flags.get('unknown-ids', 0):,} 字；",
        f"- 已有人工拆分别名：{flags.get('manual-decomposition-alias', 0):,} 字；",
        f"- 完整码仍有碰撞：{flags.get('full-code-collision', 0):,} 字。",
        "",
        "## 最高优先级样本",
        "",
        "| 序 | 字 | 拼音 | 主码 | 当前部件 | 需确认名称 | 风险 |",
        "| ---: | --- | --- | --- | --- | --- | --- |",
    ]
    for row in [row for row in rows if row.priority == "P0"][:30]:
        lines.append(
            f"| {row.audit_index} | {row.character} | {row.primary_pinyin} | `{row.primary_code}` | "
            f"{' '.join(row.components) or '—'} | "
            f"{' '.join(row.components_needing_name_review) or '—'} | "
            f"{', '.join(row.risk_flags)} |"
        )
    lines.extend(
        [
            "",
            "完整 P0/P1/P2/P3 列表见 `high-frequency-3500.tsv`。",
            "",
            "## 最常见的待确认部件",
            "",
            "| 部件 | 影响字数 | 高频例字 |",
            "| --- | ---: | --- |",
        ]
    )
    for item in stats["components_needing_name_review"][:40]:
        lines.append(
            f"| {item['component']} | {item['count']:,} | {'、'.join(item['examples'])} |"
        )
    lines.extend(
        [
            "",
            "## 使用方式",
            "",
            "1. 工程审查先处理 P0，再处理 P1；能稳定归一的部件进入版本化归一表。",
            "2. 无稳定名称的部件应从正式形码流跳过；如果全部被跳过，使用完整拼音后备。",
            "3. 参与者测试填写 `participant_status`，并记录其自然拆法；自动脚本不得代填真人结果。",
            "4. 修改部件规则后必须重建 SQLite、Excel、WTD 和 golden，并重跑短输入指标。",
            "",
            "当前 6 条人工拆分别名已有工程解释，但仍要随固定真人语料一起验证。",
            "",
        ]
    )
    return "\n".join(lines)


def write_audit(database: Path, output_dir: Path, limit: int = 3_500) -> dict:
    rows, stats = build_audit(database, limit)
    output_dir.mkdir(parents=True, exist_ok=True)
    (output_dir / "high-frequency-3500.tsv").write_text(
        render_tsv(rows), encoding="utf-8"
    )
    (output_dir / "summary.md").write_text(
        render_markdown(rows, stats), encoding="utf-8"
    )
    (output_dir / "summary.json").write_text(
        json.dumps(stats, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )
    return stats
