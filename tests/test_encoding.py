import unittest

from wiretype.encoding import (
    COMPONENT_NORMALIZATIONS,
    EncodingEngine,
    pinyin_initial,
    pinyin_spelling,
    query_match_cost,
    query_matches,
)


RECORDS = {
    "想": {"pinyin": ["xiǎng"], "radical": "心", "decomposition": "⿱相心"},
    "相": {"pinyin": ["xiāng"], "radical": "目", "decomposition": "⿰木目"},
    "心": {"pinyin": ["xīn"], "radical": "心", "decomposition": "？"},
    "木": {"pinyin": ["mù"], "radical": "木", "decomposition": "⿻十八"},
    "目": {"pinyin": ["mù"], "radical": "目", "decomposition": "⿴口二"},
    "有": {"pinyin": ["yǒu"], "radical": "月", "decomposition": "⿸？月"},
    "月": {"pinyin": ["yuè"], "radical": "月", "decomposition": "⿵冂二"},
}


class EncodingTest(unittest.TestCase):
    def setUp(self) -> None:
        self.engine = EncodingEngine(RECORDS)

    def test_removes_tone_marks(self) -> None:
        self.assertEqual(pinyin_initial("xiǎng"), "x")
        self.assertEqual(pinyin_spelling("nǚ"), "nv")

    def test_three_decomposition_strategies(self) -> None:
        self.assertEqual(self.engine.shallow_components("想"), ("相", "心"))
        self.assertEqual(self.engine.terminal_components("想"), ("木", "目", "心"))
        self.assertEqual(
            self.engine.progressive_components("想"),
            ("相", "心", "木", "目"),
        )

    def test_codes(self) -> None:
        self.assertEqual(self.engine.code("想", "shallow"), "xxx")
        self.assertEqual(self.engine.code("想", "terminal"), "xmmx")
        self.assertEqual(self.engine.code("想", "progressive"), "xxxmm")
        self.assertEqual(self.engine.code("想", "progressive", max_shape=2), "xxx")

    def test_unknown_component_uses_v(self) -> None:
        self.assertEqual(self.engine.code("有", "shallow"), "yvy")

    def test_bamboo_top_is_an_explainable_component(self) -> None:
        self.assertEqual(COMPONENT_NORMALIZATIONS["⺮"], ("竹", "竹", "竹字头"))

    def test_u_is_single_position_wildcard(self) -> None:
        self.assertTrue(query_matches("ury", "mry"))
        self.assertTrue(query_matches("muy", "mry"))
        self.assertFalse(query_matches("uy", "mry"))
        self.assertEqual(query_match_cost("yue", "yue"), 0)
        self.assertEqual(query_match_cost("yue", "yie"), 1)


if __name__ == "__main__":
    unittest.main()
