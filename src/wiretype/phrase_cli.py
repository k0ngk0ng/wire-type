from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .phrase_analysis import analyze_database, write_report


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Evaluate WireType phrase codes from the research SQLite database."
    )
    parser.add_argument(
        "--database",
        type=Path,
        default=Path("data/wiretype-v3.sqlite3"),
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path("reports/phrase-analysis-v3"),
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if not args.database.exists():
        raise SystemExit(f"Database not found: {args.database}")
    print(f"Analyzing phrases in {args.database}...")
    payload = analyze_database(args.database)
    write_report(args.output_dir, payload)
    print(f"Wrote {args.output_dir / 'summary.md'}")
    print(f"Wrote {args.output_dir / 'summary.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
