from __future__ import annotations

from dataclasses import dataclass


IDS_ARITY: dict[str, int] = {
    "⿰": 2,
    "⿱": 2,
    "⿲": 3,
    "⿳": 3,
    "⿴": 2,
    "⿵": 2,
    "⿶": 2,
    "⿷": 2,
    "⿸": 2,
    "⿹": 2,
    "⿺": 2,
    "⿻": 2,
    "⿼": 2,
    "⿽": 2,
    "⿾": 1,
    "⿿": 1,
}


@dataclass(frozen=True)
class IDSNode:
    value: str
    children: tuple["IDSNode", ...] = ()

    @property
    def is_leaf(self) -> bool:
        return not self.children


class IDSParseError(ValueError):
    pass


def _is_variation_selector(character: str) -> bool:
    codepoint = ord(character)
    return 0xFE00 <= codepoint <= 0xFE0F or 0xE0100 <= codepoint <= 0xE01EF


def tokenize_ids(expression: str) -> list[str]:
    tokens: list[str] = []
    index = 0
    while index < len(expression):
        character = expression[index]
        if character.isspace():
            index += 1
            continue
        if character == "&":
            end = expression.find(";", index + 1)
            if end == -1:
                raise IDSParseError(f"Unterminated IDS entity in {expression!r}")
            tokens.append(expression[index : end + 1])
            index = end + 1
            continue
        if _is_variation_selector(character):
            if not tokens:
                raise IDSParseError("Variation selector without a preceding token")
            tokens[-1] += character
            index += 1
            continue
        tokens.append(character)
        index += 1
    return tokens


def parse_ids(expression: str) -> IDSNode:
    tokens = tokenize_ids(expression)
    if not tokens:
        raise IDSParseError("Empty IDS expression")

    def parse_at(index: int) -> tuple[IDSNode, int]:
        if index >= len(tokens):
            raise IDSParseError(f"Incomplete IDS expression: {expression!r}")
        token = tokens[index]
        arity = IDS_ARITY.get(token)
        if arity is None:
            return IDSNode(token), index + 1

        children: list[IDSNode] = []
        next_index = index + 1
        for _ in range(arity):
            child, next_index = parse_at(next_index)
            children.append(child)
        return IDSNode(token, tuple(children)), next_index

    root, end = parse_at(0)
    if end != len(tokens):
        trailing = "".join(tokens[end:])
        raise IDSParseError(f"Trailing IDS tokens {trailing!r} in {expression!r}")
    return root


def flatten_leaves(node: IDSNode) -> tuple[str, ...]:
    if node.is_leaf:
        return (node.value,)
    leaves: list[str] = []
    for child in node.children:
        leaves.extend(flatten_leaves(child))
    return tuple(leaves)


def ids_leaves(expression: str) -> tuple[str, ...]:
    return flatten_leaves(parse_ids(expression))

