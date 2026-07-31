from __future__ import annotations

import hashlib
import json
import os
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable


@dataclass(frozen=True)
class SourceSpec:
    name: str
    filename: str
    url: str
    sha256: str
    commit: str
    license_name: str
    distribution_class: str
    distribution_note: str


@dataclass(frozen=True)
class JiebaLexiconEntry:
    word: str
    frequency: int
    part_of_speech: str


@dataclass(frozen=True)
class PhrasePronunciationEntry:
    word: str
    syllables: tuple[str, ...]


@dataclass(frozen=True)
class ManualPhrasePronunciationEntry:
    word: str
    syllables: tuple[str, ...]
    is_primary: bool
    note: str


@dataclass(frozen=True)
class CharacterCodeVariantEntry:
    character: str
    components: tuple[str, ...]
    note: str


@dataclass(frozen=True)
class ScriptMappingEntry:
    source_character: str
    target_character: str
    relation: str
    target_index: int


JIEBA_SOURCE = SourceSpec(
    name="jieba dict.txt",
    filename="jieba-dict-67fa2e3.txt",
    url=(
        "https://raw.githubusercontent.com/fxsjy/jieba/"
        "67fa2e36e72f69d9134b8a1037b83fbb070b9775/jieba/dict.txt"
    ),
    sha256="7197c3211ddd98962b036cdf40324d1ea2bfaa12bd028e68faa70111a88e12a8",
    commit="67fa2e36e72f69d9134b8a1037b83fbb070b9775",
    license_name="MIT",
    distribution_class="product-candidate",
    distribution_note="Redistribution requires preserving the jieba MIT notice.",
)

PHRASE_PINYIN_SOURCE = SourceSpec(
    name="phrase-pinyin-data pinyin.txt",
    filename="phrase-pinyin-data-0.19.0-pinyin.txt",
    url=(
        "https://raw.githubusercontent.com/mozillazg/phrase-pinyin-data/"
        "cee0ed6e6e4898580cafd2bd5e3723e20b214aa0/pinyin.txt"
    ),
    sha256="dcc769607c220b312fea3e71cb63421298b4b891b1f7356a95ab58f2c96fff81",
    commit="cee0ed6e6e4898580cafd2bd5e3723e20b214aa0",
    license_name="MIT; upstream source attributions documented by project",
    distribution_class="legal-review-required",
    distribution_note=(
        "The repository is MIT, but its documented upstream pronunciation "
        "sources require a final transitive attribution review."
    ),
)

MAKE_ME_A_HANZI_SOURCE = SourceSpec(
    name="Make Me a Hanzi dictionary.txt",
    filename="makemeahanzi-dictionary-bddc96d.txt",
    url=(
        "https://raw.githubusercontent.com/skishore/makemeahanzi/"
        "bddc96d41bef78427ed0e034e9f7e31d71fd1b92/dictionary.txt"
    ),
    sha256="744bb05d5b0742e9ee35c37791f94d56a173349b3367569e7ca11e510364d203",
    commit="bddc96d41bef78427ed0e034e9f7e31d71fd1b92",
    license_name="LGPL-3.0-or-later",
    distribution_class="legal-review-required",
    distribution_note=(
        "Generated decomposition data requires LGPL notice, relinking/source "
        "compliance analysis, and final review before product distribution."
    ),
)

OPENCC_ST_CHARACTERS_SOURCE = SourceSpec(
    name="OpenCC STCharacters.txt",
    filename="opencc-1.4.1-STCharacters.txt",
    url=(
        "https://raw.githubusercontent.com/BYVoid/OpenCC/"
        "81223ed87ae53283ef518e2deac34b7971f8a39e/"
        "data/dictionary/STCharacters.txt"
    ),
    sha256="81c27e6364fd164181276197b9215cf95f7f12a050aa207375248a5badf8d6fc",
    commit="81223ed87ae53283ef518e2deac34b7971f8a39e",
    license_name="Apache-2.0",
    distribution_class="product-candidate",
    distribution_note="Redistribution requires the Apache-2.0 license and notices.",
)

OPENCC_TS_CHARACTERS_SOURCE = SourceSpec(
    name="OpenCC TSCharacters.txt",
    filename="opencc-1.4.1-TSCharacters.txt",
    url=(
        "https://raw.githubusercontent.com/BYVoid/OpenCC/"
        "81223ed87ae53283ef518e2deac34b7971f8a39e/"
        "data/dictionary/TSCharacters.txt"
    ),
    sha256="737c21c66f55a419dd6956cb3089476cdefc5a36877452631617696df1e5d925",
    commit="81223ed87ae53283ef518e2deac34b7971f8a39e",
    license_name="Apache-2.0",
    distribution_class="product-candidate",
    distribution_note="Redistribution requires the Apache-2.0 license and notices.",
)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fetch_source(spec: SourceSpec, cache_dir: Path) -> Path:
    cache_dir.mkdir(parents=True, exist_ok=True)
    destination = cache_dir / spec.filename

    if destination.exists() and sha256_file(destination) == spec.sha256:
        return destination

    temporary = destination.with_suffix(destination.suffix + ".part")
    request = urllib.request.Request(
        spec.url,
        headers={"User-Agent": "WireType research prototype/0.1"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            with temporary.open("wb") as target:
                while chunk := response.read(1024 * 1024):
                    target.write(chunk)

        actual = sha256_file(temporary)
        if actual != spec.sha256:
            raise ValueError(
                f"Checksum mismatch for {spec.name}: expected {spec.sha256}, got {actual}"
            )
        os.replace(temporary, destination)
    finally:
        if temporary.exists():
            temporary.unlink()

    return destination


def is_cjk_character(text: str) -> bool:
    if len(text) != 1:
        return False
    codepoint = ord(text)
    return (
        0x3400 <= codepoint <= 0x4DBF
        or 0x4E00 <= codepoint <= 0x9FFF
        or 0xF900 <= codepoint <= 0xFAFF
    )


def is_cjk_text(text: str) -> bool:
    return bool(text) and all(is_cjk_character(character) for character in text)


def load_jieba_lexicon(path: Path) -> list[JiebaLexiconEntry]:
    rows: list[JiebaLexiconEntry] = []
    with path.open(encoding="utf-8") as source:
        for line in source:
            fields = line.rstrip("\n").split()
            if len(fields) < 2:
                continue
            word, raw_frequency = fields[0], fields[1]
            if not is_cjk_text(word):
                continue
            try:
                frequency = int(raw_frequency)
            except ValueError:
                continue
            rows.append(
                JiebaLexiconEntry(
                    word=word,
                    frequency=frequency,
                    part_of_speech=fields[2] if len(fields) >= 3 else "",
                )
            )

    rows.sort(key=lambda item: (-item.frequency, item.word))
    return rows


def load_character_frequencies(path: Path) -> list[tuple[str, int]]:
    return [
        (entry.word, entry.frequency)
        for entry in load_jieba_lexicon(path)
        if len(entry.word) == 1
    ]


def load_phrase_pronunciations(path: Path) -> list[PhrasePronunciationEntry]:
    rows: list[PhrasePronunciationEntry] = []
    with path.open(encoding="utf-8") as source:
        for raw_line in source:
            line = raw_line.split("#", 1)[0].strip()
            if not line or ":" not in line:
                continue
            raw_word, raw_pinyin = line.split(":", 1)
            word = raw_word.strip()
            syllables = tuple(raw_pinyin.strip().split())
            if not is_cjk_text(word) or len(word) != len(syllables):
                continue
            rows.append(PhrasePronunciationEntry(word, syllables))
    return rows


def load_manual_phrase_pronunciations(
    path: Path,
) -> list[ManualPhrasePronunciationEntry]:
    rows: list[ManualPhrasePronunciationEntry] = []
    with path.open(encoding="utf-8") as source:
        for line_number, raw_line in enumerate(source, start=1):
            line = raw_line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) != 4:
                raise ValueError(
                    f"{path}:{line_number}: expected 4 tab-separated fields"
                )
            word, raw_primary, raw_syllables, note = fields
            syllables = tuple(raw_syllables.split())
            if not is_cjk_text(word) or len(word) != len(syllables):
                raise ValueError(
                    f"{path}:{line_number}: word and syllable counts differ"
                )
            if raw_primary not in {"0", "1"}:
                raise ValueError(
                    f"{path}:{line_number}: is_primary must be 0 or 1"
                )
            rows.append(
                ManualPhrasePronunciationEntry(
                    word=word,
                    syllables=syllables,
                    is_primary=raw_primary == "1",
                    note=note,
                )
            )
    return rows


def load_character_code_variants(path: Path) -> list[CharacterCodeVariantEntry]:
    rows: list[CharacterCodeVariantEntry] = []
    with path.open(encoding="utf-8") as source:
        for line_number, raw_line in enumerate(source, start=1):
            line = raw_line.rstrip("\n")
            if not line or line.startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) != 3:
                raise ValueError(
                    f"{path}:{line_number}: expected 3 tab-separated fields"
                )
            character, raw_components, note = fields
            components = tuple(raw_components.split())
            if not is_cjk_character(character) or not components:
                raise ValueError(
                    f"{path}:{line_number}: invalid character or component list"
                )
            rows.append(CharacterCodeVariantEntry(character, components, note))
    return rows


def load_opencc_character_mappings(
    path: Path,
    relation: str,
) -> list[ScriptMappingEntry]:
    rows: list[ScriptMappingEntry] = []
    with path.open(encoding="utf-8") as source:
        for line_number, raw_line in enumerate(source, start=1):
            line = raw_line.split("#", 1)[0].strip()
            if not line:
                continue
            fields = line.split("\t")
            if len(fields) != 2:
                raise ValueError(
                    f"{path}:{line_number}: expected key and mapped values"
                )
            source_character, raw_targets = fields
            if not is_cjk_character(source_character):
                continue
            for target_index, target_character in enumerate(raw_targets.split()):
                if not is_cjk_character(target_character):
                    continue
                rows.append(
                    ScriptMappingEntry(
                        source_character=source_character,
                        target_character=target_character,
                        relation=relation,
                        target_index=target_index,
                    )
                )
    return rows


def _normalize_pinyin(value: Any) -> list[str]:
    if isinstance(value, list):
        return [str(item).strip() for item in value if str(item).strip()]
    if isinstance(value, str):
        return [item.strip() for item in value.split(",") if item.strip()]
    return []


def load_hanzi_dictionary(path: Path) -> dict[str, dict[str, Any]]:
    records: dict[str, dict[str, Any]] = {}
    with path.open(encoding="utf-8") as source:
        for line in source:
            if not line.strip():
                continue
            item = json.loads(line)
            character = item.get("character")
            if not isinstance(character, str) or not character:
                continue
            item["pinyin"] = _normalize_pinyin(item.get("pinyin"))
            records[character] = item
    return records


def source_manifest() -> Iterable[SourceSpec]:
    return (
        JIEBA_SOURCE,
        MAKE_ME_A_HANZI_SOURCE,
        PHRASE_PINYIN_SOURCE,
        OPENCC_ST_CHARACTERS_SOURCE,
        OPENCC_TS_CHARACTERS_SOURCE,
    )
