from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .character_audit import write_audit


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description="Generate the WireType high-frequency character audit checklist."
    )
    parser.add_argument(
        "--database", type=Path, default=Path("data/wiretype-v4.sqlite3")
    )
    parser.add_argument(
        "--output-dir", type=Path, default=Path("reports/character-audit-v1")
    )
    parser.add_argument("--limit", type=int, default=3_500)
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    stats = write_audit(args.database, args.output_dir, args.limit)
    print(f"rows={stats['row_count']}")
    print(f"output={args.output_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
