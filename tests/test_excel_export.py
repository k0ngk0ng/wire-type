import tempfile
import unittest
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

from wiretype.data_sources import JiebaLexiconEntry, PhrasePronunciationEntry
from wiretype.database import build_database
from wiretype.excel_export import export_excel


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


class ExcelExportTest(unittest.TestCase):
    def test_exports_v4_phrase_columns_and_expected_sheets(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            database = root / "wiretype-v4.sqlite3"
            output = root / "wiretype.xlsx"
            second_output = root / "wiretype-second.xlsx"
            build_database(
                database,
                RECORDS,
                [("明", 100), ("日", 80), ("月", 60)],
                [
                    JiebaLexiconEntry("明", 100, "a"),
                    JiebaLexiconEntry("明月", 90, "n"),
                ],
                [PhrasePronunciationEntry("明月", ("míng", "yuè"))],
            )
            counts = export_excel(database, output)
            self.assertEqual(counts["characters"], 3)
            self.assertEqual(counts["lexicon"], 2)
            self.assertEqual(counts["phrase_codes"], 1)

            with zipfile.ZipFile(output) as archive:
                root_element = ET.fromstring(archive.read("xl/workbook.xml"))
            namespace = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
            sheet_names = [
                element.attrib["name"]
                for element in root_element.findall("m:sheets/m:sheet", namespace)
            ]
            self.assertEqual(
                sheet_names,
                [
                    "汉字编码",
                    "jieba词典",
                    "单字编码变体",
                    "部件归一",
                    "简繁映射",
                    "未编码条目",
                    "方案比较",
                    "重点重码",
                    "全部重码组",
                    "说明",
                ],
            )

            export_excel(database, second_output)
            self.assertEqual(output.read_bytes(), second_output.read_bytes())


if __name__ == "__main__":
    unittest.main()
