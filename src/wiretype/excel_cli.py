from __future__ import annotations

import argparse
from pathlib import Path
from typing import Sequence

from .excel_export import export_excel


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Export WireType SQLite data to Excel.")
    parser.add_argument(
        "--database", type=Path, default=Path("data/wiretype-v4.sqlite3")
    )
    parser.add_argument(
        "--output", type=Path, default=Path("reports/wiretype-codebook.xlsx")
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    print(f"Exporting {args.database} to {args.output}...")
    counts = export_excel(args.database, args.output)
    print(f"Wrote {args.output}")
    print(
        "Rows: "
        f"characters={counts['characters']}, "
        f"lexicon={counts['lexicon']}, "
        f"phrases={counts['phrases']}, "
        f"phrase_codes={counts['phrase_codes']}, "
        f"character_variants={counts['character_variants']}, "
        f"script_variants={counts['script_variants']}, "
        f"failures={counts['failures']}, "
        f"stats={counts['stats']}, "
        f"focus_collisions={counts['focus_collisions']}, "
        f"collisions={counts['collisions']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
