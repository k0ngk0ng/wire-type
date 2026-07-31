import unittest

from wiretype.ids import IDSParseError, ids_leaves


class IDSTest(unittest.TestCase):
    def test_binary_expression(self) -> None:
        self.assertEqual(ids_leaves("⿰日月"), ("日", "月"))

    def test_nested_expression(self) -> None:
        self.assertEqual(ids_leaves("⿱木⿰木木"), ("木", "木", "木"))

    def test_ternary_expression(self) -> None:
        self.assertEqual(ids_leaves("⿲彳角亍"), ("彳", "角", "亍"))

    def test_rejects_incomplete_expression(self) -> None:
        with self.assertRaises(IDSParseError):
            ids_leaves("⿰日")


if __name__ == "__main__":
    unittest.main()

