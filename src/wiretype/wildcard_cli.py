from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .wildcard_analysis import analyze_wildcards, write_wildcard_report


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Analyze WireType u wildcards.")
    parser.add_argument(
        "--database",
        type=Path,
        default=Path("data/wiretype-v4.sqlite3"),
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=Path("reports/wildcard-analysis-v1"),
    )
    parser.add_argument("--sample-size", type=int, default=100)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    print(f"Analyzing wildcards in {args.database}...")
    payload = analyze_wildcards(args.database, sample_size=args.sample_size)
    write_wildcard_report(args.output_dir, payload)
    print(f"Wrote {args.output_dir / 'summary.md'}")
    print(f"Wrote {args.output_dir / 'summary.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
