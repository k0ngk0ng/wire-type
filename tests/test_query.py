import unittest

from wiretype.query import QueryCandidate, QueryIndex


def candidate(
    stable_id: int,
    text: str,
    code: str,
    *,
    initials_length: int = 1,
    frequency: int = 1,
    tier: str = "single",
    script_class: str = "common",
    is_primary: bool = True,
    match_cost: int = 0,
) -> QueryCandidate:
    return QueryCandidate(
        stable_id=stable_id,
        text=text,
        code=code,
        initials_length=initials_length,
        kind="character" if initials_length == 1 else "phrase",
        frequency=frequency,
        tier=tier,
        script_class=script_class,
        source="test",
        is_primary=is_primary,
        match_cost=match_cost,
        explanation="test candidate",
    )


class QueryIndexTest(unittest.TestCase):
    def test_literal_u_precedes_wildcard_expansion(self) -> None:
        index = QueryIndex(
            [
                candidate(0, "月", "yue", frequency=10),
                candidate(1, "亚", "yae", frequency=100),
            ]
        )
        results = index.query("yu")
        self.assertEqual([result.candidate.text for result in results], ["月", "亚"])
        self.assertEqual([result.wildcard_cost for result in results], [0, 1])

    def test_u_matches_exactly_one_position(self) -> None:
        index = QueryIndex([candidate(0, "明", "mry")])
        self.assertEqual(index.query("ury")[0].candidate.text, "明")
        self.assertEqual(index.query("uy"), [])

    def test_phrase_completed_initials_precede_character_shape(self) -> None:
        index = QueryIndex(
            [
                candidate(0, "想", "xxx", frequency=100),
                candidate(
                    1,
                    "休息",
                    "xxrz",
                    initials_length=2,
                    frequency=100,
                    tier="core",
                ),
            ]
        )
        self.assertEqual(index.query("xx")[0].candidate.text, "休息")

    def test_filters_script_and_non_core_tiers(self) -> None:
        index = QueryIndex(
            [
                candidate(0, "发", "fy", script_class="simplified"),
                candidate(1, "發", "fy", script_class="traditional"),
                candidate(
                    2,
                    "发明家",
                    "fmj",
                    initials_length=3,
                    tier="proper-name",
                ),
            ]
        )
        self.assertEqual(
            [result.candidate.text for result in index.query("f")],
            ["发"],
        )
        self.assertEqual(
            [
                result.candidate.text
                for result in index.query("f", script_mode="traditional")
            ],
            ["發"],
        )
        self.assertIn(
            "发明家",
            [
                result.candidate.text
                for result in index.query("f", include_proper_names=True)
            ],
        )


if __name__ == "__main__":
    unittest.main()
