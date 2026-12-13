"""Multipart (formats.md 5.10) against bodies built and split here by
RFC 2046 (boundaries, preamble, epilogue) and RFC 2045 and 2183 (headers,
quoted parameters), and binary (5.7), whose reader and writer keep bytes."""

import base64
import json
from decimal import Decimal

from harness import COUNT, Err, Kind, Obj, R, eq, expect_value, get, lina, lina_string, props, read_expr, show, written

BCHARS = "abcXYZ019'()+_,-./:=?"
# RFC 2046's bcharsnospace, for checking a generated boundary.
RFC_BCHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'()+_,-./:=?"
TEXT = "abc XYZ 019 _-.,;:=\"'\\/\t\xe9€中\U0001F600"
PARAM = "abc XYZ09_-.,;=/\"\\\xe9€"


def gen_boundary():
    b = "".join(R.choice(BCHARS + " ") for _ in range(R.randint(1, 30))).rstrip(" ")
    return b or "B"


def quoted(value):
    """An RFC 2045 quoted-string: `\\` before `"` and `\\`."""
    return '"' + value.replace("\\", "\\\\").replace('"', '\\"') + '"'


def gen_text(alphabet=TEXT, maxlen=12):
    return "".join(R.choice(alphabet) for _ in range(R.randint(0, maxlen)))


def gen_json():
    roll = R.random()
    if roll < 0.3:
        return Obj((gen_text(maxlen=4), gen_json()) for _ in range(R.randint(0, 3)) if True)
    if roll < 0.45:
        return [gen_json() for _ in range(R.randint(0, 3))]
    if roll < 0.7:
        return gen_text()
    if roll < 0.85:
        return Decimal(R.randint(-1000, 1000))
    return R.choice([True, False, None])


def dump_json(v):
    if isinstance(v, Obj):
        seen = {}
        for k, x in v:
            seen[k] = x  # JSON objects in a part: unique keys
        return "{" + ",".join(json.dumps(k) + ":" + dump_json(x) for k, x in seen.items()) + "}"
    if isinstance(v, list):
        return "[" + ",".join(dump_json(x) for x in v) + "]"
    if isinstance(v, Decimal):
        return str(v)
    return json.dumps(v)


def unique(v):
    if isinstance(v, Obj):
        seen = {}
        for k, x in v:
            seen[k] = unique(x)
        return Obj(seen.items())
    if isinstance(v, list):
        return [unique(x) for x in v]
    return v


def gen_part(index, used_names):
    """(raw part bytes before the CRLF that ends it, part name, expected {headers, content})."""
    headers_raw, headers = [], Obj()
    name = None
    if R.random() < 0.85:
        candidate = gen_text(PARAM, 8) or f"n{index}"
        if candidate not in used_names and candidate != f"part{index}":
            name = candidate
        params = [("name", name)] if name else []
        if R.random() < 0.4:
            params.append(("filename", gen_text(PARAM, 10)))
        R.shuffle(params)
        header = R.choice(["Content-Disposition", "Content-Disposition", "content-disposition"])
        value = "form-data" + "".join(f"; {k}={quoted(v)}" for k, v in params)
        headers_raw.append(f"{header}: {value}")
        if header == "Content-Disposition":
            headers.append((header, Obj([(k, v) for k, v in params if v] + [("subtype", "form-data")])))
        else:
            headers.append((header, value))
    kind = R.choice(["text", "text-latin1", "json", "binary", "none"])
    if kind == "text":
        text = gen_text()
        ct = "text/plain; charset=UTF-8"
        body, content = text.encode("utf-8"), text
    elif kind == "text-latin1":
        text = "".join(c for c in gen_text() if ord(c) < 256)
        ct = 'text/plain; charset="ISO-8859-1"'
        body, content = text.encode("latin-1"), text
    elif kind == "json":
        value = gen_json()
        ct = "application/json"
        body, content = dump_json(value).encode("utf-8"), unique(value)
    elif kind == "binary":
        ct = "application/octet-stream"
        body = R.randbytes(R.randint(0, 12))
        content = body
    else:
        ct = None
        body = R.randbytes(R.randint(0, 6))
        content = body
    if ct:
        header = R.choice(["Content-Type", "content-type", "CONTENT-TYPE"])
        headers_raw.append(f"{header}: {ct}")
        headers.append((header, ct))
    if R.random() < 0.3:
        for _ in range(2):  # repeated headers keep their order
            v = gen_text("abc XYZ019-", 6).strip() or "v"
            headers_raw.append(f"X-Note: {v}")
            headers.append(("X-Note", v))
    order = list(range(len(headers_raw)))
    eol = R.choice(["\r\n", "\r\n", "\n", "\r"])
    # A bare CR followed by an LF would form a single CRLF and consume
    # the first byte of the content. End the blank line unambiguously.
    blank = b"\r\n" if eol == "\r" and body.startswith(b"\n") else eol.encode()
    raw = "".join(headers_raw[i] + eol for i in order).encode("utf-8") + blank + body
    return raw, name or f"part{index}", Obj([("headers", headers), ("content", content)])


def multipart_kinds():
    read = Kind("multipart-read")
    for _ in range(COUNT):
        boundary = gen_boundary()
        parts, expected_parts, used = [], Obj(), set()
        for i in range(R.randint(1, 4)):
            raw, name, part = gen_part(i, used)
            if name in used:
                continue
            used.add(name)
            # Content may hold boundary look-alikes that are not boundary lines.
            if R.random() < 0.2 and isinstance(get(part, "content"), bytes):
                choices = [b"\r\n--" + boundary.encode() + b"x", b"--" + boundary.encode() + b"-"]
                if not raw.endswith(b"\r"):  # after a CR, "\n--B" would make a boundary line
                    choices.append(b"\n--" + boundary.encode())
                extra = R.choice(choices)
                raw += extra
                part = Obj([("headers", get(part, "headers")), ("content", get(part, "content") + extra)])
            parts.append(raw)
            expected_parts.append((name, part))
        body = b""
        preamble_lines = []
        if R.random() < 0.4:
            lines = [gen_text("abc XYZ.", 10) for _ in range(R.randint(1, 3))]
            body += b"\r\n".join(l.encode() for l in lines) + b"\r\n"
            preamble_lines = [l.rstrip() for l in lines if l.strip()]
        for raw in parts:
            body += b"--" + boundary.encode() + R.choice([b"", b" ", b"\t "]) + b"\r\n" + raw + b"\r\n"
        body += b"--" + boundary.encode() + b"--"
        if R.random() < 0.5:
            body += b"\r\n" + (b"epilogue\r\n--" + boundary.encode() + b"\r\nignored" if R.random() < 0.5 else b"")
        expected = Obj()
        if preamble_lines:
            expected.append(("preamble", "".join(l + "\n" for l in preamble_lines)))
        expected.append(("parts", expected_parts))
        p = {"boundary": boundary} if R.random() < 0.5 else {}
        expr = read_expr(body, "multipart/form-data", p)
        read.add(expr, expect_value(f"read of {body!r}"[:600], expected))
    # A CRLF ends the blank line. A second LF is the first content byte.
    for content in (b"\xdb", b"\n\xdb"):
        body = b"--B\r\nX-Note: a\r\r\n" + content + b"\r\n--B--"
        expr = read_expr(body, "multipart/form-data", {"boundary": "B"})
        read.add(expr + ".parts.part0.content", expect_value("binary after a CRLF blank line", content))
    read.run()
    write_kinds()
    binary_kinds()


def write_kinds():
    write = Kind("multipart-write")
    for _ in range(COUNT):
        subtype = R.choice(["form-data", "form-data", "mixed"])
        parts = Obj()
        expected = []
        for i in range(R.randint(1, 4)):
            key = f"p{i}{R.choice(['', ' x', '_', '€'])}"
            headers = Obj()
            kind = R.choice(["text", "json", "binary", "none", "named", "skip"])
            if kind == "skip":
                parts.append((key, Obj([("headers", Obj())])))  # no content: skipped
                continue
            if kind == "text":
                content = gen_text()
                headers.append(("Content-Type", "text/plain; charset=UTF-8"))
                data = content.encode("utf-8")
            elif kind == "json":
                content = unique(gen_json())
                headers.append(("Content-Type", "application/json; indent=false"))
                data = None  # parsed and compared as JSON
            elif kind == "binary":
                content = R.randbytes(R.randint(0, 10))
                headers.append(("Content-Type", "application/octet-stream"))
                data = content
            else:
                content = gen_text() if R.random() < 0.5 else R.randbytes(4)
                data = content.encode("utf-8") if isinstance(content, str) else content
            name = key
            if kind == "named":
                name = gen_text(PARAM, 6) or "n"
                headers.append(("Content-Disposition", Obj([("name", name), ("filename", gen_text(PARAM, 6) or "f"), ("subtype", "form-data")])))
            if R.random() < 0.3:
                headers.append(("x-trace", gen_text("abcXYZ019-", 6) or "t"))
            parts.append((key, Obj([("headers", headers), ("content", content)])))
            expected.append((name, headers, kind, content, data))
        boundary = gen_boundary() if R.random() < 0.6 else None
        p = {"boundary": boundary} if boundary else {}
        mime = f"multipart/{subtype}"
        value = Obj([("parts", parts)])
        expr = f'Binaries::toBase64(write({lina(value)}, "{mime}", {props(p)}))'

        def check(data, value=value, expected=expected, boundary=boundary, subtype=subtype):
            what = f"write({show(value)}) as multipart/{subtype}"
            if isinstance(data, Err):
                if not expected:
                    return True, ""  # no part with content is an error (5.10.3)
                return False, f"{what} failed: {data.fragment}"
            if not expected:
                return False, f"{what} gave a body without parts"
            try:
                got = split_body(data, boundary)
            except ValueError as error:
                return False, f"{what} gave {data!r:.400}: {error}"
            if len(got) != len(expected):
                return False, f"{what} gave {len(got)} parts, expected {len(expected)}: {data!r:.400}"
            for (name, headers, kind, content, raw), (got_headers, body) in zip(expected, got):
                want = [(k, render_header(v, subtype)) for k, v in headers]
                if subtype == "form-data" and not any(k == "Content-Disposition" for k, _ in headers):
                    want.append(("Content-Disposition", f"form-data; name={quoted(name)}"))
                if got_headers != want:
                    return False, f"{what}: part {name!r} has the headers {got_headers}, expected {want}"
                if kind == "json":
                    if not eq(content, parse_json(body)):
                        return False, f"{what}: part {name!r} holds {body!r}, expected JSON {show(content)}"
                elif body != raw:
                    return False, f"{what}: part {name!r} holds {body!r}, expected {raw!r}"
            return True, ""

        write.add(expr, written(check))
    write.run()

    reject = Kind("multipart-write-reject")
    for value, p in ((Obj([("parts", Obj([("a", Obj([("headers", Obj()), ("content", "x\r\n--B\r\ny")]))]))]), {"boundary": "B"}),
                     (Obj([("parts", Obj())]), {}), (Obj([("parts", Obj([("a", Obj([("headers", Obj())]))]))]), {}),
                     (Obj([("parts", Obj([("a", Obj([("headers", Obj()), ("content", "x")]))]))]), {"boundary": "bad boundary "}),
                     (Obj([("parts", Obj([("a", Obj([("headers", Obj()), ("content", "x")]))]))]), {"boundary": "x" * 71}),
                     (Obj([("parts", Obj([("a", Obj([("headers", Obj([("X-A", "1\r\nX-Injected: 2")])), ("content", "x")]))]))]), {}),
                     (Obj([("parts", Obj([("a\r\nX-Injected: 1", Obj([("headers", Obj()), ("content", "x")]))]))]), {})):
        reject.add(f'write({lina(value)}, "multipart/form-data", {props(p)})', expect_value(f"write({show(value)}, {p}) as multipart", Err("")))
    reject.run()


def render_header(v, subtype):
    if isinstance(v, Obj):  # a Content-Disposition object: form-data in form-data, else its subtype
        return ("form-data" if subtype == "form-data" else get(v, "subtype")) + "".join(f"; {k}={quoted(x)}" for k, x in v if k != "subtype")
    return v


def parse_json(body):
    def pairs(items):
        return Obj(items)
    return json.loads(body.decode("utf-8"), object_pairs_hook=pairs, parse_float=Decimal, parse_int=Decimal)


def split_body(data, boundary):
    """[(headers, content)] of a body by RFC 2046; the boundary from the first line when not given."""
    if boundary is None:
        first = data.split(b"\r\n", 1)[0]
        if not first.startswith(b"--"):
            raise ValueError("the body does not start with a boundary line")
        boundary = first[2:].decode()
        if not 1 <= len(boundary) <= 70 or boundary.endswith(" ") or any(c not in RFC_BCHARS + " " for c in boundary):
            raise ValueError(f"the generated boundary {boundary!r} breaks RFC 2046")
    delimiter = b"--" + boundary.encode()
    if not data.startswith(delimiter + b"\r\n"):
        raise ValueError("the body does not start with the boundary line")
    if not data.endswith(b"\r\n" + delimiter + b"--\r\n"):
        raise ValueError("the body does not end with the closing boundary line and CRLF")
    inner = data[len(delimiter) + 2:-(len(delimiter) + 6)]
    chunks = inner.split(b"\r\n" + delimiter + b"\r\n")
    out = []
    for chunk in chunks:
        if b"\r\n" + delimiter in chunk:
            raise ValueError("the boundary occurs in a part")
        head, sep, body = chunk.partition(b"\r\n\r\n")
        if not sep:
            if chunk.startswith(b"\r\n"):
                head, body = b"", chunk[2:]
            else:
                raise ValueError("a part has no blank line after its headers")
        headers = []
        for line in head.decode("utf-8").split("\r\n") if head else []:
            k, _, v = line.partition(": ")
            headers.append((k, v))
        out.append((headers, body))
    return out


def binary_kinds():
    read = Kind("binary-read")
    write = Kind("binary-write")
    for _ in range(COUNT):
        data = R.choice([b"", b"\xef\xbb\xbf", b"\xff\xfe"]) + R.randbytes(R.randint(0, 40))
        read.add(f'Binaries::toBase64({read_expr(data, "application/octet-stream", {})})', expect_value(f"read of {data!r}", base64.b64encode(data).decode()))
        value = data if R.random() < 0.5 else gen_text()
        want = value if isinstance(value, bytes) else value.encode("utf-8")
        write.add(f'Binaries::toBase64(write({lina(value)}, "application/octet-stream"))',
                  expect_value(f"write({show(value)}) as binary", base64.b64encode(want).decode()))
    for value in (Decimal(300), True, None, [], Obj(), Obj([("a", 1)])):
        write.add(f'write({lina(value)}, "application/octet-stream")', expect_value(f"write({show(value)}) as binary", Err("")))
    read.run()
    write.run()
