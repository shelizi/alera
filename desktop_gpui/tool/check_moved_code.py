"""Prove that a commit only moves Rust code between files.

Splits every changed Rust file below `desktop_gpui/src` into its items (functions,
methods, types, constants, attached comments and attributes) and compares the
two sides item by item. An item may change its file, its indentation and its
visibility. Everything else, down to a single comment or string, is a failure.
`use` lines, `mod` lines and `//!` headers may change, and are listed for review.

    python desktop_gpui/tool/check_moved_code.py                  # HEAD against the working tree
    python desktop_gpui/tool/check_moved_code.py --base A --head B
    python desktop_gpui/tool/check_moved_code.py --expect desktop_gpui/README.md

`--expect` names a file that is meant to change in another way. It is left out
of the comparison and named in the result, so review it by hand.

This does not replace a build: it cannot see a missing import, a name that means
something else in the new file, or a method that is not visible enough.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

SOURCE_ROOT = "desktop_gpui/src/"

TOKEN = re.compile(
    r"""
      (?P<space>\s+)
    | (?P<doc>//!.*)
    | (?P<comment>//.*)
    | (?P<block>/\*)
    | (?P<raw>(?:b|c)?r(?P<hashes>\#*)"(?:.|\n)*?"(?P=hashes))
    | (?P<string>(?:b|c)?"(?:\\(?:.|\n)|[^"\\])*")
    | (?P<char>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^\\'\n])')
    | (?P<lifetime>'[A-Za-z_]\w*)
    | (?P<word>(?:r\#)?[^\W\d]\w*|\d(?:\w|\.(?=\d))*)
    | (?P<symbol>.)
    """,
    re.VERBOSE,
)
OPENING = {"(": ")", "[": "]", "{": "}"}
VISIBILITY_SCOPES = {"crate", "super", "self", "in"}
# Their meaning depends on the file or module they stand in.
PLACE_PATHS = {"super", "self"}
PLACE_MACROS = {
    "include", "include_str", "include_bytes", "file", "line", "column", "module_path",
}


class NotReadable(Exception):
    pass


@dataclass(frozen=True)
class Token:
    kind: str
    text: str
    line: int


@dataclass(frozen=True)
class Item:
    owner: str
    code: tuple[str, ...]
    visibility: tuple[str, ...]
    name: str
    file: str
    line: int
    place_bound: tuple[str, ...]

    @property
    def key(self):
        return (self.owner, self.code)

    def where(self):
        return f"{self.file}:{self.line}"


@dataclass
class Source:
    items: list[Item]
    declarations: list[str]


def tokenize(text: str) -> list[Token]:
    text = text.replace("\r\n", "\n")
    tokens, position, line = [], 0, 1
    while position < len(text):
        match = TOKEN.match(text, position)
        kind, value = match.lastgroup, match.group()
        if kind == "hashes":
            kind = "raw"
        if kind == "block":
            depth, end = 1, position + 2
            while depth:
                step = re.compile(r"/\*|\*/").search(text, end)
                if step is None:
                    raise NotReadable(f"line {line}: comment without an end")
                depth += 1 if step.group() == "/*" else -1
                end = step.end()
            kind, value = "comment", text[position:end]
        if kind == "symbol" and value in "\"'":
            raise NotReadable(f"line {line}: text without an end")
        if kind != "space":
            # Moving code to another depth re-indents comments, never strings.
            shown = re.sub(r"\s*\n\s*", "\n", value.rstrip()) if kind == "comment" else value
            tokens.append(Token(kind, shown, line))
        line += value.count("\n")
        position += len(value)
    return tokens


def closing(tokens: list[Token], start: int) -> int:
    stack = []
    for index in range(start, len(tokens)):
        token = tokens[index]
        if token.kind != "symbol":
            continue
        if token.text in OPENING:
            stack.append(OPENING[token.text])
        elif token.text in ")]}":
            if not stack or stack.pop() != token.text:
                raise NotReadable(f"line {token.line}: unexpected {token.text}")
            if not stack:
                return index
    raise NotReadable(f"line {tokens[start].line}: {tokens[start].text} without an end")


def without_visibility(tokens: list[Token]) -> tuple[list[Token], list[str]]:
    kept, removed, index = [], [], 0
    while index < len(tokens):
        if tokens[index].kind == "word" and tokens[index].text == "pub":
            end = index + 1
            if (
                end + 1 < len(tokens)
                and tokens[end].text == "("
                and tokens[end + 1].text in VISIBILITY_SCOPES
                and tokens[end + 1].kind == "word"
                # `pub (self::Name)` is a tuple field, not a scope.
                and (tokens[end + 1].text == "in" or tokens[end + 2].text == ")")
            ):
                end = closing(tokens, end) + 1
            removed.append("".join(token.text for token in tokens[index:end]))
            index = end
        else:
            kept.append(tokens[index])
            index += 1
    return kept, removed


def signature_end(tokens: list[Token]) -> int:
    index = 0
    while index < len(tokens):
        if tokens[index].text in "([" and tokens[index].kind == "symbol":
            index = closing(tokens, index)
        elif tokens[index].kind == "symbol" and tokens[index].text in "{;":
            return index
        index += 1
    return index


def normalized(tokens: list[Token]) -> tuple[str, ...]:
    """A longer visibility can wrap a signature, which adds a last comma."""
    heads = declaration_words(tokens)
    end = signature_end(tokens) if "fn" in heads else 0
    code = []
    for index, token in enumerate(tokens):
        ends_list = index + 1 < end and tokens[index + 1].text in {")", ">"}
        if index < end and token.text == "," and token.kind == "symbol" and ends_list:
            continue
        code.append(token.text)
    return tuple(code)


def after_attributes(tokens: list[Token], index: int = 0) -> int:
    while index < len(tokens):
        if tokens[index].kind == "comment":
            index += 1
        elif tokens[index].text == "#":
            index += 2 if tokens[index + 1].text == "!" else 1
            index = closing(tokens, index) + 1
        else:
            break
    return index


def declaration_words(tokens: list[Token]) -> list[str]:
    """`pub(super) async fn name(` becomes `["async", "fn", "name"]`."""
    begin = after_attributes(tokens)
    if begin < len(tokens) and tokens[begin].text == "pub":
        begin += 1
        if tokens[begin].text == "(":
            begin = closing(tokens, begin) + 1
    plain = tokens[begin:begin + 8]
    words = []
    for token in plain:
        if token.kind not in {"word", "string"}:
            break
        words.append(token.text)
    return words


def split_items(tokens: list[Token]) -> list[list[Token]]:
    items, start, index = [], 0, 0
    while index < len(tokens):
        begin = after_attributes(tokens, start)
        if begin >= len(tokens):
            break
        index = begin
        words = declaration_words(tokens[begin:begin + 40])
        braces_end = not ({"use", "const", "static", "type", "let"} & set(words[:1]))
        if words[:2] in (["const", "fn"], ["const", "unsafe"], ["const", "async"]):
            braces_end = True
        while index < len(tokens):
            token = tokens[index]
            if token.kind == "symbol" and token.text in OPENING:
                index = closing(tokens, index)
                if token.text == "{" and braces_end:
                    break
            elif token.kind == "symbol" and token.text == ";":
                break
            index += 1
        # `name! { ... };` keeps its own semicolon.
        if index + 1 < len(tokens) and tokens[index].text == "}" and tokens[index + 1].text == ";":
            index += 1
        # A comment behind the item on its last line belongs to it.
        if (
            index + 1 < len(tokens)
            and tokens[index + 1].kind == "comment"
            and tokens[index + 1].line == tokens[index].line
        ):
            index += 1
        items.append(tokens[start:index + 1])
        start = index = index + 1
    if start < len(tokens):
        items.append(tokens[start:])
    return items


def place_bound(tokens: list[Token]) -> tuple[str, ...]:
    found = set()
    for index, token in enumerate(tokens[:-1]):
        if token.kind != "word":
            continue
        following = tokens[index + 1].text
        before = tokens[index - 1].text if index else ""
        if token.text in PLACE_PATHS and following == ":" and tokens[index + 2].text == ":":
            found.add(token.text + "::")
        elif token.text in PLACE_MACROS and following == "!" and before != ":":
            found.add(token.text + "!")
    return tuple(sorted(found))


def read_source(text: str, file: str) -> Source:
    source = Source([], [])

    def add(tokens: list[Token], owner: str):
        words = declaration_words(tokens)
        code, visibility = without_visibility(tokens)
        if words[:1] == ["use"] or (words[:1] == ["mod"] and tokens[-1].text == ";"):
            begin = after_attributes(tokens)
            comments = [token.text for token in tokens[:begin] if token.kind == "comment"]
            for comment in comments:
                source.items.append(
                    Item(owner, (comment,), (), "comment above use or mod", file, tokens[0].line, ())
                )
            rest = [token for token in tokens if token.kind != "comment"]
            shown = " ".join(token.text for token in rest)
            source.declarations.append(re.sub(r" ?(: :|[;,(){}\[\]]) ?", lambda m: m[1].replace(" ", ""), shown))
            return
        begin = min(after_attributes(tokens), len(tokens) - 1)
        name = " ".join(words) or " ".join(token.text for token in tokens[begin:begin + 6])
        source.items.append(
            Item(
                owner, normalized(code), tuple(visibility), name, file,
                tokens[begin].line, place_bound(tokens),
            )
        )

    tokens = tokenize(text)
    source.declarations.extend(token.text for token in tokens if token.kind == "doc")
    tokens = [token for token in tokens if token.kind != "doc"]
    for tokens in split_items(tokens):
        words = declaration_words(tokens)
        if words[:1] == ["impl"] or words[:2] == ["unsafe", "impl"]:
            body = next(
                (i for i in range(after_attributes(tokens), len(tokens)) if tokens[i].text == "{"), None
            )
            if body is not None:
                last = closing(tokens, body)
                begin = after_attributes(tokens)
                # Comments above an `impl` are code of their own: the block may be split.
                for comment in tokens[:begin]:
                    if comment.kind == "comment":
                        source.items.append(
                            Item("", (comment.text,), (), "comment above impl", file, comment.line, ())
                        )
                header = [token for token in tokens[:body] if token.kind != "comment"]
                owner = " ".join(token.text for token in header)
                # Moving the methods of a trait one by one is not possible.
                if "for" in [token.text for token in header] or last - body == 1:
                    add([token for token in tokens[:begin] if token.kind != "comment"] + tokens[begin:], "")
                    continue
                for member in split_items(tokens[body + 1:last]):
                    add(member, owner)
                for trailing in tokens[last + 1:]:
                    add([trailing], "")
                continue
        add(tokens, "")
    return source


@dataclass
class Result:
    failures: list[str]
    reviews: list[str]
    moved: list[tuple[Item, Item]]
    visibility: int


def compare(before: dict[str, str], after: dict[str, str]) -> Result:
    failures, reviews, moved = [], [], []
    sides = []
    for files in (before, after):
        items, declarations = [], defaultdict(Counter)
        for file, text in sorted(files.items()):
            try:
                source = read_source(text, file)
            except NotReadable as error:
                return Result([f"{file}: cannot be read: {error}"], [], [], 0)
            items.extend(source.items)
            declarations[file].update(source.declarations)
        sides.append((items, declarations))
    (old_items, old_declarations), (new_items, new_declarations) = sides

    old, new = defaultdict(list), defaultdict(list)
    for item in old_items:
        old[item.key].append(item)
    for item in new_items:
        new[item.key].append(item)

    visibility = 0
    missing, added = [], []
    for key in dict.fromkeys([*old, *new]):
        # Pair equal items of one file first, so only real moves are counted.
        left, right = list(old.get(key, [])), list(new.get(key, []))
        pairs = []
        for item in list(left):
            same = next((other for other in right if other.file == item.file), None)
            if same is not None:
                pairs.append((item, same))
                left.remove(item)
                right.remove(same)
        while left and right:
            pair = (left.pop(0), right.pop(0))
            pairs.append(pair)
            moved.append(pair)
            item, target = pair
            if item.place_bound:
                paths = PurePosixPath(item.file).parent != PurePosixPath(target.file).parent
                files = [name for name in item.place_bound if name.startswith("include")]
                note = f"{target.where()}: {item.name} uses {', '.join(item.place_bound)}"
                if files and paths:
                    failures.append(f"{note} and changed its folder")
                else:
                    reviews.append(f"{note}, check that it still means the same")
        visibility += sum(one.visibility != other.visibility for one, other in pairs)
        missing.extend(left)
        added.extend(right)

    for item in missing:
        twin = next((o for o in added if o.name == item.name and o.owner == item.owner), None)
        if twin is None:
            failures.append(f"{item.where()}: {item.name} is gone")
            continue
        added.remove(twin)
        index = next(
            (i for i, (a, b) in enumerate(zip(item.code, twin.code)) if a != b),
            min(len(item.code), len(twin.code)),
        )
        was = " ".join(item.code[max(0, index - 4):index + 5])
        now = " ".join(twin.code[max(0, index - 4):index + 5])
        failures.append(
            f"{item.where()} -> {twin.where()}: {item.name} changed\n      was: {was}\n      now: {now}"
        )
    failures.extend(f"{item.where()}: {item.name} is new" for item in added)

    for file in sorted({*old_declarations, *new_declarations}):
        was, now = old_declarations[file], new_declarations[file]
        reviews.extend(f"{file}: - {line}" for line in (was - now).elements())
        reviews.extend(f"{file}: + {line}" for line in (now - was).elements())
    return Result(failures, reviews, moved, visibility)


def git(*arguments: str) -> bytes:
    return subprocess.run(["git", *arguments], check=True, capture_output=True).stdout


def changed_files(base: str, head: str | None) -> list[str]:
    names = git("diff", "--name-only", "--no-renames", "-z", base, *([head] if head else []))
    if head is None:
        names += git("ls-files", "--others", "--exclude-standard", "-z", "--full-name", ":/")
    return sorted({name for name in names.decode().split("\0") if name})


def read_side(files: list[str], revision: str | None, root: Path) -> dict[str, str]:
    found = {}
    for file in files:
        if revision is None:
            path = root / file
            if path.is_file():
                found[file] = path.read_bytes().decode()
            continue
        shown = subprocess.run(["git", "show", f"{revision}:{file}"], capture_output=True)
        if shown.returncode == 0:
            found[file] = shown.stdout.decode()
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--base", default="HEAD", help="the revision before the move")
    parser.add_argument("--head", help="the revision after the move, the working tree without it")
    parser.add_argument("--expect", action="append", default=[], metavar="FILE",
                        help="a file that may change in another way, from the root of the repository")
    parser.add_argument("--list", action="store_true", help="also print every item that moved")
    options = parser.parse_args()

    root = Path(git("rev-parse", "--show-toplevel").decode().strip())
    # A wrong revision must not look like a file that did not exist.
    for revision in filter(None, [options.base, options.head]):
        git("rev-parse", "--verify", f"{revision}^{{commit}}")
    changed = changed_files(options.base, options.head)
    expected = {name.replace("\\", "/") for name in options.expect}
    rust = [
        name for name in changed
        if name.startswith(SOURCE_ROOT) and name.endswith(".rs") and name not in expected
    ]
    result = compare(read_side(rust, options.base, root), read_side(rust, options.head, root))
    result.failures.extend(
        f"{name}: changed, but it is no code of {SOURCE_ROOT}"
        for name in changed if name not in rust and name not in expected
    )

    directions = Counter((old.file, new.file) for old, new in result.moved)
    for (source, target), count in sorted(directions.items()):
        print(f"moved {count:4}  {source} -> {target}")
    if options.list:
        for old, new in result.moved:
            print(f"  {old.name}: {old.where()} -> {new.where()}")
    for title, lines in (("Review", result.reviews), ("FAILED", result.failures)):
        if lines:
            print(f"\n{title}:")
            print("\n".join(f"  {line}" for line in lines))
    skipped = sorted(expected & set(changed))
    if skipped:
        print("\nNot compared, review by hand:")
        print("\n".join(f"  {name}" for name in skipped))
    print(
        f"\n{len(result.moved)} items moved, {result.visibility} changed only their visibility, "
        f"{len(result.failures)} failures."
    )
    return 1 if result.failures else 0


if __name__ == "__main__":
    sys.exit(main())
