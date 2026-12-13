"""Flat files (formats.md 5.13) against records laid out here by the rules
of 5.13.2 to 5.13.5: fixed-width text fields with their justification,
fill, sign and implied decimals, and COBOL copybook records with zoned
(overpunched), packed (COMP-3), binary (COMP) and separately signed
numbers, in ASCII-compatible charsets and EBCDIC (Python's cp037, cp500
and cp1140 codecs)."""

import base64
from datetime import date, timedelta
from decimal import Decimal

from harness import COUNT, Err, Kind, Obj, R, T, eq, expect_value, get, lina, props, read_expr, show

MIME = "application/flatfile"
CODECS = {"UTF-8": "utf-8", "ISO-8859-1": "latin-1", "IBM037": "cp037", "IBM500": "cp500", "IBM01140": "cp1140"}
ASCII_TEXT = "abcXYZ019 .,-/&'"
LATIN_TEXT = ASCII_TEXT + "\xe9\xfc\xdf"
OVERPUNCH_POS = "{ABCDEFGHI"
OVERPUNCH_NEG = "}JKLMNOPQR"


# Fixed-width fields --------------------------------------------------------------------------


class Field:
    def __init__(self, name, kind, length, fmt=None):
        self.name, self.kind, self.length, self.fmt = name, kind, length, fmt or {}

    def yaml(self):
        parts = [f"name: {self.name}", f"type: {self.kind}", f"length: {self.length}"]
        if self.fmt:
            parts.append("format: { " + ", ".join(f"{k}: {v!r}" if isinstance(v, str) and k in ("pattern", "trueValue", "falseValue") else f"{k}: {v}" for k, v in self.fmt.items()) + " }")
        return "  - { " + ", ".join(parts) + " }"


def gen_field(index, alphabet):
    kind = R.choice(["String", "String", "Integer", "Decimal", "Boolean", "Date", "Zoned"])
    name = f"f{index}{R.choice(['', 'x', '_y'])}"
    fmt = {}
    if kind == "String":
        if R.random() < 0.3:
            fmt["justification"] = "RIGHT"
        return Field(name, kind, R.randint(1, 8), fmt)
    if kind in ("Integer", "Decimal"):
        if R.random() < 0.5:
            fmt["sign"] = R.choice(["NEGATIVE_ONLY", "ALWAYS", "UNSIGNED", "LEADING", "TRAILING"])
        if R.random() < 0.3:
            fmt["fill"] = "SPACE"
        if kind == "Decimal":
            fmt["implicit"] = R.randint(0, 4)
        return Field(name, kind, R.randint(2, 9), fmt)
    if kind == "Zoned":
        if R.random() < 0.3:
            fmt["implicit"] = R.randint(0, 3)
        return Field(name, kind, R.randint(1, 8), fmt)
    if kind == "Boolean":
        if R.random() < 0.3:
            fmt.update(trueValue="T", falseValue="F")
        return Field(name, kind, 1, fmt)
    if R.random() < 0.5:
        return Field(name, kind, 8, {"pattern": "yyyyMMdd"})
    return Field(name, kind, 10)


def gen_field_value(field, alphabet):
    """A value for the field, or None to leave it out."""
    if field.kind == "String":
        if R.random() < 0.15:
            return None
        text = "".join(R.choice(alphabet) for _ in range(R.randint(1, field.length))).strip()
        return text or None
    if field.kind in ("Integer", "Decimal", "Zoned"):
        sign = field.fmt.get("sign", "NEGATIVE_ONLY")
        signed_room = 0 if field.kind == "Zoned" or sign == "UNSIGNED" else 1
        digits = R.randint(1, field.length - signed_room)
        unscaled = R.randint(0, 10 ** digits - 1)
        if sign != "UNSIGNED" and R.random() < 0.5:
            unscaled = -unscaled
        return Decimal(unscaled).scaleb(-field.fmt.get("implicit", 0))
    if field.kind == "Boolean":
        return R.random() < 0.5
    d = date(1, 1, 1) + timedelta(days=R.randint(0, 3_650_000))
    return T("Date", d.isoformat())


def encode_number(field, value):
    """The text of a number field (5.13.2, 5.13.5)."""
    implicit = field.fmt.get("implicit", 0)
    unscaled = int(value.scaleb(implicit))
    digits = str(abs(unscaled))
    negative = unscaled < 0
    if field.kind == "Zoned":
        digits = digits.rjust(field.length, "0")
        last = int(digits[-1])
        return digits[:-1] + (OVERPUNCH_NEG if negative else OVERPUNCH_POS)[last]
    sign = field.fmt.get("sign", "NEGATIVE_ONLY")
    fill = " " if field.fmt.get("fill") == "SPACE" else "0"
    mark = "-" if negative else "+"
    width = field.length
    if sign == "UNSIGNED":
        return digits.rjust(width, fill)
    if sign == "NEGATIVE_ONLY":
        if not negative:
            return digits.rjust(width, fill)
        return ("-" + digits.rjust(width - 1, "0")) if fill == "0" else ("-" + digits).rjust(width, " ")
    if sign == "ALWAYS":
        return (mark + digits.rjust(width - 1, "0")) if fill == "0" else (mark + digits).rjust(width, " ")
    if sign == "LEADING":
        return mark + digits.rjust(width - 1, fill)
    return digits.rjust(width - 1, fill) + mark  # TRAILING


def encode_field(field, value):
    if value is None:
        return " " * field.length  # missing: spaces (missingValues `spaces`, the default)
    if field.kind == "String":
        return value.rjust(field.length) if field.fmt.get("justification") == "RIGHT" else value.ljust(field.length)
    if field.kind in ("Integer", "Decimal", "Zoned"):
        return encode_number(field, value)
    if field.kind == "Boolean":
        return field.fmt.get("trueValue", "Y") if value else field.fmt.get("falseValue", "N")
    if "pattern" in field.fmt:
        return value.text.replace("-", "")
    return value.text


def fixed_kinds():
    read = Kind("flatfile-fixed-read")
    write = Kind("flatfile-fixed-write")
    for index in range(COUNT):
        encoding = R.choice(["UTF-8", "UTF-8", "ISO-8859-1", "IBM037"])
        alphabet = ASCII_TEXT if encoding in ("IBM037",) else LATIN_TEXT
        if encoding == "UTF-8" and R.random() < 0.5:
            alphabet += "€中"  # lengths count characters
        fields = [gen_field(i, alphabet) for i in range(R.randint(1, 6))]
        schema = "form: FIXEDWIDTH\nvalues:\n" + "\n".join(f.yaml() for f in fields) + "\n"
        records = []
        for _ in range(R.randint(1, 4)):
            records.append([(f, gen_field_value(f, alphabet)) for f in fields])
        lines = ["".join(encode_field(f, v) for f, v in rec) for rec in records]
        codec = CODECS[encoding]
        eol = R.choice(["\n", "\r\n"])
        data = eol.join(lines).encode(codec) + (eol.encode(codec) if R.random() < 0.5 else b"")
        expected = [Obj((f.name, v) for f, v in rec if v is not None) for rec in records]
        resource = f"fw{index}.ffd"
        p = {"schemaPath": resource}
        if encoding != "UTF-8":
            p["encoding"] = encoding
        read.add(read_expr(data, MIME, p), expect_value(f"read of {data!r:.300} with the schema {schema!r}", expected), {resource: schema})

        terminator = R.choice(["lf", "crlf", "cr", "none"])
        wp = dict(p, recordTerminator=terminator)
        end = {"lf": "\n", "crlf": "\r\n", "cr": "\r", "none": ""}[terminator]
        want = "".join(line + end for line in lines).encode(codec)
        value = [Obj((f.name, v) for f, v in rec if v is not None or R.random() < 0.5) for rec in records]
        expr = f'Binaries::toBase64(write({lina(value)}, "{MIME}", {props(wp)}))'
        write.add(expr, expect_value(f"write({show(value)}) with the schema {schema!r}, {wp}", base64.b64encode(want).decode()), {resource: schema})
    read.run()
    write.run()

    reject = Kind("flatfile-fixed-write-reject")
    schema = ("form: FIXEDWIDTH\nvalues:\n  - { name: s, type: String, length: 3 }\n  - { name: n, type: Integer, length: 4 }\n"
              "  - { name: u, type: Integer, length: 3, format: { sign: UNSIGNED } }\n  - { name: d, type: Decimal, length: 5, format: { implicit: 2 } }\n"
              "  - { name: b, type: Boolean, length: 1 }\n  - { name: t, type: Date, length: 8, format: { pattern: yyyyMMdd } }\n")
    for value in (Obj([("s", "abcd")]), Obj([("n", 12345)]), Obj([("n", -1234)]), Obj([("u", -1)]), Obj([("d", Decimal("1.234"))]),
                  Obj([("d", Decimal("1000.00"))]), Obj([("n", "12")]), Obj([("b", "Y")]),
                  Obj([("t", "2020-01-01")]), Obj([("t", T("LocalDateTime", "2020-01-01T00:00:00"))]), Obj([("n", Decimal("1.5"))]),
                  Obj([("s", "€")])):
        reject.add(f'write([{lina(value)}], "{MIME}", {{schemaPath: "rj.ffd", encoding: "ISO-8859-1"}})',
                   expect_value(f"write({show(value)}) to {schema!r}", Err("")), {"rj.ffd": schema})
    reject.run()


# Copybooks -----------------------------------------------------------------------------------------


class Item:
    """An elementary copybook item: its picture and how it is stored."""

    def __init__(self, name, pic, usage=None, sign=None):
        self.name, self.pic, self.usage, self.sign = name, pic, usage, sign
        self.signed = pic.startswith("S")
        body = pic[1:] if self.signed else pic
        if body.startswith("X"):
            self.text = int(body[2:-1]) if "(" in body else len(body)
            self.digits = self.scale = 0
        else:
            self.text = 0
            whole, _, frac = body.partition("V")
            self.digits = count9(whole) + count9(frac)
            self.scale = count9(frac)

    def clause(self):
        out = f"PIC {self.pic}"
        if self.usage:
            out += f" {self.usage}"
        if self.sign:
            out += f" SIGN {self.sign} SEPARATE"
        return out

    def size(self):
        if self.text:
            return self.text
        if self.usage == "COMP-3":
            return self.digits // 2 + 1
        if self.usage == "COMP":
            return 2 if self.digits <= 4 else 4 if self.digits <= 9 else 8 if self.digits <= 18 else 16
        return self.digits + (1 if self.sign else 0)


def count9(part):
    if not part:
        return 0
    if "(" in part:
        return int(part[part.index("(") + 1:-1])
    return len(part)


def gen_item(index):
    name = f"F-{index}{R.choice(['', 'X', '-Y'])}"
    roll = R.random()
    if roll < 0.3:
        n = R.randint(1, 8)
        return Item(name, f"X({n})" if R.random() < 0.6 else "X" * n)
    signed = R.random() < 0.6
    whole, frac = R.randint(1, 9), R.choice([0, 0, R.randint(1, 4)])
    pic = ("S" if signed else "") + (f"9({whole})" if whole > 1 or R.random() < 0.5 else "9") + (f"V9({frac})" if frac else "")
    usage = R.choice([None, None, "COMP-3", "COMP"])
    sign = None
    if usage is None and signed and R.random() < 0.3:
        sign = R.choice(["LEADING", "TRAILING"])
    return Item(name, pic, usage, sign)


def gen_item_value(item):
    if item.text:
        if R.random() < 0.1:
            return None  # missing: all NUL (missingValues `nulls`, the copybook default)
        return "".join(R.choice(ASCII_TEXT) for _ in range(R.randint(1, item.text))).strip() or "x"
    if R.random() < 0.08 and item.usage != "COMP":
        return None  # a binary field is never missing: all NUL is 0 (5.13.4)
    unscaled = R.randint(0, 10 ** item.digits - 1)
    if item.signed and R.random() < 0.5:
        unscaled = -unscaled
    return Decimal(unscaled).scaleb(-item.scale)


def encode_item(item, value, codec):
    if value is None:
        return b"\x00" * item.size()
    if item.text:
        return value.ljust(item.text).encode(codec)
    unscaled = int(value.scaleb(item.scale))
    negative = unscaled < 0
    digits = str(abs(unscaled)).rjust(item.digits, "0")
    if item.usage == "COMP-3":
        nibbles = digits.rjust(item.size() * 2 - 1, "0")
        sign = 0xD if negative else 0xC if item.signed else 0xF
        packed = [int(c) for c in nibbles] + [sign]
        return bytes(packed[i] << 4 | packed[i + 1] for i in range(0, len(packed), 2))
    if item.usage == "COMP":
        return unscaled.to_bytes(item.size(), "big", signed=item.signed)
    if item.sign == "LEADING":
        return (("-" if negative else "+") + digits).encode(codec)
    if item.sign == "TRAILING":
        return (digits + ("-" if negative else "+")).encode(codec)
    if item.signed:  # zoned: the sign overpunched in the last digit
        last = int(digits[-1])
        if codec in ("cp037", "cp500", "cp1140"):
            return digits[:-1].encode(codec) + bytes([(0xD0 if negative else 0xC0) | last])
        return (digits[:-1] + (OVERPUNCH_NEG if negative else OVERPUNCH_POS)[last]).encode(codec)
    return digits.encode(codec)


def copybook_kinds():
    read = Kind("flatfile-copybook-read")
    write = Kind("flatfile-copybook-write")
    for index in range(COUNT):
        encoding = R.choice(["IBM037", "IBM500", "IBM01140", "ISO-8859-1", "UTF-8"])
        codec = CODECS[encoding]
        items = [gen_item(i) for i in range(R.randint(1, 6))]
        group = None
        if R.random() < 0.4:
            group = (R.randint(1, 3), [gen_item(10 + i) for i in range(R.randint(1, 3))])
        lines = ["      * A record written for the oracle.", "       01  REC."]
        for item in items:
            lines.append(f"           05  {item.name:<10} {item.clause()}.")
        if group:
            count, members = group
            lines.append(f"           05  GRP OCCURS {count} TIMES.")
            for item in members:
                lines.append(f"               10  {item.name:<10} {item.clause()}.")
            if R.random() < 0.5:
                lines.append("               10  FILLER     PIC X(2).")
                members = members + [None]
                group = (count, members)
        copybook = "\n".join(lines) + "\n"
        records, expected, data = [], [], b""
        for _ in range(R.randint(1, 3)):
            values = [(item, gen_item_value(item)) for item in items]
            record = b"".join(encode_item(i, v, codec) for i, v in values)
            want = Obj((i.name, v) for i, v in values if v is not None)
            if group:
                count, members = group
                occurrences = []
                for _ in range(count):
                    occ = []
                    for m in members:
                        if m is None:
                            record += "  ".encode(codec)
                            continue
                        v = gen_item_value(m)
                        while v is None:
                            v = gen_item_value(m)
                        occ.append((m, v))
                        record += encode_item(m, v, codec)
                    occurrences.append(Obj((m.name, v) for m, v in occ))
                want.append(("GRP", occurrences))
            data += record
            records.append(want)
        resource = f"cb{index}.cpy"
        p = {"schemaPath": resource, "encoding": encoding}
        read.add(read_expr(data, MIME, dict(p, recordParsing="noTerminator")),
                 expect_value(f"read of {data.hex()} in {encoding} with the copybook {copybook!r}", records), {resource: copybook})
        # A FILLER is written as spaces; everything else as the reader read it.
        expr = f'Binaries::toBase64(write({lina(records)}, "{MIME}", {props(dict(p, recordTerminator="none"))}))'
        write.add(expr, expect_value(f"write({show(records)}) in {encoding} with the copybook {copybook!r}", base64.b64encode(data).decode()), {resource: copybook})
    read.run()
    write.run()


def segment_kinds():
    """Several segments named by a tag (5.13.2), read leniently or strictly."""
    read = Kind("flatfile-segments-read")
    write = Kind("flatfile-segments-write")
    lenient = Kind("flatfile-lenient-read")
    for index in range(COUNT):
        segments = []
        for s in range(R.randint(2, 3)):
            tag = ["H", "IT", "Z9"][s]
            fields = [gen_field(i, ASCII_TEXT) for i in range(R.randint(1, 4))]
            segments.append((f"S{s}", tag, fields))
        tag_length = 2
        schema = f"form: FLATFILE\ntag: {{ length: {tag_length} }}\nsegments:\n" + "".join(
            f"  - id: {sid}\n    tag: '{tag}'\n    values:\n" + "\n".join("  " + f.yaml() for f in fields) + "\n" for sid, tag, fields in segments)
        lines, expected = [], []
        for _ in range(R.randint(1, 5)):
            sid, tag, fields = R.choice(segments)
            values = [(f, gen_field_value(f, ASCII_TEXT)) for f in fields]
            lines.append(tag.ljust(tag_length) + "".join(encode_field(f, v) for f, v in values))
            expected.append(Obj([(sid, Obj((f.name, v) for f, v in values if v is not None))]))
        resource = f"sg{index}.ffd"
        data = "\n".join(lines).encode()
        read.add(read_expr(data, MIME, {"schemaPath": resource}), expect_value(f"read of {data!r:.300} with {schema!r}", expected), {resource: schema})
        want = "".join(line + "\n" for line in lines).encode()
        write.add(f'Binaries::toBase64(write({lina(expected)}, "{MIME}", {{schemaPath: "{resource}"}}))',
                  expect_value(f"write({show(expected)}) with {schema!r}", base64.b64encode(want).decode()), {resource: schema})

        # Lenient: short lines miss their last fields, long lines are cut, empty lines are skipped.
        sid, tag, fields = segments[0]
        single = "form: FIXEDWIDTH\nvalues:\n" + "\n".join(f.yaml() for f in fields) + "\n"
        out_lines, rows = [], []
        for _ in range(R.randint(1, 4)):
            values = [(f, gen_field_value(f, ASCII_TEXT)) for f in fields]
            text = "".join(encode_field(f, v) for f, v in values)
            keep = len(fields)
            roll = R.random()
            if roll < 0.3:
                keep = R.randint(0, len(fields) - 1)  # cut at a field boundary
                text = "".join(encode_field(f, v) for f, v in values[:keep])
            elif roll < 0.5:
                text += "#extra#"
            out_lines.append(text)
            if R.random() < 0.2:
                out_lines.append("")
            if text:  # an empty line is skipped
                rows.append(Obj((f.name, v) for f, v in values[:keep] if v is not None))
        resource = f"ln{index}.ffd"
        data = "\r\n".join(out_lines).encode()
        lenient.add(read_expr(data, MIME, {"schemaPath": resource, "recordParsing": "lenient"}),
                    expect_value(f"lenient read of {data!r:.300} with {single!r}", rows), {resource: single})
    read.run()
    write.run()
    lenient.run()


def flatfile_kinds():
    fixed_kinds()
    copybook_kinds()
    segment_kinds()
