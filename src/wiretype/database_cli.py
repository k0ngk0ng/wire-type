from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .data_sources import (
    OPENCC_ST_CHARACTERS_SOURCE,
    OPENCC_TS_CHARACTERS_SOURCE,
    JIEBA_SOURCE,
    MAKE_ME_A_HANZI_SOURCE,
    PHRASE_PINYIN_SOURCE,
    fetch_source,
    load_character_code_variants,
    load_hanzi_dictionary,
    load_jieba_lexicon,
    load_manual_phrase_pronunciations,
    load_opencc_character_mappings,
    load_phrase_pronunciations,
)
from .database import build_database, write_database_report


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Build the complete WireType research SQLite database."
    )
    parser.add_argument("--cache-dir", type=Path, default=Path(".cache/wiretype"))
    parser.add_argument(
        "--database", type=Path, default=Path("data/wiretype-v4.sqlite3")
    )
    parser.add_argument(
        "--report-dir", type=Path, default=Path("reports/all-characters-v4")
    )
    parser.add_argument(
        "--manual-phrase-pronunciations",
        type=Path,
        default=Path("data/manual-phrase-pronunciations.tsv"),
    )
    parser.add_argument(
        "--character-code-variants",
        type=Path,
        default=Path("data/character-code-variants.tsv"),
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    print("Loading pinned character data...")
    frequency_path = fetch_source(JIEBA_SOURCE, args.cache_dir)
    dictionary_path = fetch_source(MAKE_ME_A_HANZI_SOURCE, args.cache_dir)
    phrase_pinyin_path = fetch_source(PHRASE_PINYIN_SOURCE, args.cache_dir)
    opencc_st_path = fetch_source(OPENCC_ST_CHARACTERS_SOURCE, args.cache_dir)
    opencc_ts_path = fetch_source(OPENCC_TS_CHARACTERS_SOURCE, args.cache_dir)
    lexicon = load_jieba_lexicon(frequency_path)
    phrase_pronunciations = load_phrase_pronunciations(phrase_pinyin_path)
    manual_phrase_pronunciations = load_manual_phrase_pronunciations(
        args.manual_phrase_pronunciations
    )
    character_code_variants = load_character_code_variants(
        args.character_code_variants
    )
    script_mappings = [
        *load_opencc_character_mappings(
            opencc_st_path,
            "simplified-to-traditional",
        ),
        *load_opencc_character_mappings(
            opencc_ts_path,
            "traditional-to-simplified",
        ),
    ]
    frequencies = [
        (entry.word, entry.frequency)
        for entry in lexicon
        if len(entry.word) == 1
    ]
    records = load_hanzi_dictionary(dictionary_path)

    print(f"Building {args.database}...")
    payload = build_database(
        args.database,
        records,
        frequencies,
        lexicon,
        phrase_pronunciations,
        manual_phrase_pronunciations,
        script_mappings,
        character_code_variants,
    )
    write_database_report(args.report_dir, payload)
    print(f"Wrote {args.database}")
    print(f"Wrote {args.report_dir / 'summary.md'}")
    print(f"Wrote {args.report_dir / 'summary.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
