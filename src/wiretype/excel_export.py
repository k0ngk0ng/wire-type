from __future__ import annotations

import json
import sqlite3
from datetime import datetime
from pathlib import Path
from typing import Any, Iterable, Sequence

try:
    import xlsxwriter
except ModuleNotFoundError as exc:  # pragma: no cover - environment-dependent
    raise RuntimeError(
        "Excel export requires XlsxWriter. Install it with: python3 -m pip install XlsxWriter"
    ) from exc


SCOPE_LABELS = {
    "all-encodable": "全部可编码",
    "frequency-known": "有频率记录",
    "top-3500": "高频 3,500",
    "top-500": "高频 500",
}


def _json_list(value: str | None, separator: str = "、") -> str:
    if not value:
        return ""
    try:
        parsed = json.loads(value)
    except json.JSONDecodeError:
        return value
    if not isinstance(parsed, list):
        return str(parsed)
    return separator.join(str(item) for item in parsed)


def _write_header(
    worksheet: Any,
    headers: Sequence[str],
    header_format: Any,
) -> None:
    worksheet.write_row(0, 0, headers, header_format)
    worksheet.freeze_panes(1, 0)
    worksheet.autofilter(0, 0, 0, len(headers) - 1)


def _set_widths(worksheet: Any, widths: Sequence[float]) -> None:
    for column, width in enumerate(widths):
        worksheet.set_column(column, column, width)


def _write_character_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("汉字编码")
    worksheet.set_tab_color("#4472C4")
    worksheet.set_zoom(90)
    headers = (
        "序号",
        "汉字",
        "Unicode",
        "字形体系",
        "主拼音",
        "其他读音",
        "音首",
        "部首",
        "IDS 拆分",
        "jieba 单字独立词频",
        "单字词频排名",
        "可编码",
        "浅拆部件",
        "末级部件",
        "渐进部件",
        "仅音首码",
        "浅拆码",
        "末级码",
        "渐进码",
        "拼音后备码",
        "v1 可解释后备码",
    )
    _write_header(worksheet, headers, formats["header"])
    worksheet.freeze_panes(1, 2)
    _set_widths(
        worksheet,
        (7, 7, 12, 12, 12, 20, 7, 7, 22, 12, 11, 9, 25, 30, 36, 11, 12, 13, 16, 16, 18),
    )

    query = """
        SELECT
            c.character,
            c.unicode_codepoint,
            c.script_class,
            c.primary_pinyin,
            c.pinyin_aliases_json,
            c.initial,
            c.radical,
            c.decomposition,
            c.frequency,
            c.frequency_rank,
            c.encodable,
            c.shallow_components_json,
            c.terminal_components_json,
            c.progressive_components_json,
            b.sound_code,
            b.shallow_code,
            b.terminal_code,
            b.progressive_code,
            b.pinyin_fallback_code,
            b.readable_fallback_code
        FROM characters AS c
        LEFT JOIN character_codebook AS b ON b.character = c.character
        ORDER BY
            c.frequency_rank IS NULL,
            c.frequency_rank,
            c.unicode_codepoint
    """
    rows = connection.execute(query)
    row_count = 0
    for row_number, row in enumerate(rows, start=1):
        row_count += 1
        values: list[Any] = [
            row_number,
            row["character"],
            f"U+{row['unicode_codepoint']:04X}",
            row["script_class"],
            row["primary_pinyin"] or "",
            _json_list(row["pinyin_aliases_json"]),
            row["initial"] or "",
            row["radical"] or "",
            row["decomposition"] or "",
            row["frequency"],
            row["frequency_rank"],
            "是" if row["encodable"] else "否",
            _json_list(row["shallow_components_json"]),
            _json_list(row["terminal_components_json"]),
            _json_list(row["progressive_components_json"]),
            row["sound_code"] or "",
            row["shallow_code"] or "",
            row["terminal_code"] or "",
            row["progressive_code"] or "",
            row["pinyin_fallback_code"] or "",
            row["readable_fallback_code"] or "",
        ]
        for column, value in enumerate(values):
            if column == 1:
                cell_format = formats["hanzi"]
            elif column >= 15:
                cell_format = formats["code"]
            elif column in {9, 10}:
                cell_format = formats["integer"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)

    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    worksheet.conditional_format(
        1,
        10,
        row_count,
        10,
        {
            "type": "3_color_scale",
            "min_color": "#63BE7B",
            "mid_color": "#FFEB84",
            "max_color": "#F8696B",
        },
    )
    worksheet.conditional_format(
        1,
        20,
        row_count,
        20,
        {"type": "no_blanks", "format": formats["preferred_code"]},
    )
    return row_count


def _write_lexicon_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("jieba词典")
    worksheet.set_tab_color("#8064A2")
    worksheet.set_zoom(90)
    headers = (
        "总排名",
        "词条",
        "类型",
        "字数",
        "jieba 原始词频",
        "词性",
        "词库层级",
        "字形体系",
        "词级拼音",
        "词级音首",
        "WireType v1 草案码",
        "形码后缀",
        "读音来源",
        "来源优先级",
        "读音说明",
    )
    _write_header(worksheet, headers, formats["header_purple"])
    worksheet.freeze_panes(1, 2)
    _set_widths(
        worksheet,
        (11, 30, 10, 9, 18, 12, 14, 12, 36, 14, 28, 24, 22, 12, 36),
    )

    query = """
        SELECT l.word, l.frequency, l.frequency_rank, l.part_of_speech,
               l.character_length, l.is_single_character,
               t.tier, s.script_class, p.syllables_json, p.initials,
               p.source AS pronunciation_source,
               p.source_priority, p.note AS pronunciation_note,
               x.code, x.shape_suffix
        FROM jieba_lexicon AS l
        JOIN lexicon_tiers AS t ON t.word = l.word
        JOIN lexicon_scripts AS s ON s.word = l.word
        LEFT JOIN phrase_pronunciations AS p
            ON p.word = l.word AND p.is_primary = 1
        LEFT JOIN phrase_codes AS x
            ON x.word = p.word
           AND x.pronunciation_index = p.pronunciation_index
           AND x.is_primary = 1
        ORDER BY l.frequency_rank
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (
            row["frequency_rank"],
            row["word"],
            "单字" if row["is_single_character"] else "词组",
            row["character_length"],
            row["frequency"],
            row["part_of_speech"],
            row["tier"],
            row["script_class"],
            _json_list(row["syllables_json"], " "),
            row["initials"] or "",
            row["code"] or "",
            row["shape_suffix"] or "",
            row["pronunciation_source"] or "",
            row["source_priority"],
            row["pronunciation_note"] or "",
        )
        for column, value in enumerate(values):
            if column in {0, 3, 4, 13}:
                cell_format = formats["integer"]
            elif column == 1 and row["is_single_character"]:
                cell_format = formats["hanzi"]
            elif column in {9, 10, 11}:
                cell_format = formats["code"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)

    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    worksheet.conditional_format(
        1,
        0,
        row_count,
        0,
        {
            "type": "3_color_scale",
            "min_color": "#63BE7B",
            "mid_color": "#FFEB84",
            "max_color": "#F8696B",
        },
    )
    return row_count


def _write_character_variants_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("单字编码变体")
    worksheet.set_tab_color("#5B9BD5")
    worksheet.set_zoom(90)
    headers = (
        "汉字",
        "变体序号",
        "编码",
        "类型",
        "读音",
        "词级证据频率",
        "词级证据占比",
        "部件",
        "默认启用",
        "匹配成本",
        "来源",
        "解释",
    )
    _write_header(worksheet, headers, formats["header"])
    worksheet.freeze_panes(1, 3)
    _set_widths(
        worksheet,
        (8, 10, 24, 22, 14, 16, 16, 34, 12, 12, 30, 55),
    )
    query = """
        SELECT v.character, v.variant_index, v.code, v.variant_kind,
               v.pronunciation, p.evidence_frequency, p.evidence_share,
               v.components_json, v.is_default, v.match_cost,
               v.source, v.explanation
        FROM character_code_variants AS v
        LEFT JOIN character_pronunciations AS p
          ON p.character = v.character AND p.pinyin = v.pronunciation
        ORDER BY v.character, v.variant_index
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (
            row["character"],
            row["variant_index"],
            row["code"],
            row["variant_kind"],
            row["pronunciation"],
            row["evidence_frequency"],
            row["evidence_share"],
            _json_list(row["components_json"]),
            "是" if row["is_default"] else "否",
            row["match_cost"],
            row["source"],
            row["explanation"],
        )
        for column, value in enumerate(values):
            if column == 0:
                cell_format = formats["hanzi"]
            elif column == 2:
                cell_format = formats["code"]
            elif column in {1, 5, 9}:
                cell_format = formats["integer"]
            elif column == 6:
                cell_format = formats["percent"]
            elif column in {7, 11}:
                cell_format = formats["wrap"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)
    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    return row_count


def _write_components_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("部件归一")
    worksheet.set_tab_color("#A5A5A5")
    headers = ("部件", "归一汉字", "名称", "编码", "说明", "来源", "示例字")
    _write_header(worksheet, headers, formats["header"])
    _set_widths(worksheet, (10, 12, 16, 10, 24, 34, 30))
    query = """
        SELECT component, normalized_character, normalized_name, code,
               notes, source, examples_json
        FROM component_normalizations
        ORDER BY component
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (
            row["component"],
            row["normalized_character"],
            row["normalized_name"],
            row["code"],
            row["notes"],
            row["source"],
            _json_list(row["examples_json"]),
        )
        for column, value in enumerate(values):
            if column in {0, 1}:
                cell_format = formats["hanzi"]
            elif column == 3:
                cell_format = formats["code"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)
    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    return row_count


def _write_script_variants_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("简繁映射")
    worksheet.set_tab_color("#FFC000")
    headers = ("源字", "目标字", "关系", "目标顺序", "来源")
    _write_header(worksheet, headers, formats["header_orange"])
    _set_widths(worksheet, (10, 10, 30, 12, 24))
    query = """
        SELECT source_character, target_character, relation,
               target_index, source_name
        FROM script_variants
        ORDER BY source_character, relation, target_index, target_character
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (
            row["source_character"],
            row["target_character"],
            row["relation"],
            row["target_index"],
            row["source_name"],
        )
        for column, value in enumerate(values):
            if column in {0, 1}:
                cell_format = formats["hanzi"]
            elif column == 3:
                cell_format = formats["integer"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)
    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    return row_count


def _write_failures_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("未编码条目")
    worksheet.set_tab_color("#C00000")
    headers = ("类型", "条目", "原因", "详情")
    _write_header(worksheet, headers, formats["header_orange"])
    _set_widths(worksheet, (14, 28, 34, 70))
    query = """
        SELECT entry_type, text, reason, details
        FROM encoding_failures
        ORDER BY entry_type, text
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (row["entry_type"], row["text"], row["reason"], row["details"])
        for column, value in enumerate(values):
            worksheet.write(
                row_number,
                column,
                value,
                formats["wrap"] if column == 3 else formats["body"],
            )
    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    return row_count


def _write_stats_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
) -> int:
    worksheet = workbook.add_worksheet("方案比较")
    worksheet.set_tab_color("#70AD47")
    worksheet.set_zoom(90)
    headers = (
        "范围",
        "方案",
        "主要方案",
        "字数",
        "平均码长",
        "不同编码数",
        "码空间重复率",
        "唯一全码率",
        "频率加权重码率",
        "P90 同码组",
        "最大同码组",
        "Top 1 @2",
        "Top 1 @3",
        "Top 5 @2",
        "Top 5 @3",
        "Top 5 @4",
    )
    _write_header(worksheet, headers, formats["header_green"])
    worksheet.freeze_panes(1, 2)
    _set_widths(worksheet, (16, 34, 10, 10, 11, 13, 14, 13, 17, 12, 12, 11, 11, 11, 11, 11))

    query = """
        SELECT s.*, x.label, x.is_primary
        FROM scheme_stats AS s
        JOIN schemes AS x ON x.name = s.scheme
        ORDER BY
            CASE s.scope
                WHEN 'all-encodable' THEN 1
                WHEN 'frequency-known' THEN 2
                WHEN 'top-3500' THEN 3
                WHEN 'top-500' THEN 4
            END,
            x.is_primary DESC,
            x.name
    """
    row_count = 0
    for row_number, row in enumerate(connection.execute(query), start=1):
        row_count += 1
        values = (
            SCOPE_LABELS.get(row["scope"], row["scope"]),
            row["label"],
            "是" if row["is_primary"] else "否",
            row["entry_count"],
            row["mean_code_length"],
            row["distinct_code_count"],
            row["code_space_repeat_rate"],
            row["unique_entry_rate"],
            row["weighted_ambiguous_rate"],
            row["exact_group_p90"],
            row["max_exact_group_size"],
            row["weighted_top1_at_2"],
            row["weighted_top1_at_3"],
            row["weighted_top5_at_2"],
            row["weighted_top5_at_3"],
            row["weighted_top5_at_4"],
        )
        for column, value in enumerate(values):
            if column in {6, 7, 8, 11, 12, 13, 14, 15}:
                cell_format = formats["percent"]
            elif column == 4:
                cell_format = formats["decimal"]
            elif column in {3, 5, 9, 10}:
                cell_format = formats["integer"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)

    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    for column in (7, 11, 12, 13, 14, 15):
        worksheet.conditional_format(
            1,
            column,
            row_count,
            column,
            {
                "type": "3_color_scale",
                "min_color": "#F8696B",
                "mid_color": "#FFEB84",
                "max_color": "#63BE7B",
            },
        )
    for column in (6, 8):
        worksheet.conditional_format(
            1,
            column,
            row_count,
            column,
            {
                "type": "3_color_scale",
                "min_color": "#63BE7B",
                "mid_color": "#FFEB84",
                "max_color": "#F8696B",
            },
        )
    return row_count


def _collision_rows(
    connection: sqlite3.Connection,
    where_clause: str = "",
    parameters: Iterable[Any] = (),
) -> Iterable[sqlite3.Row]:
    query = f"""
        SELECT c.scope, c.scheme, s.label, c.code, c.group_size,
               c.total_weight, c.characters_json
        FROM collision_groups AS c
        JOIN schemes AS s ON s.name = c.scheme
        {where_clause}
        ORDER BY c.group_size DESC, c.total_weight DESC, c.code
    """
    return connection.execute(query, tuple(parameters))


def _write_collision_sheet(
    workbook: Any,
    connection: sqlite3.Connection,
    formats: dict[str, Any],
    *,
    name: str,
    where_clause: str = "",
    parameters: Iterable[Any] = (),
    limit: int | None = None,
) -> int:
    worksheet = workbook.add_worksheet(name)
    worksheet.set_tab_color("#ED7D31")
    worksheet.set_zoom(90)
    headers = ("范围", "方案", "编码", "重码数量", "总权重", "汉字")
    _write_header(worksheet, headers, formats["header_orange"])
    worksheet.freeze_panes(1, 3)
    _set_widths(worksheet, (16, 34, 18, 12, 14, 90))

    row_count = 0
    for row_number, row in enumerate(
        _collision_rows(connection, where_clause, parameters), start=1
    ):
        if limit is not None and row_count >= limit:
            break
        row_count += 1
        values = (
            SCOPE_LABELS.get(row["scope"], row["scope"]),
            row["label"],
            row["code"],
            row["group_size"],
            row["total_weight"],
            _json_list(row["characters_json"], " "),
        )
        for column, value in enumerate(values):
            if column == 2:
                cell_format = formats["code"]
            elif column in {3, 4}:
                cell_format = formats["integer"]
            elif column == 5:
                cell_format = formats["wrap"]
            else:
                cell_format = formats["body"]
            worksheet.write(row_number, column, value, cell_format)

    worksheet.autofilter(0, 0, row_count, len(headers) - 1)
    worksheet.conditional_format(
        1,
        3,
        row_count,
        3,
        {"type": "data_bar", "bar_color": "#ED7D31"},
    )
    return row_count


def _write_notes_sheet(
    workbook: Any,
    formats: dict[str, Any],
    counts: dict[str, int],
    database_path: Path,
) -> None:
    worksheet = workbook.add_worksheet("说明")
    worksheet.set_tab_color("#A5A5A5")
    worksheet.set_column("A:A", 24)
    worksheet.set_column("B:B", 92)
    worksheet.hide_gridlines(2)
    worksheet.merge_range("A1:B1", "WireType 汉字编码研究数据", formats["title"])
    rows = [
        ("数据库", database_path.as_posix()),
        ("汉字编码行数", f"{counts['characters']:,}"),
        ("jieba 中文词条", f"{counts['lexicon']:,}（单字和词组混合）"),
        ("jieba 多字词组", f"{counts['phrases']:,}"),
        ("词组编码行数", f"{counts['phrase_codes']:,}"),
        ("单字编码变体", f"{counts['character_variants']:,}"),
        ("部件归一记录", f"{counts['components']:,}"),
        ("简繁映射记录", f"{counts['script_variants']:,}"),
        ("未编码条目", f"{counts['failures']:,}"),
        ("方案统计行数", f"{counts['stats']:,}"),
        ("全部重码组", f"{counts['collisions']:,}"),
        ("范围说明", "全部可编码、有频率记录、高频 3,500、高频 500"),
        ("推荐先看", "jieba词典 → 词级拼音与 v1 草案码；汉字编码 → v1 可解释后备码；方案比较 → 高频 3,500 / 有频率记录"),
        ("唯一全码率", "完整输入码只对应一个字的比例。它不是实际按键数。"),
        ("Top 5 @3", "输入不超过 3 个字母时，目标进入前 5 候选的频率加权比例。"),
        (
            "单字频率含义",
            "只取该汉字作为独立词条时的 jieba 原始词频；不会把包含它的词组频率累加进来。",
        ),
        (
            "词组频率含义",
            "jieba词典工作表保留原始词组权重。官方未给出完整可复现的语料来源，因此只作为研究代理。",
        ),
        ("文字范围", "包含常用简体、繁体及部分部件字，不是全部 Unicode 历史表意文字。"),
        ("许可证", "数据库包含 Make Me a Hanzi（LGPL-3.0-or-later）衍生数据；分发前请查看 data/SOURCES.md。"),
    ]
    for row_number, (label, value) in enumerate(rows, start=2):
        worksheet.write(row_number, 0, label, formats["note_label"])
        worksheet.write(row_number, 1, value, formats["note_value"])
        worksheet.set_row(row_number, 30)

    color_row = len(rows) + 3
    worksheet.write(color_row, 0, "颜色提示", formats["section"])
    worksheet.write(color_row + 1, 0, "绿色", formats["note_label"])
    worksheet.write(
        color_row + 1,
        1,
        "唯一率或 Top K 越高越好",
        formats["note_value"],
    )
    worksheet.write(color_row + 2, 0, "红色", formats["note_label"])
    worksheet.write(
        color_row + 2,
        1,
        "重码率越高越需要检查",
        formats["note_value"],
    )


def export_excel(database_path: Path, output_path: Path) -> dict[str, int]:
    if not database_path.exists():
        raise FileNotFoundError(
            f"Database not found: {database_path}. Run `make database` first."
        )
    output_path.parent.mkdir(parents=True, exist_ok=True)

    connection = sqlite3.connect(
        f"file:{database_path.resolve()}?mode=ro",
        uri=True,
    )
    connection.row_factory = sqlite3.Row
    workbook = xlsxwriter.Workbook(
        output_path,
        {
            "strings_to_urls": False,
            "constant_memory": False,
        },
    )
    workbook.set_properties(
        {
            "title": "WireType 汉字编码研究数据",
            "subject": "中文输入法编码与重码比较",
            "author": "WireType",
            "comments": f"Generated from {database_path.as_posix()}",
            "created": datetime(1980, 1, 1),
        }
    )

    base_font = "PingFang SC"
    formats = {
        "header": workbook.add_format(
            {
                "font_name": base_font,
                "bold": True,
                "font_color": "#FFFFFF",
                "bg_color": "#4472C4",
                "border": 1,
                "align": "center",
                "valign": "vcenter",
            }
        ),
        "header_green": workbook.add_format(
            {
                "font_name": base_font,
                "bold": True,
                "font_color": "#FFFFFF",
                "bg_color": "#70AD47",
                "border": 1,
                "align": "center",
                "valign": "vcenter",
            }
        ),
        "header_orange": workbook.add_format(
            {
                "font_name": base_font,
                "bold": True,
                "font_color": "#FFFFFF",
                "bg_color": "#ED7D31",
                "border": 1,
                "align": "center",
                "valign": "vcenter",
            }
        ),
        "header_purple": workbook.add_format(
            {
                "font_name": base_font,
                "bold": True,
                "font_color": "#FFFFFF",
                "bg_color": "#8064A2",
                "border": 1,
                "align": "center",
                "valign": "vcenter",
            }
        ),
        "body": workbook.add_format(
            {"font_name": base_font, "valign": "vcenter", "border": 1}
        ),
        "wrap": workbook.add_format(
            {
                "font_name": base_font,
                "valign": "top",
                "text_wrap": True,
                "border": 1,
            }
        ),
        "hanzi": workbook.add_format(
            {
                "font_name": base_font,
                "font_size": 16,
                "align": "center",
                "valign": "vcenter",
                "border": 1,
            }
        ),
        "code": workbook.add_format(
            {
                "font_name": "Menlo",
                "align": "left",
                "valign": "vcenter",
                "border": 1,
            }
        ),
        "preferred_code": workbook.add_format({"bg_color": "#E2F0D9"}),
        "integer": workbook.add_format(
            {
                "font_name": base_font,
                "num_format": "#,##0",
                "valign": "vcenter",
                "border": 1,
            }
        ),
        "decimal": workbook.add_format(
            {
                "font_name": base_font,
                "num_format": "0.00",
                "valign": "vcenter",
                "border": 1,
            }
        ),
        "percent": workbook.add_format(
            {
                "font_name": base_font,
                "num_format": "0.0%",
                "valign": "vcenter",
                "border": 1,
            }
        ),
        "title": workbook.add_format(
            {
                "font_name": base_font,
                "font_size": 20,
                "bold": True,
                "font_color": "#FFFFFF",
                "bg_color": "#4472C4",
                "align": "center",
                "valign": "vcenter",
            }
        ),
        "section": workbook.add_format(
            {"font_name": base_font, "font_size": 14, "bold": True}
        ),
        "note_label": workbook.add_format(
            {
                "font_name": base_font,
                "bold": True,
                "bg_color": "#D9EAF7",
                "border": 1,
                "valign": "top",
            }
        ),
        "note_value": workbook.add_format(
            {
                "font_name": base_font,
                "border": 1,
                "text_wrap": True,
                "valign": "top",
            }
        ),
    }

    try:
        counts = {
            "characters": _write_character_sheet(workbook, connection, formats),
            "lexicon": _write_lexicon_sheet(workbook, connection, formats),
            "character_variants": _write_character_variants_sheet(
                workbook,
                connection,
                formats,
            ),
            "components": _write_components_sheet(workbook, connection, formats),
            "script_variants": _write_script_variants_sheet(
                workbook,
                connection,
                formats,
            ),
            "failures": _write_failures_sheet(workbook, connection, formats),
            "phrases": connection.execute(
                "SELECT COUNT(*) FROM jieba_phrases"
            ).fetchone()[0],
            "phrase_codes": connection.execute(
                "SELECT COUNT(*) FROM phrase_codes"
            ).fetchone()[0],
            "stats": _write_stats_sheet(workbook, connection, formats),
            "focus_collisions": _write_collision_sheet(
                workbook,
                connection,
                formats,
                name="重点重码",
                where_clause=(
                    "WHERE c.scope = ? AND c.scheme = ?"
                ),
                parameters=("frequency-known", "pinyin-fallback-full"),
                limit=500,
            ),
            "collisions": _write_collision_sheet(
                workbook,
                connection,
                formats,
                name="全部重码组",
            ),
        }
        _write_notes_sheet(workbook, formats, counts, database_path)
    finally:
        connection.close()
        workbook.close()

    return counts
