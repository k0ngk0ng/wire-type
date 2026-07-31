from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .golden import build_golden, validate_golden, write_golden


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Generate or validate WireType golden data.")
    parser.add_argument(
        "--database",
        type=Path,
        default=Path("data/wiretype-v4.sqlite3"),
    )
    parser.add_argument(
        "--golden",
        type=Path,
        default=Path("tests/golden/wiretype-v1.json"),
    )
    parser.add_argument("--check", action="store_true")
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    if args.check:
        validate_golden(args.database, args.golden)
        print(f"Golden corpus matches {args.database}")
    else:
        write_golden(args.golden, build_golden(args.database))
        print(f"Wrote {args.golden}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
