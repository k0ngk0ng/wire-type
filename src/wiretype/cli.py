from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .data_sources import (
    JIEBA_SOURCE,
    MAKE_ME_A_HANZI_SOURCE,
    fetch_source,
    load_character_frequencies,
    load_hanzi_dictionary,
    source_manifest,
)
from .encoding import EncodingEngine
from .evaluation import (
    build_entries,
    run_evaluation,
    write_characters_tsv,
    write_markdown_summary,
    write_summary_json,
)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Generate and evaluate WireType single-character codes."
    )
    parser.add_argument("--limit", type=int, default=500)
    parser.add_argument("--cache-dir", type=Path, default=Path(".cache/wiretype"))
    parser.add_argument(
        "--output-dir", type=Path, default=Path("reports/characters-500")
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.limit <= 0:
        raise SystemExit("--limit must be positive")

    print("Fetching pinned research data...")
    frequency_path = fetch_source(JIEBA_SOURCE, args.cache_dir)
    dictionary_path = fetch_source(MAKE_ME_A_HANZI_SOURCE, args.cache_dir)

    print("Loading frequency, pinyin, and IDS decomposition data...")
    frequencies = load_character_frequencies(frequency_path)
    records = load_hanzi_dictionary(dictionary_path)
    engine = EncodingEngine(records)

    print(f"Building the top {args.limit} usable character entries...")
    entries, selection = build_entries(frequencies, records, engine, args.limit)
    schemes, all_codes = run_evaluation(entries, engine)

    payload = {
        "experiment": "single-character-frequency-baseline",
        "limit": args.limit,
        "selection": selection,
        "sources": [
            {
                "name": source.name,
                "commit": source.commit,
                "sha256": source.sha256,
                "license": source.license_name,
                "url": source.url,
            }
            for source in source_manifest()
        ],
        "schemes": schemes,
    }

    args.output_dir.mkdir(parents=True, exist_ok=True)
    write_summary_json(args.output_dir / "summary.json", payload)
    write_markdown_summary(args.output_dir / "summary.md", payload)
    write_characters_tsv(args.output_dir / "characters.tsv", entries, all_codes)

    print(f"Wrote {args.output_dir / 'summary.md'}")
    print(f"Wrote {args.output_dir / 'summary.json'}")
    print(f"Wrote {args.output_dir / 'characters.tsv'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

