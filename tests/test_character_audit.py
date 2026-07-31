import csv
import io
import json
import unittest
from pathlib import Path

from wiretype.character_audit import build_audit, render_markdown, render_tsv


ROOT = Path(__file__).resolve().parents[1]
DATABASE = ROOT / "data" / "wiretype-v4.sqlite3"


class CharacterAuditTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.rows, cls.stats = build_audit(DATABASE)

    def test_checklist_covers_exactly_3500_frequency_ranked_characters(self) -> None:
        self.assertEqual(len(self.rows), 3_500)
        self.assertEqual(
            [row.audit_index for row in self.rows], list(range(1, 3_501))
        )
        self.assertEqual(
            [row.frequency_rank for row in self.rows],
            sorted(row.frequency_rank for row in self.rows),
        )

    def test_every_row_has_an_explicit_engineering_and_participant_state(self) -> None:
        self.assertTrue(
            all(row.priority in {"P0", "P1", "P2", "P3"} for row in self.rows)
        )
        self.assertTrue(all(row.engineering_status for row in self.rows))
        self.assertTrue(all(row.participant_status == "pending" for row in self.rows))
        self.assertGreater(self.stats["priority_counts"].get("P0", 0), 0)

    def test_manual_aliases_and_risk_components_are_visible(self) -> None:
        by_character = {row.character: row for row in self.rows}
        self.assertIn("xmmx", by_character["想"].decomposition_aliases)
        self.assertIn("manual-decomposition-alias", by_character["想"].risk_flags)
        self.assertIn("乛", by_character["了"].components_needing_name_review)
        self.assertIn("component-name-review", by_character["了"].risk_flags)

    def test_rendering_is_complete_and_deterministic(self) -> None:
        tsv = render_tsv(self.rows)
        parsed = list(csv.DictReader(io.StringIO(tsv), delimiter="\t"))
        self.assertEqual(len(parsed), 3_500)
        self.assertEqual(parsed[0]["character"], self.rows[0].character)
        markdown = render_markdown(self.rows, self.stats)
        self.assertIn("自动脚本不得代填真人结果", markdown)
        json.dumps(self.stats, ensure_ascii=False, sort_keys=True)

if __name__ == "__main__":
    unittest.main()
