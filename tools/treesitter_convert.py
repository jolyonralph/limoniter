#!/usr/bin/env python3
"""Turns a Tree-sitter grammar's generated `src/parser.c` into the compact table file Limoniter's own
Tree-sitter runtime (src/treesitter/) loads.

    python3 -I tools/treesitter_convert.py path/to/grammar/src/parser.c data/treesitter/NAME.bin

parser.c is generated code in a very regular shape: tables written as C initialisers, and the lexer written as a
`switch` over states using the START_LEXER/ADVANCE/SKIP/ACCEPT_TOKEN macros. Nothing in it is compiled or run:
this reads it as text, works out the tables, and turns each lexer state into a sorted list of character ranges and
the state each leads to, which the Rust lexer looks up with a binary search.

The output is zlib-compressed; the layout is described in src/treesitter/language.rs, which reads it.
"""

import re
import struct
import sys
import zlib

TOKEN_RE = re.compile(
    r"""
    (?P<ws>\s+)
  | (?P<comment>//[^\n]*|/\*.*?\*/)
  | (?P<string>"(?:[^"\\\n]|\\.)*")
  | (?P<char>L?'(?:[^'\\\n]|\\.)+')
  | (?P<number>0[xX][0-9a-fA-F]+[uUlL]*|\d+[uUlL]*)
  | (?P<ident>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<punct>->|<=|>=|==|!=|&&|\|\||<<|>>|[{}\[\]();,=.<>!+\-*/&|:?~%^])
    """,
    re.S | re.X,
)

ESCAPES = {"n": 10, "t": 9, "r": 13, "0": 0, "\\": 92, "'": 39, '"': 34, "a": 7, "b": 8, "f": 12, "v": 11, "?": 63}


def unescape(body):
    """C string or character body (without quotes) to a list of byte/char values."""
    out = []
    i = 0
    while i < len(body):
        c = body[i]
        if c != "\\":
            out.append(ord(c))
            i += 1
            continue
        n = body[i + 1]
        if n == "x":
            j = i + 2
            while j < len(body) and body[j] in "0123456789abcdefABCDEF":
                j += 1
            out.append(int(body[i + 2:j], 16))
            i = j
        elif n == "u" or n == "U":
            width = 4 if n == "u" else 8
            out.append(int(body[i + 2:i + 2 + width], 16))
            i += 2 + width
        elif n in "01234567" and n != "0" or (n == "0" and i + 2 < len(body) and body[i + 2] in "01234567"):
            j = i + 1
            while j < len(body) and j < i + 4 and body[j] in "01234567":
                j += 1
            out.append(int(body[i + 1:j], 8))
            i = j
        else:
            out.append(ESCAPES[n])
            i += 2
    return out


def tokenize(text):
    tokens = []
    pos = 0
    n = len(text)
    while pos < n:
        m = TOKEN_RE.match(text, pos)
        if not m:
            raise SystemExit("can't read parser.c at: %r" % text[pos:pos + 60])
        pos = m.end()
        kind = m.lastgroup
        if kind in ("ws", "comment"):
            continue
        value = m.group(kind)
        if kind == "number":
            value = int(value.rstrip("uUlL"), 0)
        elif kind == "char":
            v = unescape(value[value.index("'") + 1:-1])
            if len(v) != 1:
                # A multi-byte UTF-8 character written literally in the source.
                v = [ord(bytes(v).decode("utf-8"))] if all(x < 256 for x in v) else v
            value = v[0]
            kind = "number"
        elif kind == "string":
            value = bytes(unescape(value[1:-1]))
        tokens.append((kind, value))
    return tokens


class Reader:
    def __init__(self, tokens, constants):
        self.t = tokens
        self.i = 0
        self.c = constants

    def peek(self, k=0):
        j = self.i + k
        return self.t[j] if j < len(self.t) else (None, None)

    def next(self):
        tok = self.t[self.i]
        self.i += 1
        return tok

    def expect(self, value):
        tok = self.next()
        if tok[1] != value:
            raise SystemExit("expected %r, found %r near token %d" % (value, tok, self.i))
        return tok

    def at(self, value):
        return self.peek()[1] == value and self.peek()[0] in ("punct", "ident")

    # Expressions, used both in initialisers and in the lexer's conditions. Returns an AST of tuples:
    # ("num", n), ("id", name), ("call", name, [args]), ("un", op, e), ("bin", op, a, b), ("str", bytes).
    def expr(self):
        return self.binary(0)

    PRECEDENCE = [["||"], ["&&"], ["==", "!="], ["<", "<=", ">", ">="], ["+", "-"], ["*", "/"]]

    def binary(self, level):
        if level == len(self.PRECEDENCE):
            return self.unary()
        left = self.binary(level + 1)
        while self.peek()[0] == "punct" and self.peek()[1] in self.PRECEDENCE[level]:
            op = self.next()[1]
            right = self.binary(level + 1)
            left = ("bin", op, left, right)
        return left

    def unary(self):
        kind, value = self.peek()
        if kind == "punct" and value in ("!", "-", "~"):
            self.next()
            return ("un", value, self.unary())
        if kind == "punct" and value == "(":
            # A cast such as (TSStateId)(-1), or a parenthesised expression.
            if self.peek(1)[0] == "ident" and self.peek(2)[1] == ")" and self.peek(1)[1] in (
                "TSStateId", "TSSymbol", "uint16_t", "uint32_t", "int32_t", "int16_t"):
                self.i += 3
                return self.unary()
            self.next()
            e = self.expr()
            self.expect(")")
            return e
        return self.primary()

    def primary(self):
        kind, value = self.next()
        if kind == "number":
            return ("num", value)
        if kind == "string":
            return ("str", value)
        if kind == "ident":
            if self.at("("):
                self.next()
                args = []
                while not self.at(")"):
                    args.append(self.expr())
                    if self.at(","):
                        self.next()
                self.expect(")")
                return ("call", value, args)
            if self.at("->"):
                # lexer->lookahead
                self.next()
                member = self.next()[1]
                if self.at("("):
                    self.next()
                    while not self.at(")"):
                        self.next()
                    self.next()
                return ("id", "lexer." + member)
            return ("id", value)
        raise SystemExit("unexpected token %r at %d" % ((kind, value), self.i))

    def value(self, e):
        """Evaluates a constant expression from an initialiser."""
        tag = e[0]
        if tag == "num":
            return e[1]
        if tag == "str":
            return e[1]
        if tag == "id":
            name = e[1]
            if name in self.c:
                return self.c[name]
            if name in ("true",):
                return 1
            if name in ("false", "NULL"):
                return 0
            raise SystemExit("unknown name %s" % name)
        if tag == "un":
            v = self.value(e[2])
            return {"-": -v, "!": int(not v), "~": ~v}[e[1]]
        if tag == "bin":
            a, b = self.value(e[2]), self.value(e[3])
            return {"+": a + b, "-": a - b, "*": a * b}[e[1]]
        if tag == "call":
            name, args = e[1], e[2]
            if name in ("ACTIONS", "STATE"):
                return self.value(args[0])
            if name == "SMALL_STATE":
                return self.value(args[0]) - self.c["LARGE_STATE_COUNT"]
            # Parse actions are kept as calls: the caller works them out.
            return ("call", name, [self.value(a) for a in args])
        raise SystemExit("can't evaluate %r" % (e,))

    def initializer(self):
        """A brace list: returns a list of (designator, value) pairs; designator is None, an int or a '.name'."""
        if not self.at("{"):
            return self.value(self.expr())
        self.next()
        items = []
        while not self.at("}"):
            designator = None
            if self.at("["):
                self.next()
                designator = self.value(self.expr())
                self.expect("]")
                self.expect("=")
            elif self.at(".") and self.peek(1)[0] == "ident" and self.peek(2)[1] == "=":
                self.next()
                designator = "." + self.next()[1]
                self.next()
            items.append((designator, self.initializer()))
            if self.at(","):
                self.next()
        self.next()
        return items


def as_array(items, length=None, default=0):
    """A designated-initialiser list as a Python list (later positional items follow the last index)."""
    out = {}
    index = 0
    for designator, value in items:
        if isinstance(designator, int):
            index = designator
        out[index] = value
        index += 1
    size = length if length is not None else (max(out) + 1 if out else 0)
    return [out.get(i, default) for i in range(size)]


def as_struct(items, positional_names):
    out = {}
    index = 0
    for designator, value in items:
        if isinstance(designator, str):
            out[designator[1:]] = value
        else:
            out[positional_names[index]] = value
            index += 1
    return out


def range_and(a, b):
    out = []
    i = j = 0
    while i < len(a) and j < len(b):
        lo = max(a[i][0], b[j][0])
        hi = min(a[i][1], b[j][1])
        if lo <= hi:
            out.append((lo, hi))
        if a[i][1] < b[j][1]:
            i += 1
        else:
            j += 1
    return out


LO, HI = -1, 0x10FFFF
FULL = [(LO, HI)]


def range_not(a):
    out = []
    prev = LO
    for lo, hi in a:
        if lo > prev:
            out.append((prev, lo - 1))
        prev = hi + 1
    if prev <= HI:
        out.append((prev, HI))
    return out


def range_or(a, b):
    merged = sorted(a + b)
    out = []
    for lo, hi in merged:
        if out and lo <= out[-1][1] + 1:
            out[-1] = (out[-1][0], max(out[-1][1], hi))
        else:
            out.append((lo, hi))
    return out


class Lexer:
    """Reads one generated lex function into a list of states."""

    def __init__(self, reader, sets):
        self.r = reader
        self.sets = sets

    def compare(self, op, value, swapped):
        if swapped:
            op = {"<": ">", "<=": ">=", ">": "<", ">=": "<=", "==": "==", "!=": "!="}[op]
        if op == "==":
            return [(value, value)]
        if op == "!=":
            return range_not([(value, value)])
        if op == "<":
            return [(LO, value - 1)] if value - 1 >= LO else []
        if op == "<=":
            return [(LO, value)]
        if op == ">":
            return [(value + 1, HI)] if value + 1 <= HI else []
        if op == ">=":
            return [(value, HI)]
        raise SystemExit("unknown comparison " + op)

    def condition(self, e, eof):
        """At the end of input (eof=True) a bool, with lookahead 0; otherwise the set of lookaheads it holds for."""
        tag = e[0]
        if tag == "id" and e[1] == "eof":
            return True if eof else []
        if tag == "un" and e[1] == "!":
            v = self.condition(e[2], eof)
            return (not v) if eof else range_not(v)
        if tag == "bin" and e[1] in ("&&", "||"):
            a = self.condition(e[2], eof)
            b = self.condition(e[3], eof)
            if eof:
                return (a and b) if e[1] == "&&" else (a or b)
            return range_and(a, b) if e[1] == "&&" else range_or(a, b)
        if tag == "bin":
            left, right = e[2], e[3]
            if left == ("id", "lookahead"):
                value, swapped = self.r.value(right), False
            elif right == ("id", "lookahead"):
                value, swapped = self.r.value(left), True
            else:
                raise SystemExit("can't read condition %r" % (e,))
            ranges = self.compare(e[1], value, swapped)
            if eof:
                return any(lo <= 0 <= hi for lo, hi in ranges)
            return ranges
        if tag == "call" and e[1] == "set_contains":
            name = e[2][0][1]
            ranges = self.sets[name]
            if eof:
                return any(lo <= 0 <= hi for lo, hi in ranges)
            return ranges
        raise SystemExit("can't read condition %r" % (e,))

    def statement(self, state):
        r = self.r
        kind, value = r.peek()
        if value == "if":
            r.next()
            r.expect("(")
            cond = r.expr()
            r.expect(")")
            action = self.action()
            state["moves"].append((cond, action))
            return
        action = self.action()
        state["moves"].append((None, action))

    def action(self):
        r = self.r
        kind, name = r.next()
        if name == "ACCEPT_TOKEN":
            r.expect("(")
            sym = r.value(r.expr())
            r.expect(")")
            r.expect(";")
            return ("accept", sym)
        if name in ("ADVANCE", "SKIP"):
            r.expect("(")
            target = r.value(r.expr())
            r.expect(")")
            r.expect(";")
            return (name.lower(), target)
        if name == "ADVANCE_MAP":
            r.expect("(")
            values = []
            while not r.at(")"):
                values.append(r.value(r.expr()))
                if r.at(","):
                    r.next()
            r.expect(")")
            r.expect(";")
            return ("map", values)
        if name == "END_STATE":
            r.expect("(")
            r.expect(")")
            r.expect(";")
            return ("end",)
        if name == "return":
            r.next()
            r.expect(";")
            return ("end",)
        raise SystemExit("unknown lexer statement %r" % name)

    def read(self):
        """Reads from just after the function's opening brace to its end."""
        r = self.r
        r.expect("START_LEXER")
        r.expect("(")
        r.expect(")")
        r.expect(";")
        # eof = lexer->eof(lexer);
        r.expect("eof")
        r.expect("=")
        r.expr()
        r.expect(";")
        r.expect("switch")
        r.expect("(")
        r.expect("state")
        r.expect(")")
        r.expect("{")
        states = {}
        current = None
        while not r.at("}"):
            if r.at("case"):
                r.next()
                number = r.value(r.expr())
                r.expect(":")
                current = {"moves": []}
                states[number] = current
                continue
            if r.at("default"):
                r.next()
                r.expect(":")
                current = {"moves": []}
                continue
            self.statement(current)
        r.next()
        r.expect("}")
        count = max(states) + 1 if states else 0
        return [self.compile(states.get(i, {"moves": []})) for i in range(count)]

    def compile(self, state):
        accept = None
        eof_action = None
        eof_done = False
        uncovered = FULL
        pieces = []
        for index, (cond, action) in enumerate(state["moves"]):
            if action[0] == "accept":
                if cond is not None or index != 0:
                    raise SystemExit("ACCEPT_TOKEN not at a state's start")
                accept = action[1]
                continue
            if action[0] == "end":
                break
            if action[0] == "map":
                values = action[1]
                if cond is not None:
                    raise SystemExit("conditional ADVANCE_MAP")
                for k in range(0, len(values), 2):
                    ch, target = values[k], values[k + 1]
                    if not eof_done and ch == 0:
                        eof_action, eof_done = ("advance", target), True
                    newly = range_and([(ch, ch)], uncovered)
                    if newly:
                        pieces += [(lo, hi, "advance", target) for lo, hi in newly]
                        uncovered = range_and(uncovered, range_not(newly))
                continue
            kind, target = action
            if cond is None:
                holds_eof, holds = True, FULL
            else:
                holds_eof = self.condition(cond, True)
                holds = self.condition(cond, False)
            if not eof_done and holds_eof:
                eof_action, eof_done = (kind, target), True
            newly = range_and(holds, uncovered)
            if newly:
                pieces += [(lo, hi, kind, target) for lo, hi in newly]
                uncovered = range_and(uncovered, range_not(newly))
        pieces.sort()
        merged = []
        for lo, hi, kind, target in pieces:
            if merged and merged[-1][1] + 1 == lo and merged[-1][2] == kind and merged[-1][3] == target:
                merged[-1] = (merged[-1][0], hi, kind, target)
            else:
                merged.append((lo, hi, kind, target))
        return accept, eof_action, merged


def convert(text):
    constants = {"ts_builtin_sym_end": 0, "ts_builtin_sym_error": 0xFFFF}
    lines = []
    for line in text.split("\n"):
        stripped = line.strip()
        if stripped.startswith("#"):
            m = re.match(r"#define\s+(\w+)\s+(\d+)\s*$", stripped)
            if m:
                constants[m.group(1)] = int(m.group(2))
            lines.append("")
        else:
            lines.append(line)
    tokens = tokenize("\n".join(lines))
    r = Reader(tokens, constants)
    tables = {}
    sets = {}
    lexers = {}
    while r.i < len(tokens):
        kind, value = r.peek()
        if value == "enum":
            r.next()
            r.next()
            r.expect("{")
            index = 0
            while not r.at("}"):
                name = r.next()[1]
                if r.at("="):
                    r.next()
                    index = r.value(r.expr())
                constants[name] = index
                index += 1
                if r.at(","):
                    r.next()
            r.next()
            r.expect(";")
            continue
        if value == "static" and r.peek(1)[1] == "bool" and r.peek(2)[1] in ("ts_lex", "ts_lex_keywords"):
            name = r.peek(2)[1]
            while not r.at("{"):
                r.next()
            r.next()
            lexers[name] = Lexer(r, sets).read()
            continue
        if value == "static" and (r.peek(1)[1] == "const" or r.peek(1)[1] == "TSCharacterRange"):
            # static const TYPE [* const] NAME [dims] = init; (older parsers leave out const on character sets)
            j = r.i
            while r.t[j][1] != "=" and r.t[j][1] != ";" and r.t[j][1] != "(":
                j += 1
            if r.t[j][1] == "=":
                k = j - 1
                while r.t[k][1] == "]":
                    while r.t[k][1] != "[":
                        k -= 1
                    k -= 1
                name = r.t[k][1]
                type_name = r.t[r.i + 2][1] if r.peek(1)[1] == "const" else r.t[r.i + 1][1]
                r.i = j + 1
                if type_name == "TSLanguage":
                    # The language struct itself: its fields are read from the text above.
                    depth = 0
                    while True:
                        v = r.next()[1]
                        if v == "{":
                            depth += 1
                        elif v == "}":
                            depth -= 1
                            if depth == 0:
                                break
                    continue
                init = r.initializer()
                r.expect(";")
                if type_name == "TSCharacterRange":
                    sets[name] = [(as_struct(x, ["start", "end"])["start"], as_struct(x, ["start", "end"])["end"])
                                  for _, x in init]
                else:
                    tables[name] = init
                continue
        r.next()
    return constants, tables, sets, lexers


def build(path):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    c, tables, sets, lexers = convert(text)
    abi = c["LANGUAGE_VERSION"]
    symbol_count = c["SYMBOL_COUNT"]
    alias_count = c["ALIAS_COUNT"]
    token_count = c["TOKEN_COUNT"]
    external_count = c["EXTERNAL_TOKEN_COUNT"]
    state_count = c["STATE_COUNT"]
    large_count = c["LARGE_STATE_COUNT"]
    production_count = c["PRODUCTION_ID_COUNT"]
    field_count = c["FIELD_COUNT"]
    max_alias = c["MAX_ALIAS_SEQUENCE_LENGTH"]
    max_reserved = c.get("MAX_RESERVED_WORD_SET_SIZE", 0)
    supertype_count = c.get("SUPERTYPE_COUNT", 0)
    total_symbols = symbol_count + alias_count

    m = re.search(r"\.keyword_capture_token\s*=\s*(\w+)", text)
    keyword_capture = c[m.group(1)] if m else 0
    m = re.search(r"\.name\s*=\s*\"([^\"]*)\"", text)
    name = m.group(1) if m else re.search(r"const TSLanguage \*tree_sitter_(\w+)\(void\)", text).group(1)

    out = bytearray()

    def u8(v):
        out.extend(struct.pack("<B", v))

    def u16(v):
        out.extend(struct.pack("<H", v & 0xFFFF))

    def u32(v):
        out.extend(struct.pack("<I", v & 0xFFFFFFFF))

    def i32(v):
        out.extend(struct.pack("<i", v))

    def string(b):
        if isinstance(b, str):
            b = b.encode("utf-8")
        u16(len(b))
        out.extend(b)

    reserved = tables.get("ts_reserved_words")
    reserved_rows = as_array(reserved) if reserved else []
    external_states = tables.get("ts_external_scanner_states")
    external_rows = as_array(external_states) if external_states else []

    out.extend(b"LTSL")
    u32(1)
    for v in [abi, symbol_count, alias_count, token_count, external_count, state_count, large_count,
              production_count, field_count, max_alias, keyword_capture, max_reserved, supertype_count,
              len(reserved_rows), len(external_rows), 1 if "ts_lex_keywords" in lexers else 0]:
        u32(v)
    string(name)

    names = as_array(tables["ts_symbol_names"], total_symbols, b"")
    for n in names:
        string(n)
    field_names = as_array(tables.get("ts_field_names", []), field_count + 1, b"")
    for n in field_names:
        string(n if n else b"")

    metadata = as_array(tables["ts_symbol_metadata"], total_symbols, [])
    for md in metadata:
        s = as_struct(md, []) if md else {}
        u8((1 if s.get("visible") else 0) | (2 if s.get("named") else 0) | (4 if s.get("supertype") else 0))
    for v in as_array(tables["ts_symbol_map"], total_symbols):
        u16(v)

    rows = as_array(tables["ts_parse_table"], large_count, [])
    for row in rows:
        for v in as_array(row, symbol_count) if row else [0] * symbol_count:
            u16(v)
    small = as_array(tables.get("ts_small_parse_table", []))
    u32(len(small))
    for v in small:
        u16(v)
    small_map = as_array(tables.get("ts_small_parse_table_map", []), state_count - large_count)
    for v in small_map:
        u32(v)

    actions = as_array(tables["ts_parse_actions"])
    u32(len(actions))
    for a in actions:
        if isinstance(a, tuple):
            _, kind, args = a
            if kind == "SHIFT":
                out.extend(struct.pack("<BBHhH", 1, 0, args[0], 0, 0))
            elif kind == "SHIFT_REPEAT":
                out.extend(struct.pack("<BBHhH", 1, 2, args[0], 0, 0))
            elif kind == "SHIFT_EXTRA":
                out.extend(struct.pack("<BBHhH", 1, 1, 0, 0, 0))
            elif kind == "REDUCE":
                out.extend(struct.pack("<BBHhH", 2, args[1], args[0], args[2], args[3]))
            elif kind == "ACCEPT_INPUT":
                out.extend(struct.pack("<BBHhH", 3, 0, 0, 0, 0))
            elif kind == "RECOVER":
                out.extend(struct.pack("<BBHhH", 4, 0, 0, 0, 0))
            else:
                raise SystemExit("unknown parse action " + kind)
        else:
            entry = as_struct(as_struct(a, [])["entry"], [])
            out.extend(struct.pack("<BBHhH", 0, entry.get("count", 0), 1 if entry.get("reusable") else 0, 0, 0))

    for mode in as_array(tables["ts_lex_modes"], state_count, []):
        if isinstance(mode, int):
            s = {"lex_state": mode}
        else:
            s = as_struct(mode, ["lex_state", "external_lex_state", "reserved_word_set_id"])
        u16(s.get("lex_state", 0))
        u16(s.get("external_lex_state", 0))
        u16(s.get("reserved_word_set_id", 0))

    slices = as_array(tables.get("ts_field_map_slices", []), production_count, [])
    for sl in slices:
        s = as_struct(sl, ["index", "length"]) if sl else {}
        u16(s.get("index", 0))
        u16(s.get("length", 0))
    entries = as_array(tables.get("ts_field_map_entries", []))
    u32(len(entries))
    for e in entries:
        s = as_struct(e, ["field_id", "child_index", "inherited"])
        u16(s["field_id"])
        u8(s["child_index"])
        u8(1 if s.get("inherited") else 0)

    seqs = as_array(tables.get("ts_alias_sequences", []), production_count, [])
    for seq in seqs:
        values = as_array(seq, max_alias) if seq else [0] * max_alias
        for v in values:
            u16(v)
    alias_map = as_array(tables.get("ts_non_terminal_alias_map", [(None, 0)]))
    u32(len(alias_map))
    for v in alias_map:
        u16(v)
    primary = as_array(tables.get("ts_primary_state_ids", []), state_count)
    for v in primary:
        u16(v)

    if external_count:
        for v in as_array(tables["ts_external_scanner_symbol_map"], external_count):
            u16(v)
        for row in external_rows:
            for v in (as_array(row, external_count) if row else [0] * external_count):
                u8(1 if v else 0)
    for row in reserved_rows:
        for v in (as_array(row, max_reserved) if row else [0] * max_reserved):
            u16(v)
    if supertype_count:
        for v in as_array(tables["ts_supertype_symbols"], supertype_count):
            u16(v)
        st_slices = as_array(tables["ts_supertype_map_slices"], total_symbols, [])
        u32(len(st_slices))
        for sl in st_slices:
            s = as_struct(sl, ["index", "length"]) if sl else {}
            u16(s.get("index", 0))
            u16(s.get("length", 0))
        st_entries = as_array(tables["ts_supertype_map_entries"])
        u32(len(st_entries))
        for v in st_entries:
            u16(v)

    for lexer_name in ("ts_lex", "ts_lex_keywords"):
        if lexer_name not in lexers:
            continue
        states = lexers[lexer_name]
        u32(len(states))
        for accept, eof_action, ranges in states:
            u16(0xFFFF if accept is None else accept)
            kinds = {"advance": 1, "skip": 2}
            if eof_action is None:
                u8(0)
                u16(0)
            else:
                u8(kinds[eof_action[0]])
                u16(eof_action[1])
            u32(len(ranges))
            for lo, hi, kind, target in ranges:
                i32(lo)
                i32(hi)
                u8(kinds[kind])
                u16(target)
    return zlib.compress(bytes(out), 9)


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    data = build(sys.argv[1])
    with open(sys.argv[2], "wb") as f:
        f.write(data)
    print("%s: %d bytes" % (sys.argv[2], len(data)))


if __name__ == "__main__":
    main()
