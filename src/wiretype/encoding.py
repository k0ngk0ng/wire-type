from __future__ import annotations

import re
import unicodedata
from collections import deque
from typing import Any, Mapping

from .ids import IDSParseError, ids_leaves


UNKNOWN_GLYPHS = {"？", "?", "No glyph available"}
SCHEME_VERSION = "wiretype-v1"

# This is deliberately a small, explainable normalization table rather than a
# keyboard-root inventory. Entries without a stable name are omitted.
COMPONENT_NORMALIZATIONS: dict[str, tuple[str, str, str]] = {
    "亻": ("人", "人", "单人旁"),
    "氵": ("水", "水", "三点水"),
    "忄": ("心", "心", "竖心旁"),
    "扌": ("手", "手", "提手旁"),
    "讠": ("言", "言", "言字旁"),
    "刂": ("刀", "刀", "立刀旁"),
    "犭": ("犬", "犬", "反犬旁"),
    "礻": ("示", "示", "示字旁"),
    "衤": ("衣", "衣", "衣字旁"),
    "饣": ("食", "食", "食字旁"),
    "钅": ("金", "金", "金字旁"),
    "纟": ("丝", "丝", "绞丝旁"),
    "艹": ("草", "草", "草字头"),
    "⺊": ("卜", "卜", "卜字头"),
    "⺼": ("肉", "肉", "肉月旁"),
    "⺍": ("小", "小", "小字头"),
    "⺌": ("小", "小", "小字头"),
    "⺈": ("刀", "刀", "刀字头"),
    "⺮": ("竹", "竹", "竹字头"),
}


def pinyin_spelling(pinyin: str | None) -> str:
    if not pinyin:
        return ""
    lowered = pinyin.lower().replace("u:", "v")
    for source in "üǖǘǚǜ":
        lowered = lowered.replace(source, "v")
    normalized = unicodedata.normalize("NFD", lowered)
    without_tones = "".join(
        character
        for character in normalized
        if unicodedata.category(character) != "Mn"
    )
    return "".join(re.findall(r"[a-z]", without_tones))


def pinyin_initial(pinyin: str | None) -> str | None:
    spelling = pinyin_spelling(pinyin)
    return spelling[0] if spelling else None


def primary_pinyin(record: Mapping[str, Any] | None) -> str | None:
    if not record:
        return None
    values = record.get("pinyin")
    if isinstance(values, list) and values:
        return str(values[0])
    if isinstance(values, str) and values.strip():
        return values.split(",", 1)[0].strip()
    return None


def query_match_cost(query: str, code: str) -> int | None:
    """Return wildcard count, preferring a literal ``u`` match over expansion."""
    if len(query) > len(code):
        return None
    wildcard_count = 0
    for expected, actual in zip(query, code):
        if expected == actual:
            continue
        if expected == "u":
            wildcard_count += 1
            continue
        return None
    return wildcard_count


def query_matches(query: str, code: str) -> bool:
    return query_match_cost(query, code) is not None


class EncodingEngine:
    def __init__(self, records: Mapping[str, Mapping[str, Any]]) -> None:
        self.records = records

    def character_initial(self, character: str) -> str | None:
        return pinyin_initial(primary_pinyin(self.records.get(character)))

    def component_code(self, component: str) -> str:
        if component in UNKNOWN_GLYPHS or component.startswith("&"):
            return "v"
        initial = self.character_initial(component)
        return initial or "v"

    def readable_component_code(self, component: str) -> str | None:
        """Return an explainable component code, or skip an opaque component."""
        if component in UNKNOWN_GLYPHS or component.startswith("&"):
            return None
        normalized = COMPONENT_NORMALIZATIONS.get(component, (component, "", ""))[0]
        return self.character_initial(normalized)

    def _raw_components(
        self,
        character: str,
        *,
        allow_self_radical: bool = False,
    ) -> tuple[str, ...]:
        record = self.records.get(character)
        if not record:
            return ()
        if not allow_self_radical and record.get("radical") == character:
            return ()
        decomposition = record.get("decomposition")
        if not isinstance(decomposition, str) or not decomposition:
            return ()
        if decomposition[0] in UNKNOWN_GLYPHS:
            return ()
        try:
            components = ids_leaves(decomposition)
        except IDSParseError:
            return ()
        if components == (character,):
            return ()
        return components

    def shallow_components(self, character: str) -> tuple[str, ...]:
        """Visible IDS leaves, without recursively decomposing each component."""
        return self._raw_components(character)

    def self_visual_fallback_components(self, character: str) -> tuple[str, ...]:
        """Use the character's own IDS even when it is itself a radical."""
        if self.progressive_components(character):
            return ()
        return self._raw_components(character, allow_self_radical=True)

    def terminal_components(
        self,
        character: str,
        *,
        max_depth: int = 8,
    ) -> tuple[str, ...]:
        result: list[str] = []

        def visit(component: str, path: tuple[str, ...], depth: int) -> None:
            if depth >= max_depth or component in path:
                result.append(component)
                return
            children = self._raw_components(component)
            if not children:
                result.append(component)
                return
            for child in children:
                visit(child, path + (component,), depth + 1)

        for component in self.shallow_components(character):
            visit(component, (character,), 0)
        return tuple(result)

    def progressive_components(
        self,
        character: str,
        *,
        max_depth: int = 8,
        max_components: int = 32,
    ) -> tuple[str, ...]:
        first_layer = self.shallow_components(character)
        result = list(first_layer)
        queue: deque[tuple[str, tuple[str, ...], int]] = deque(
            (component, (character,), 0) for component in first_layer
        )

        while queue and len(result) < max_components:
            component, path, depth = queue.popleft()
            if depth >= max_depth or component in path:
                continue
            children = self._raw_components(component)
            if not children:
                continue
            remaining = max_components - len(result)
            appended = children[:remaining]
            result.extend(appended)
            for child in appended:
                queue.append((child, path + (component,), depth + 1))

        return tuple(result)

    def encode_components(
        self,
        initial: str,
        components: tuple[str, ...],
        *,
        max_shape: int | None = None,
    ) -> str:
        selected = components if max_shape is None else components[:max_shape]
        return initial + "".join(self.component_code(component) for component in selected)

    def code(
        self,
        character: str,
        strategy: str,
        *,
        max_shape: int | None = None,
    ) -> str | None:
        initial = self.character_initial(character)
        if not initial:
            return None
        if strategy == "sound":
            components: tuple[str, ...] = ()
        elif strategy == "shallow":
            components = self.shallow_components(character)
        elif strategy == "terminal":
            components = self.terminal_components(character)
        elif strategy == "progressive":
            components = self.progressive_components(character)
        else:
            raise ValueError(f"Unknown strategy: {strategy}")
        return self.encode_components(initial, components, max_shape=max_shape)
