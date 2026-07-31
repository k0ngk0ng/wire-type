from __future__ import annotations

import csv
import json
import math
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from statistics import fmean
from typing import Any, Iterable, Mapping, Sequence

from .encoding import EncodingEngine, UNKNOWN_GLYPHS, pinyin_spelling, primary_pinyin


@dataclass(frozen=True)
class CharacterEntry:
    rank: int
    source_rank: int
    character: str
    frequency: int
    pinyin: str
    pinyin_aliases: tuple[str, ...]
    initial: str
    radical: str
    decomposition: str
    shallow_components: tuple[str, ...]
    terminal_components: tuple[str, ...]
    progressive_components: tuple[str, ...]


@dataclass(frozen=True)
class Scheme:
    name: str
    strategy: str
    max_shape: int | None
    label: str


PRIMARY_SCHEMES: tuple[Scheme, ...] = (
    Scheme("sound", "sound", 0, "仅音首"),
    Scheme("shallow-full", "shallow", None, "浅拆全码"),
    Scheme("terminal-full", "terminal", None, "末级拆全码"),
    Scheme("progressive-full", "progressive", None, "渐进拆全码"),
    Scheme(
        "pinyin-fallback-full",
        "pinyin-fallback",
        None,
        "渐进拆 + 独体字拼音后备",
    ),
    Scheme(
        "readable-fallback-full",
        "readable-fallback",
        None,
        "跳过不可命名部件 + 无形码时拼音后备",
    ),
)

FALLBACK_SCHEMES: tuple[Scheme, ...] = (
    Scheme("visual-fallback-full", "visual-fallback", None, "独体字继续拆自身"),
    Scheme("hybrid-fallback-full", "hybrid-fallback", None, "字形优先，否则拼音"),
)


def all_schemes() -> tuple[Scheme, ...]:
    capped = tuple(
        Scheme(
            f"{strategy}-{cap}",
            strategy,
            cap,
            f"{label}，最多 {cap} 个形码",
        )
        for strategy, label in (
            ("shallow", "浅拆"),
            ("terminal", "末级拆"),
            ("progressive", "渐进拆"),
        )
        for cap in range(1, 5)
    )
    fallback_capped = tuple(
        Scheme(
            f"pinyin-fallback-{cap}",
            "pinyin-fallback",
            cap,
            f"渐进拆 + 拼音后备，最多 {cap} 个后缀码",
        )
        for cap in range(1, 5)
    )
    return PRIMARY_SCHEMES + FALLBACK_SCHEMES + capped + fallback_capped


def build_entries(
    frequencies: Sequence[tuple[str, int]],
    records: Mapping[str, Mapping[str, Any]],
    engine: EncodingEngine,
    limit: int,
) -> tuple[list[CharacterEntry], dict[str, Any]]:
    entries: list[CharacterEntry] = []
    skipped_missing_dictionary: list[str] = []
    skipped_missing_pinyin: list[str] = []

    for source_rank, (character, frequency) in enumerate(frequencies, start=1):
        if len(entries) >= limit:
            break
        record = records.get(character)
        if not record:
            skipped_missing_dictionary.append(character)
            continue
        initial = engine.character_initial(character)
        if not initial:
            skipped_missing_pinyin.append(character)
            continue
        pronunciations = tuple(str(value) for value in record.get("pinyin", []))
        entries.append(
            CharacterEntry(
                rank=len(entries) + 1,
                source_rank=source_rank,
                character=character,
                frequency=frequency,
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

    if len(entries) < limit:
        raise ValueError(f"Only found {len(entries)} usable characters, wanted {limit}")

    selection = {
        "requested": limit,
        "selected": len(entries),
        "source_rows_examined": entries[-1].source_rank,
        "missing_dictionary_count": len(skipped_missing_dictionary),
        "missing_dictionary_examples": skipped_missing_dictionary[:20],
        "missing_pinyin_count": len(skipped_missing_pinyin),
        "missing_pinyin_examples": skipped_missing_pinyin[:20],
    }
    return entries, selection


def components_for(entry: CharacterEntry, strategy: str) -> tuple[str, ...]:
    if strategy == "sound":
        return ()
    if strategy == "shallow":
        return entry.shallow_components
    if strategy == "terminal":
        return entry.terminal_components
    if strategy == "progressive":
        return entry.progressive_components
    raise ValueError(f"Unknown strategy: {strategy}")


def _pinyin_fallback_code(entry: CharacterEntry, max_suffix: int | None) -> str:
    spelling = pinyin_spelling(entry.pinyin)
    if not spelling or not spelling.startswith(entry.initial):
        return entry.initial
    return spelling if max_suffix is None else spelling[: 1 + max_suffix]


def _readable_fallback_code(
    entry: CharacterEntry,
    engine: EncodingEngine,
    max_suffix: int | None,
) -> str:
    component_codes = [
        code
        for component in entry.progressive_components
        if (code := engine.readable_component_code(component)) is not None
    ]
    if not component_codes:
        return _pinyin_fallback_code(entry, max_suffix)
    selected = (
        component_codes
        if max_suffix is None
        else component_codes[:max_suffix]
    )
    return entry.initial + "".join(selected)


def codes_for_scheme(
    entries: Sequence[CharacterEntry],
    engine: EncodingEngine,
    scheme: Scheme,
) -> dict[str, str]:
    codes: dict[str, str] = {}
    for entry in entries:
        if scheme.strategy == "readable-fallback":
            code = _readable_fallback_code(
                entry,
                engine,
                scheme.max_shape,
            )
        elif scheme.strategy == "pinyin-fallback":
            if entry.progressive_components:
                code = engine.encode_components(
                    entry.initial,
                    entry.progressive_components,
                    max_shape=scheme.max_shape,
                )
            else:
                code = _pinyin_fallback_code(entry, scheme.max_shape)
        elif scheme.strategy in {"visual-fallback", "hybrid-fallback"}:
            if entry.progressive_components:
                code = engine.encode_components(
                    entry.initial,
                    entry.progressive_components,
                    max_shape=scheme.max_shape,
                )
            else:
                visual = engine.self_visual_fallback_components(entry.character)
                visual_is_clean = visual and not any(
                    component in UNKNOWN_GLYPHS for component in visual
                )
                if scheme.strategy == "visual-fallback":
                    code = (
                        engine.encode_components(
                            entry.initial,
                            visual,
                            max_shape=scheme.max_shape,
                        )
                        if visual
                        else entry.initial
                    )
                elif visual_is_clean:
                    code = engine.encode_components(
                        entry.initial,
                        visual,
                        max_shape=scheme.max_shape,
                    )
                else:
                    code = _pinyin_fallback_code(entry, scheme.max_shape)
        else:
            code = engine.encode_components(
                entry.initial,
                components_for(entry, scheme.strategy),
                max_shape=scheme.max_shape,
            )
        codes[entry.character] = code
    return codes


def percentile(values: Sequence[int], probability: float) -> int:
    if not values:
        return 0
    ordered = sorted(values)
    index = max(0, math.ceil(probability * len(ordered)) - 1)
    return ordered[index]


def weighted_median(values_and_weights: Iterable[tuple[int, int]]) -> float | None:
    pairs = sorted(values_and_weights)
    if not pairs:
        return None
    total = sum(weight for _, weight in pairs)
    threshold = total / 2
    cumulative = 0
    for value, weight in pairs:
        cumulative += weight
        if cumulative >= threshold:
            return float(value)
    return float(pairs[-1][0])


def _build_prefix_ranks(
    entries: Sequence[CharacterEntry],
    codes: Mapping[str, str],
) -> dict[str, dict[str, int]]:
    prefixes: dict[str, list[CharacterEntry]] = defaultdict(list)
    for entry in entries:
        code = codes[entry.character]
        for length in range(1, len(code) + 1):
            prefixes[code[:length]].append(entry)

    ranks: dict[str, dict[str, int]] = {}
    for prefix, candidates in prefixes.items():
        ordered = sorted(candidates, key=lambda item: (-item.frequency, item.rank))
        ranks[prefix] = {
            candidate.character: rank
            for rank, candidate in enumerate(ordered, start=1)
        }
    return ranks


def _prefix_metrics(
    entries: Sequence[CharacterEntry],
    codes: Mapping[str, str],
    max_budget: int = 5,
) -> tuple[dict[str, Any], dict[str, Any]]:
    ranks = _build_prefix_ranks(entries, codes)
    total_frequency = sum(entry.frequency for entry in entries)
    by_budget: dict[str, Any] = {}

    for budget in range(1, max_budget + 1):
        rank_values: list[tuple[CharacterEntry, int]] = []
        for entry in entries:
            code = codes[entry.character]
            query = code[: min(budget, len(code))]
            rank_values.append((entry, ranks[query][entry.character]))

        budget_metrics: dict[str, float] = {}
        for cutoff in (1, 5, 10):
            hits = [entry for entry, rank in rank_values if rank <= cutoff]
            budget_metrics[f"top{cutoff}_rate"] = len(hits) / len(entries)
            budget_metrics[f"weighted_top{cutoff}_rate"] = (
                sum(entry.frequency for entry in hits) / total_frequency
            )
        by_budget[str(budget)] = budget_metrics

    minimum_keys: dict[str, Any] = {}
    for cutoff in (1, 5, 10):
        successes: list[tuple[CharacterEntry, int]] = []
        for entry in entries:
            code = codes[entry.character]
            found: int | None = None
            for length in range(1, len(code) + 1):
                if ranks[code[:length]][entry.character] <= cutoff:
                    found = length
                    break
            if found is not None:
                successes.append((entry, found))

        success_frequency = sum(entry.frequency for entry, _ in successes)
        result: dict[str, Any] = {
            "success_rate": len(successes) / len(entries),
            "weighted_success_rate": success_frequency / total_frequency,
            "mean_keys_when_successful": (
                fmean(length for _, length in successes) if successes else None
            ),
            "weighted_mean_keys_when_successful": (
                sum(entry.frequency * length for entry, length in successes)
                / success_frequency
                if success_frequency
                else None
            ),
            "weighted_median_keys_when_successful": weighted_median(
                (length, entry.frequency) for entry, length in successes
            ),
        }
        minimum_keys[f"top{cutoff}"] = result

    return by_budget, minimum_keys


def evaluate_scheme(
    entries: Sequence[CharacterEntry],
    codes: Mapping[str, str],
) -> dict[str, Any]:
    groups: dict[str, list[CharacterEntry]] = defaultdict(list)
    for entry in entries:
        groups[codes[entry.character]].append(entry)

    total_frequency = sum(entry.frequency for entry in entries)
    exact_sizes = [len(groups[codes[entry.character]]) for entry in entries]
    unique_entries = sum(1 for size in exact_sizes if size == 1)
    ambiguous_frequency = sum(
        entry.frequency
        for entry in entries
        if len(groups[codes[entry.character]]) > 1
    )
    weighted_expected_size = (
        sum(
            entry.frequency * len(groups[codes[entry.character]])
            for entry in entries
        )
        / total_frequency
    )
    prefix, minimum_keys = _prefix_metrics(entries, codes)

    largest_groups = sorted(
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
        "code_space_repeat_rate": 1 - len(groups) / len(entries),
        "unique_entry_rate": unique_entries / len(entries),
        "frequency_weighted_ambiguous_rate": ambiguous_frequency / total_frequency,
        "mean_code_length": fmean(len(code) for code in codes.values()),
        "max_code_length": max(len(code) for code in codes.values()),
        "mean_exact_group_size_by_code": len(entries) / len(groups),
        "mean_exact_group_size_by_entry": fmean(exact_sizes),
        "frequency_weighted_expected_exact_group_size": weighted_expected_size,
        "exact_group_size_p50": percentile(exact_sizes, 0.50),
        "exact_group_size_p90": percentile(exact_sizes, 0.90),
        "exact_group_size_p99": percentile(exact_sizes, 0.99),
        "max_exact_group_size": max(exact_sizes),
        "largest_exact_groups": [
            {
                "code": code,
                "size": len(group),
                "characters": [entry.character for entry in group],
                "pinyin": [entry.pinyin for entry in group],
            }
            for code, group in largest_groups
        ],
        "prefix": prefix,
        "minimum_keys": minimum_keys,
    }


def run_evaluation(
    entries: Sequence[CharacterEntry],
    engine: EncodingEngine,
) -> tuple[dict[str, Any], dict[str, dict[str, str]]]:
    results: dict[str, Any] = {}
    all_codes: dict[str, dict[str, str]] = {}
    for scheme in all_schemes():
        codes = codes_for_scheme(entries, engine, scheme)
        all_codes[scheme.name] = codes
        results[scheme.name] = {
            "label": scheme.label,
            "strategy": scheme.strategy,
            "max_shape": scheme.max_shape,
            **evaluate_scheme(entries, codes),
        }
    return results, all_codes


def _percent(value: float) -> str:
    return f"{value * 100:.1f}%"


def _number(value: float | None, digits: int = 2) -> str:
    return "—" if value is None else f"{value:.{digits}f}"


def write_characters_tsv(
    path: Path,
    entries: Sequence[CharacterEntry],
    all_codes: Mapping[str, Mapping[str, str]],
) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fields = [
        "rank",
        "source_rank",
        "character",
        "frequency",
        "primary_pinyin",
        "pinyin_aliases",
        "initial",
        "radical",
        "decomposition",
        "shallow_components",
        "terminal_components",
        "progressive_components",
        "sound_code",
        "shallow_code",
        "terminal_code",
        "progressive_code",
        "pinyin_fallback_code",
    ]
    with path.open("w", encoding="utf-8", newline="") as target:
        writer = csv.DictWriter(target, fieldnames=fields, delimiter="\t")
        writer.writeheader()
        for entry in entries:
            writer.writerow(
                {
                    "rank": entry.rank,
                    "source_rank": entry.source_rank,
                    "character": entry.character,
                    "frequency": entry.frequency,
                    "primary_pinyin": entry.pinyin,
                    "pinyin_aliases": ",".join(entry.pinyin_aliases),
                    "initial": entry.initial,
                    "radical": entry.radical,
                    "decomposition": entry.decomposition,
                    "shallow_components": " ".join(entry.shallow_components),
                    "terminal_components": " ".join(entry.terminal_components),
                    "progressive_components": " ".join(entry.progressive_components),
                    "sound_code": all_codes["sound"][entry.character],
                    "shallow_code": all_codes["shallow-full"][entry.character],
                    "terminal_code": all_codes["terminal-full"][entry.character],
                    "progressive_code": all_codes["progressive-full"][entry.character],
                    "pinyin_fallback_code": all_codes["pinyin-fallback-full"][entry.character],
                }
            )


def write_summary_json(path: Path, payload: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as target:
        json.dump(payload, target, ensure_ascii=False, indent=2)
        target.write("\n")


def render_markdown_summary(payload: Mapping[str, Any]) -> str:
    results = payload["schemes"]
    lines = [
        "# 高频 500 单字编码实验",
        "",
        "> 这是第一轮工程基线，不是最终输入法成绩。频率来自 jieba 单字词典，拆分来自 Make Me a Hanzi IDS。",
        "",
        "## 一眼结论",
        "",
    ]

    sound = results["sound"]
    progressive = results["progressive-full"]
    fallback = results["pinyin-fallback-full"]
    lines.extend(
        [
            (
                f"- 仅用音首时，500 个字只有 {sound['distinct_code_count']} 个不同编码；"
                f"全码唯一率为 {_percent(sound['unique_entry_rate'])}。"
            ),
            (
                f"- 渐进拆全码把不同编码增加到 {progressive['distinct_code_count']} 个，"
                f"唯一率为 {_percent(progressive['unique_entry_rate'])}，"
                f"平均码长 {progressive['mean_code_length']:.2f}。"
            ),
            (
                f"- 对没有自然形码的字继续输入拼音后，3 个字母内 Top 5 覆盖从 "
                f"{_percent(progressive['prefix']['3']['weighted_top5_rate'])} 提升到 "
                f"{_percent(fallback['prefix']['3']['weighted_top5_rate'])}。"
            ),
            (
                "- 全码唯一率仍不是实际体验：下面同时报告输入若干字母后，目标进入前 1 / 前 5 的概率。"
            ),
            "",
            "## 全码重码",
            "",
            "| 方案 | 平均码长 | 不同编码 | 码空间重复率 | 唯一码条目率 | 频率加权重码率 | 精确同码组 P90 | 最大同码组 |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for scheme in PRIMARY_SCHEMES:
        item = results[scheme.name]
        lines.append(
            "| {label} | {length:.2f} | {distinct} | {repeat} | {unique} | {weighted} | {p90} | {maximum} |".format(
                label=scheme.label,
                length=item["mean_code_length"],
                distinct=item["distinct_code_count"],
                repeat=_percent(item["code_space_repeat_rate"]),
                unique=_percent(item["unique_entry_rate"]),
                weighted=_percent(item["frequency_weighted_ambiguous_rate"]),
                p90=item["exact_group_size_p90"],
                maximum=item["max_exact_group_size"],
            )
        )

    lines.extend(
        [
            "",
            "## 前缀输入体验（按频率排序）",
            "",
            "百分比表示输入不超过该字母数时，目标已经位于相应候选范围。短于预算的全码不会凭空增加按键。",
            "",
            "| 方案 | Top 1 @1 | Top 1 @2 | Top 1 @3 | Top 1 @4 | Top 5 @1 | Top 5 @2 | Top 5 @3 | Top 5 @4 |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for scheme in PRIMARY_SCHEMES:
        item = results[scheme.name]["prefix"]
        lines.append(
            "| {label} | {t11} | {t12} | {t13} | {t14} | {t51} | {t52} | {t53} | {t54} |".format(
                label=scheme.label,
                t11=_percent(item["1"]["weighted_top1_rate"]),
                t12=_percent(item["2"]["weighted_top1_rate"]),
                t13=_percent(item["3"]["weighted_top1_rate"]),
                t14=_percent(item["4"]["weighted_top1_rate"]),
                t51=_percent(item["1"]["weighted_top5_rate"]),
                t52=_percent(item["2"]["weighted_top5_rate"]),
                t53=_percent(item["3"]["weighted_top5_rate"]),
                t54=_percent(item["4"]["weighted_top5_rate"]),
            )
        )

    lines.extend(
        [
            "",
            "## 找到目标所需字母数",
            "",
            "若一个字的全码太短且候选排名靠后，它可能永远无法仅靠继续加形码进入 Top K；因此同时报告成功覆盖率。",
            "",
            "| 方案 | 可达 Top 1（加权） | 达成时平均字母数 | 可达 Top 5（加权） | 达成时平均字母数 |",
            "| --- | ---: | ---: | ---: | ---: |",
        ]
    )
    for scheme in PRIMARY_SCHEMES:
        item = results[scheme.name]["minimum_keys"]
        lines.append(
            "| {label} | {s1} | {k1} | {s5} | {k5} |".format(
                label=scheme.label,
                s1=_percent(item["top1"]["weighted_success_rate"]),
                k1=_number(item["top1"]["weighted_mean_keys_when_successful"]),
                s5=_percent(item["top5"]["weighted_success_rate"]),
                k5=_number(item["top5"]["weighted_mean_keys_when_successful"]),
            )
        )

    lines.extend(
        [
            "",
            "## 最多形码数量扫描",
            "",
            "| 方案 | 平均码长 | 唯一码条目率 | 频率加权重码率 | Top 5 @3 | Top 5 @4 |",
            "| --- | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for strategy, label in (
        ("shallow", "浅拆"),
        ("terminal", "末级拆"),
        ("progressive", "渐进拆"),
    ):
        for cap in range(1, 5):
            item = results[f"{strategy}-{cap}"]
            lines.append(
                "| {label} ≤{cap} | {length:.2f} | {unique} | {ambiguous} | {top3} | {top4} |".format(
                    label=label,
                    cap=cap,
                    length=item["mean_code_length"],
                    unique=_percent(item["unique_entry_rate"]),
                    ambiguous=_percent(item["frequency_weighted_ambiguous_rate"]),
                    top3=_percent(item["prefix"]["3"]["weighted_top5_rate"]),
                    top4=_percent(item["prefix"]["4"]["weighted_top5_rate"]),
                )
            )

    lines.extend(
        [
            "",
            "## 独体字后备方案",
            "",
            "`渐进拆` 对自身就是部首或没有自然拆分的字不追加形码。这里比较三种后备方式。",
            "",
            "| 方案 | 平均码长 | 唯一码条目率 | 频率加权重码率 | Top 1 @3 | Top 5 @2 | Top 5 @3 |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for name, label in (
        ("progressive-full", "不设后备"),
        ("visual-fallback-full", "继续拆自身 IDS"),
        ("pinyin-fallback-full", "继续完整拼音"),
        ("hybrid-fallback-full", "干净 IDS 优先，否则拼音"),
    ):
        item = results[name]
        lines.append(
            "| {label} | {length:.2f} | {unique} | {ambiguous} | {top1} | {top52} | {top53} |".format(
                label=label,
                length=item["mean_code_length"],
                unique=_percent(item["unique_entry_rate"]),
                ambiguous=_percent(item["frequency_weighted_ambiguous_rate"]),
                top1=_percent(item["prefix"]["3"]["weighted_top1_rate"]),
                top52=_percent(item["prefix"]["2"]["weighted_top5_rate"]),
                top53=_percent(item["prefix"]["3"]["weighted_top5_rate"]),
            )
        )
    lines.extend(
        [
            "",
            "虽然混合后备的统计最好，但它要求用户判断某个独体字是否有“干净 IDS”，规则不够透明。统一的拼音后备更适合进入下一轮实验：没有自然部件时，继续输入这个字的标准拼音。它尚未成为正式规则，因为拼音中的字母 `u` 会与 `u` 通配符产生双重含义。",
            "",
            "### 拼音后备的后缀长度",
            "",
            "| 最多后缀码 | 平均码长 | 唯一码条目率 | 频率加权重码率 | Top 5 @2 | Top 5 @3 |",
            "| ---: | ---: | ---: | ---: | ---: | ---: |",
        ]
    )
    for cap in range(1, 5):
        item = results[f"pinyin-fallback-{cap}"]
        lines.append(
            "| {cap} | {length:.2f} | {unique} | {ambiguous} | {top2} | {top3} |".format(
                cap=cap,
                length=item["mean_code_length"],
                unique=_percent(item["unique_entry_rate"]),
                ambiguous=_percent(item["frequency_weighted_ambiguous_rate"]),
                top2=_percent(item["prefix"]["2"]["weighted_top5_rate"]),
                top3=_percent(item["prefix"]["3"]["weighted_top5_rate"]),
            )
        )

    lines.extend(
        [
            "",
            "## 渐进拆全码的最大重码组",
            "",
            "| 编码 | 数量 | 字 |",
            "| --- | ---: | --- |",
        ]
    )
    for group in progressive["largest_exact_groups"]:
        characters = " ".join(
            f"{character}({pinyin})"
            for character, pinyin in zip(group["characters"], group["pinyin"])
        )
        lines.append(f"| `{group['code']}` | {group['size']} | {characters} |")

    selection = payload["selection"]
    lines.extend(
        [
            "",
            "## 数据覆盖与限制",
            "",
            f"- 为得到 {selection['selected']} 个可编码字，共检查了频率表前 {selection['source_rows_examined']} 行。",
            f"- 缺少字典记录：{selection['missing_dictionary_count']} 个；缺少拼音：{selection['missing_pinyin_count']} 个。",
            "- `浅拆` 是当前字 IDS 中直接可见的部件，不递归拆每个部件。",
            "- `末级拆` 会递归到自身为部首或无法继续可靠拆分的部件。",
            "- `渐进拆` 先放浅层部件，再追加更深层提示，因此码通常更长。",
            "- 部件读音目前直接采用数据源拼音；正式版仍需人工维护面向用户的部件归一表。",
            "- 拼音后备仅用于没有自然形码的字；有部件的字仍按音首 + 形码输入。",
            "- 拼音后备可能把 `u` 写进词典码；下一轮需验证“字面 `u` 优先、通配解释其次”的排序。",
            "- 本报告没有使用上下文语言模型，也没有展开多音字别名。",
            "",
            "完整指标见 `summary.json`，逐字结果见 `characters.tsv`。",
            "",
        ]
    )
    return "\n".join(lines)


def write_markdown_summary(path: Path, payload: Mapping[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(render_markdown_summary(payload), encoding="utf-8")
