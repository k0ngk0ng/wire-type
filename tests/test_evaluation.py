import unittest

from wiretype.encoding import EncodingEngine
from wiretype.evaluation import Scheme, build_entries, codes_for_scheme, evaluate_scheme


RECORDS = {
    "明": {"pinyin": ["míng"], "radical": "日", "decomposition": "⿰日月"},
    "妈": {"pinyin": ["mā"], "radical": "女", "decomposition": "⿰女马"},
    "日": {"pinyin": ["rì"], "radical": "日", "decomposition": "⿴口一"},
    "月": {"pinyin": ["yuè"], "radical": "月", "decomposition": "⿵冂二"},
    "女": {"pinyin": ["nǚ"], "radical": "女", "decomposition": "？"},
    "马": {"pinyin": ["mǎ"], "radical": "马", "decomposition": "？"},
}


class EvaluationTest(unittest.TestCase):
    def test_exact_collision_and_prefix_metrics(self) -> None:
        engine = EncodingEngine(RECORDS)
        entries, _ = build_entries(
            [("明", 100), ("妈", 50)], RECORDS, engine, limit=2
        )
        sound_codes = {"明": "m", "妈": "m"}
        sound = evaluate_scheme(entries, sound_codes)
        self.assertEqual(sound["distinct_code_count"], 1)
        self.assertEqual(sound["unique_entry_rate"], 0)
        self.assertEqual(sound["prefix"]["1"]["top1_rate"], 0.5)

        shape_codes = {"明": "mry", "妈": "mnm"}
        shape = evaluate_scheme(entries, shape_codes)
        self.assertEqual(shape["distinct_code_count"], 2)
        self.assertEqual(shape["unique_entry_rate"], 1)
        self.assertEqual(shape["prefix"]["2"]["top1_rate"], 1)

    def test_pinyin_fallback_for_character_without_shape_code(self) -> None:
        records = {
            "女": {"pinyin": ["nǚ"], "radical": "女", "decomposition": "？"},
        }
        engine = EncodingEngine(records)
        entries, _ = build_entries([("女", 100)], records, engine, limit=1)
        codes = codes_for_scheme(
            entries,
            engine,
            Scheme("test", "pinyin-fallback", None, "test"),
        )
        self.assertEqual(codes["女"], "nv")

    def test_readable_fallback_skips_opaque_component(self) -> None:
        records = {
            "有": {"pinyin": ["yǒu"], "radical": "月", "decomposition": "⿸？月"},
            "月": {"pinyin": ["yuè"], "radical": "月", "decomposition": "？"},
            "女": {"pinyin": ["nǚ"], "radical": "女", "decomposition": "？"},
        }
        engine = EncodingEngine(records)
        entries, _ = build_entries(
            [("有", 100), ("女", 90)],
            records,
            engine,
            limit=2,
        )
        codes = codes_for_scheme(
            entries,
            engine,
            Scheme("test", "readable-fallback", None, "test"),
        )
        self.assertEqual(codes["有"], "yy")
        self.assertEqual(codes["女"], "nv")


if __name__ == "__main__":
    unittest.main()
