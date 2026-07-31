import unittest

from wiretype.phrase_analysis import (
    CandidateEntry,
    PhraseEntry,
    build_prefix_groups,
    exact_collision_metrics,
    prefix_candidate_metrics,
    round_robin_phrase_code,
)


class PhraseAnalysisTest(unittest.TestCase):
    def test_round_robin_phrase_code(self) -> None:
        codes = {"休": "xrm", "息": "xzx"}
        self.assertEqual(round_robin_phrase_code("休息", codes), "xxrzmx")
        self.assertEqual(
            round_robin_phrase_code("休息", codes, reverse_within_round=True),
            "xxzrxm",
        )
        self.assertIsNone(round_robin_phrase_code("休缺", codes))

    def test_exact_collision_metrics(self) -> None:
        entries = [
            PhraseEntry("甲乙", 100, 1, "n", 2, "jyaa"),
            PhraseEntry("假意", 10, 2, "n", 2, "jyaa"),
            PhraseEntry("明月", 80, 3, "n", 2, "myry"),
        ]
        metrics = exact_collision_metrics(entries)
        self.assertEqual(metrics["distinct_code_count"], 2)
        self.assertAlmostEqual(metrics["unique_entry_rate"], 1 / 3)
        self.assertAlmostEqual(metrics["ambiguous_entry_rate"], 2 / 3)
        self.assertEqual(metrics["max_group_size"], 2)

    def test_prefix_metrics_include_mixed_candidate_lengths(self) -> None:
        targets = [
            PhraseEntry("甲乙", 100, 1, "n", 2, "jyaa"),
            PhraseEntry("假意", 10, 2, "n", 2, "jybb"),
        ]
        candidates = [
            CandidateEntry("甲乙", 100, 2, "jyaa", "phrase"),
            CandidateEntry("假意", 10, 2, "jybb", "phrase"),
            CandidateEntry("甲乙丙", 200, 3, "jybxx", "phrase"),
            CandidateEntry("旧", 300, 1, "jyzzz", "character"),
        ]
        groups = build_prefix_groups(candidates, (2, 3))
        initials = prefix_candidate_metrics(
            targets,
            groups,
            word_length=2,
            extra_shapes=0,
        )
        self.assertEqual(initials["candidate_p50"], 4)
        self.assertEqual(initials["max_candidates"], 4)
        self.assertEqual(initials["weighted_top5_rate"], 1.0)
        self.assertEqual(initials["weighted_mixed_length_rate"], 1.0)

        one_shape = prefix_candidate_metrics(
            targets,
            groups,
            word_length=2,
            extra_shapes=1,
        )
        self.assertEqual(one_shape["candidate_p50"], 1)
        self.assertEqual(one_shape["candidate_p90"], 2)


if __name__ == "__main__":
    unittest.main()
