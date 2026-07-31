from __future__ import annotations

import bisect
import sqlite3
import string
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Iterator, Literal, Sequence

from .encoding import query_match_cost


ScriptMode = Literal["simplified", "traditional", "all"]

TIER_RANK = {
    "single": 0,
    "core": 0,
    "proper-name": 2,
    "extended": 3,
}


@dataclass(frozen=True)
class QueryCandidate:
    stable_id: int
    text: str
    code: str
    initials_length: int
    kind: str
    frequency: int
    tier: str
    script_class: str
    source: str
    is_primary: bool
    match_cost: int
    explanation: str


@dataclass(frozen=True)
class QueryResult:
    candidate: QueryCandidate
    wildcard_cost: int
    remaining_code_length: int
    segment_rank: int
    rank_key: tuple[int | str, ...]


def _prefix_end(prefix: str) -> str:
    return prefix + "\uffff"


def _concrete_prefixes(query: str) -> Iterator[tuple[str, int]]:
    states = [("", 0)]
    for character in query:
        if character != "u":
            states = [(prefix + character, cost) for prefix, cost in states]
            continue
        expanded = []
        for prefix, cost in states:
            expanded.append((prefix + "u", cost))
            expanded.extend(
                (prefix + letter, cost + 1)
                for letter in string.ascii_lowercase
                if letter != "u"
            )
        states = expanded
    yield from states


def _allows_script(script_class: str, mode: ScriptMode) -> bool:
    if mode == "all":
        return True
    if mode == "simplified":
        return script_class in {"common", "simplified", "ambiguous"}
    return script_class in {"common", "traditional", "ambiguous"}


def _segment_rank(query_length: int, initials_length: int) -> int:
    if query_length == initials_length:
        return 0
    if query_length > initials_length:
        return 1
    return 2


def _segment_frequency_multiplier(segment_rank: int) -> float:
    if segment_rank == 0:
        return 1.15
    if segment_rank == 1:
        return 1.0
    return 0.85


class QueryIndex:
    def __init__(self, candidates: Sequence[QueryCandidate]) -> None:
        ordered = sorted(
            candidates,
            key=lambda candidate: (candidate.code, candidate.stable_id),
        )
        self.candidates = tuple(ordered)
        self.codes = tuple(candidate.code for candidate in ordered)

    @classmethod
    def from_sqlite(cls, database_path: Path) -> "QueryIndex":
        connection = sqlite3.connect(
            f"file:{database_path.resolve()}?mode=ro",
            uri=True,
        )
        connection.row_factory = sqlite3.Row
        candidates: list[QueryCandidate] = []
        stable_id = 0
        try:
            for row in connection.execute(
                """
                SELECT v.character AS text, v.code, v.initial,
                       v.variant_kind, v.source, v.is_primary,
                       v.match_cost, v.explanation,
                       c.frequency, c.script_class
                FROM character_code_variants AS v
                JOIN characters AS c ON c.character = v.character
                WHERE v.is_default = 1
                ORDER BY c.unicode_codepoint, v.variant_index
                """
            ):
                candidates.append(
                    QueryCandidate(
                        stable_id=stable_id,
                        text=row["text"],
                        code=row["code"],
                        initials_length=1,
                        kind="character",
                        frequency=row["frequency"] or 1,
                        tier="single",
                        script_class=row["script_class"],
                        source=row["source"],
                        is_primary=bool(row["is_primary"]),
                        match_cost=row["match_cost"],
                        explanation=row["explanation"],
                    )
                )
                stable_id += 1

            for row in connection.execute(
                """
                SELECT x.word AS text, x.code, x.initials,
                       x.is_primary, x.match_cost,
                       p.source, p.note,
                       l.frequency, t.tier, s.script_class
                FROM phrase_codes AS x
                JOIN phrase_pronunciations AS p
                  ON p.word = x.word
                 AND p.pronunciation_index = x.pronunciation_index
                JOIN jieba_lexicon AS l ON l.word = x.word
                JOIN lexicon_tiers AS t ON t.word = x.word
                JOIN lexicon_scripts AS s ON s.word = x.word
                ORDER BY l.frequency_rank, x.pronunciation_index
                """
            ):
                candidates.append(
                    QueryCandidate(
                        stable_id=stable_id,
                        text=row["text"],
                        code=row["code"],
                        initials_length=len(row["initials"]),
                        kind="phrase",
                        frequency=row["frequency"],
                        tier=row["tier"],
                        script_class=row["script_class"],
                        source=row["source"],
                        is_primary=bool(row["is_primary"]),
                        match_cost=row["match_cost"],
                        explanation=row["note"],
                    )
                )
                stable_id += 1
        finally:
            connection.close()
        return cls(candidates)

    def _matching_indices(self, query: str) -> Iterable[tuple[int, int]]:
        if query.count("u") > 2:
            for index, code in enumerate(self.codes):
                cost = query_match_cost(query, code)
                if cost is not None:
                    yield index, cost
            return
        for prefix, wildcard_cost in _concrete_prefixes(query):
            start = bisect.bisect_left(self.codes, prefix)
            end = bisect.bisect_right(self.codes, _prefix_end(prefix))
            for index in range(start, end):
                yield index, wildcard_cost

    def query(
        self,
        query: str,
        *,
        limit: int | None = 10,
        script_mode: ScriptMode = "simplified",
        include_extended: bool = False,
        include_proper_names: bool = False,
    ) -> list[QueryResult]:
        normalized = query.lower()
        if not normalized or any(character not in string.ascii_lowercase for character in normalized):
            return []
        best_by_text: dict[str, QueryResult] = {}
        query_length = len(normalized)
        for index, wildcard_cost in self._matching_indices(normalized):
            candidate = self.candidates[index]
            if not _allows_script(candidate.script_class, script_mode):
                continue
            if candidate.tier == "extended" and not include_extended:
                continue
            if candidate.tier == "proper-name" and not include_proper_names:
                continue
            segment_rank = _segment_rank(query_length, candidate.initials_length)
            remaining = len(candidate.code) - query_length
            adjusted_frequency = int(
                candidate.frequency * _segment_frequency_multiplier(segment_rank)
            )
            rank_key: tuple[int | str, ...] = (
                wildcard_cost,
                candidate.match_cost,
                TIER_RANK[candidate.tier],
                -adjusted_frequency,
                segment_rank,
                remaining,
                candidate.stable_id,
                candidate.code,
            )
            result = QueryResult(
                candidate=candidate,
                wildcard_cost=wildcard_cost,
                remaining_code_length=remaining,
                segment_rank=segment_rank,
                rank_key=rank_key,
            )
            current = best_by_text.get(candidate.text)
            if current is None or result.rank_key < current.rank_key:
                best_by_text[candidate.text] = result

        ordered = sorted(best_by_text.values(), key=lambda result: result.rank_key)
        return ordered if limit is None else ordered[:limit]
