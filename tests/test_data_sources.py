import tempfile
import unittest
from pathlib import Path

from wiretype.data_sources import (
    load_character_code_variants,
    load_character_frequencies,
    load_jieba_lexicon,
    load_manual_phrase_pronunciations,
    load_opencc_character_mappings,
    load_phrase_pronunciations,
)


class DataSourcesTest(unittest.TestCase):
    def test_loads_cjk_single_characters_and_phrases(self) -> None:
        content = "\n".join(
            (
                "中国 100 ns",
                "中 80 n",
                "输入法 20 n",
                "A股 10 n",
                "坏频率 nope n",
            )
        )
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "dict.txt"
            path.write_text(content, encoding="utf-8")

            lexicon = load_jieba_lexicon(path)
            self.assertEqual(
                [(entry.word, entry.frequency) for entry in lexicon],
                [("中国", 100), ("中", 80), ("输入法", 20)],
            )
            self.assertEqual(lexicon[0].part_of_speech, "ns")
            self.assertEqual(load_character_frequencies(path), [("中", 80)])

    def test_loads_phrase_pronunciations_and_aliases(self) -> None:
        content = "\n".join(
            (
                "# comment",
                "银行: yín háng",
                "朝阳: zhāo yáng # morning sun",
                "朝阳: cháo yáng",
                "长度错: cháng dù",
                "A股: A gǔ",
            )
        )
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "pinyin.txt"
            path.write_text(content, encoding="utf-8")
            rows = load_phrase_pronunciations(path)
            self.assertEqual(
                [(row.word, row.syllables) for row in rows],
                [
                    ("银行", ("yín", "háng")),
                    ("朝阳", ("zhāo", "yáng")),
                    ("朝阳", ("cháo", "yáng")),
                ],
            )

    def test_loads_manual_overrides_and_character_variants(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            manual_path = Path(directory) / "manual.tsv"
            manual_path.write_text(
                "# word\tis_primary\tsyllables\tnote\n"
                "朝阳\t1\tzhao1 yang2\tmorning sun\n"
                "朝阳\t0\tchao2 yang2\tplace name\n",
                encoding="utf-8",
            )
            rows = load_manual_phrase_pronunciations(manual_path)
            self.assertEqual(len(rows), 2)
            self.assertTrue(rows[0].is_primary)
            self.assertEqual(rows[1].syllables, ("chao2", "yang2"))

            variant_path = Path(directory) / "variants.tsv"
            variant_path.write_text(
                "想\t木 目 心\tdirect decomposition\n",
                encoding="utf-8",
            )
            variants = load_character_code_variants(variant_path)
            self.assertEqual(variants[0].components, ("木", "目", "心"))

    def test_loads_opencc_character_mappings(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "STCharacters.txt"
            path.write_text(
                "# comment\n发\t發 髮\n后\t後\n",
                encoding="utf-8",
            )
            rows = load_opencc_character_mappings(
                path,
                "simplified-to-traditional",
            )
            self.assertEqual(
                [
                    (row.source_character, row.target_character, row.target_index)
                    for row in rows
                ],
                [("发", "發", 0), ("发", "髮", 1), ("后", "後", 0)],
            )


if __name__ == "__main__":
    unittest.main()
