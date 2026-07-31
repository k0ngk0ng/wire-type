import sqlite3
import tempfile
import unittest
from pathlib import Path

from wiretype.data_sources import (
    JiebaLexiconEntry,
    ManualPhrasePronunciationEntry,
    PhrasePronunciationEntry,
    ScriptMappingEntry,
)
from wiretype.database import build_database


RECORDS = {
    "明": {
        "pinyin": ["míng"],
        "radical": "日",
        "decomposition": "⿰日月",
        "definition": "bright",
    },
    "日": {"pinyin": ["rì"], "radical": "日", "decomposition": "⿴口一"},
    "月": {"pinyin": ["yuè"], "radical": "月", "decomposition": "⿵冂二"},
}


class DatabaseTest(unittest.TestCase):
    def test_builds_queryable_database(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wiretype.sqlite3"
            payload = build_database(
                path,
                RECORDS,
                [("明", 100), ("日", 80), ("月", 60)],
                [
                    JiebaLexiconEntry("明", 100, "a"),
                    JiebaLexiconEntry("明月", 90, "n"),
                    JiebaLexiconEntry("日月", 70, "n"),
                ],
                [
                    PhrasePronunciationEntry("明月", ("míng", "yuè")),
                    PhrasePronunciationEntry("日月", ("rì", "yuè")),
                ],
                [
                    ManualPhrasePronunciationEntry(
                        "明月",
                        ("ming2", "yue4"),
                        True,
                        "test override",
                    )
                ],
            )
            self.assertEqual(payload["encodable_character_count"], 3)
            connection = sqlite3.connect(path)
            try:
                row = connection.execute(
                    "SELECT shallow_code, pinyin_fallback_code "
                    "FROM character_codebook WHERE character = '明'"
                ).fetchone()
                self.assertEqual(row, ("mry", "mry"))
                code_count = connection.execute(
                    "SELECT COUNT(*) FROM codes"
                ).fetchone()[0]
                self.assertGreater(code_count, 3)
                self.assertEqual(
                    connection.execute("PRAGMA user_version").fetchone()[0],
                    4,
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT COUNT(*) FROM jieba_lexicon"
                    ).fetchone()[0],
                    3,
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT word, frequency FROM jieba_phrases "
                        "ORDER BY frequency_rank"
                    ).fetchall(),
                    [("明月", 90), ("日月", 70)],
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT word, initials, pronunciation_source, code, tier "
                        "FROM phrase_codebook ORDER BY frequency_rank"
                    ).fetchall(),
                    [
                        ("明月", "my", "manual-override", "myruye", "core"),
                        ("日月", "ry", "phrase-pinyin-data", "ryiue", "core"),
                    ],
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT readable_fallback_code FROM character_codebook "
                        "WHERE character = '明'"
                    ).fetchone()[0],
                    "mry",
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT script_class FROM characters WHERE character = '明'"
                    ).fetchone()[0],
                    "common",
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT code, variant_kind FROM character_code_variants "
                        "WHERE character = '明'"
                    ).fetchall(),
                    [("mry", "primary")],
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT source_priority, note FROM phrase_pronunciations "
                        "WHERE word = '明月'"
                    ).fetchone(),
                    (0, "test override"),
                )
                self.assertEqual(
                    connection.execute(
                        "SELECT DISTINCT scheme_version FROM phrase_codes"
                    ).fetchall(),
                    [("wiretype-v1",)],
                )
            finally:
                connection.close()

    def test_classifies_simplified_and_traditional_characters(self) -> None:
        records = {
            "后": {"pinyin": ["hòu"], "radical": "口", "decomposition": "⿱一口"},
            "後": {"pinyin": ["hòu"], "radical": "彳", "decomposition": "⿰彳⿱幺夂"},
        }
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wiretype.sqlite3"
            build_database(
                path,
                records,
                [("后", 10), ("後", 5)],
                [
                    JiebaLexiconEntry("后", 10, "n"),
                    JiebaLexiconEntry("後", 5, "n"),
                ],
                script_mapping_rows=[
                    ScriptMappingEntry(
                        "后",
                        "後",
                        "simplified-to-traditional",
                        0,
                    ),
                    ScriptMappingEntry(
                        "後",
                        "后",
                        "traditional-to-simplified",
                        0,
                    ),
                ],
            )
            connection = sqlite3.connect(path)
            try:
                self.assertEqual(
                    connection.execute(
                        "SELECT character, script_class FROM characters "
                        "ORDER BY unicode_codepoint"
                    ).fetchall(),
                    [("后", "simplified"), ("後", "traditional")],
                )
            finally:
                connection.close()

    def test_layers_person_and_low_frequency_place_names_without_hiding_common_places(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wiretype.sqlite3"
            build_database(
                path,
                RECORDS,
                [("明", 100), ("日", 80), ("月", 60)],
                [
                    JiebaLexiconEntry("明月", 90, "ns"),
                    JiebaLexiconEntry("日月", 2, "ns"),
                    JiebaLexiconEntry("月明", 40, "nrt"),
                ],
            )
            connection = sqlite3.connect(path)
            try:
                self.assertEqual(
                    connection.execute(
                        "SELECT word, tier FROM lexicon_tiers ORDER BY word"
                    ).fetchall(),
                    [("日月", "proper-name"), ("明月", "core"), ("月明", "proper-name")],
                )
            finally:
                connection.close()

    def test_propagates_only_unambiguous_manual_phrase_segments(self) -> None:
        records = {
            "长": {"pinyin": ["zhǎng"]},
            "江": {"pinyin": ["jiāng"]},
            "大": {"pinyin": ["dà"]},
            "桥": {"pinyin": ["qiáo"]},
            "轮": {"pinyin": ["lún"]},
            "船": {"pinyin": ["chuán"]},
            "朝": {"pinyin": ["cháo"]},
            "阳": {"pinyin": ["yáng"]},
            "城": {"pinyin": ["chéng"]},
        }
        lexicon = [
            JiebaLexiconEntry("长江大桥", 100, "ns"),
            JiebaLexiconEntry("长江轮船", 90, "n"),
            JiebaLexiconEntry("朝阳城", 80, "ns"),
            JiebaLexiconEntry("大桥轮船", 70, "n"),
        ]
        imported = [
            PhrasePronunciationEntry(
                "长江轮船",
                ("zhǎng", "jiāng", "lún", "chuán"),
            )
        ]
        manual = [
            ManualPhrasePronunciationEntry(
                "长江",
                ("cháng", "jiāng"),
                True,
                "unambiguous river name",
            ),
            ManualPhrasePronunciationEntry(
                "朝阳",
                ("zhāo", "yáng"),
                True,
                "morning sun",
            ),
            ManualPhrasePronunciationEntry(
                "朝阳",
                ("cháo", "yáng"),
                False,
                "place name",
            ),
            ManualPhrasePronunciationEntry(
                "大桥",
                ("dà", "qiáo"),
                True,
                "same initials as character fallback",
            ),
        ]

        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wiretype.sqlite3"
            payload = build_database(
                path,
                records,
                [
                    (character, len(records) - index)
                    for index, character in enumerate(records)
                ],
                lexicon,
                imported,
                manual,
            )
            connection = sqlite3.connect(path)
            try:
                rows = connection.execute(
                    "SELECT word, initials, pronunciation_source, "
                    "source_priority FROM phrase_codebook "
                    "ORDER BY word"
                ).fetchall()
                self.assertEqual(
                    rows,
                    [
                        ("大桥轮船", "dqlc", "character-fallback", 20),
                        ("朝阳城", "cyc", "character-fallback", 20),
                        ("长江大桥", "cjdq", "manual-segment-fallback", 15),
                        ("长江轮船", "zjlc", "phrase-pinyin-data", 10),
                    ],
                )
                self.assertEqual(payload["manual_segment_phrase_word_count"], 1)
                self.assertEqual(
                    connection.execute(
                        "SELECT note FROM phrase_pronunciations "
                        "WHERE word = '长江大桥'"
                    ).fetchone()[0],
                    "composed from unambiguous manual segments: 长江",
                )
            finally:
                connection.close()


if __name__ == "__main__":
    unittest.main()
