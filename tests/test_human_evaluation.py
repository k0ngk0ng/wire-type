import csv
import json
import sqlite3
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CORPUS = ROOT / "data" / "human-evaluation-v1.tsv"
DATABASE = ROOT / "data" / "wiretype-v4.sqlite3"


class HumanEvaluationCorpusTest(unittest.TestCase):
    def test_fixed_corpus_matches_sqlite(self) -> None:
        with CORPUS.open(encoding="utf-8", newline="") as source:
            rows = list(csv.DictReader(source, delimiter="\t"))

        characters = [row for row in rows if row["kind"] == "character"]
        phrases = [row for row in rows if row["kind"] == "phrase"]
        self.assertEqual(len(characters), 30)
        self.assertEqual(len(phrases), 30)
        self.assertEqual(len({row["text"] for row in rows}), 60)
        self.assertTrue(all(row["category"] for row in rows))
        self.assertTrue(all(row["explanation"] for row in rows))

        connection = sqlite3.connect(DATABASE)
        try:
            for row in characters:
                actual = connection.execute(
                    "SELECT initial, code, components_json "
                    "FROM character_code_variants "
                    "WHERE character = ? AND is_primary = 1",
                    (row["text"],),
                ).fetchone()
                self.assertIsNotNone(actual, row["text"])
                self.assertEqual(
                    actual,
                    (
                        row["expected_initials"],
                        row["expected_code"],
                        json.dumps(
                            json.loads(row["expected_components_json"]),
                            ensure_ascii=False,
                        ),
                    ),
                    row["text"],
                )
                aliases = [
                    value
                    for (value,) in connection.execute(
                        "SELECT code FROM character_code_variants "
                        "WHERE character = ? AND is_primary = 0 "
                        "AND is_default = 1 ORDER BY code",
                        (row["text"],),
                    )
                ]
                self.assertEqual(
                    aliases,
                    json.loads(row["expected_alias_codes_json"]),
                    row["text"],
                )

            for row in phrases:
                actual = connection.execute(
                    "SELECT initials, code, pronunciation_source, "
                    "character_length FROM phrase_codebook WHERE word = ?",
                    (row["text"],),
                ).fetchone()
                self.assertIsNotNone(actual, row["text"])
                self.assertEqual(
                    actual[:3],
                    (
                        row["expected_initials"],
                        row["expected_code"],
                        row["expected_source"],
                    ),
                    row["text"],
                )
                self.assertIn(actual[3], (2, 3, 4), row["text"])
                aliases = [
                    value
                    for (value,) in connection.execute(
                        "SELECT code FROM phrase_codes "
                        "WHERE word = ? AND is_primary = 0 "
                        "ORDER BY pronunciation_index",
                        (row["text"],),
                    )
                ]
                self.assertEqual(
                    aliases,
                    json.loads(row["expected_alias_codes_json"]),
                    row["text"],
                )
        finally:
            connection.close()


if __name__ == "__main__":
    unittest.main()
