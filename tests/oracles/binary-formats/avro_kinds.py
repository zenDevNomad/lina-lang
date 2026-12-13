"""Avro (formats.md 5.15) against an encoder and decoder written from the
Avro 1.11 specification: the binary encoding, object container files with
the null, deflate and snappy codecs, and the logical types."""

import base64
import json
import math
import struct
import zlib
from datetime import date, timedelta
from decimal import Decimal

from harness import COUNT, F32, F64, Err, Kind, Obj, R, T, eq, expect_value, fraction, get, lina, read_expr, show, written

MIME = "application/avro"
NAME_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_"
TEXT = "abcXYZ019 _-.,\"'\\/\t\n\x00\x7f\xe9€中\U0001F600 "
EPOCH = date(1970, 1, 1)


# Schemas ----------------------------------------------------------------------------


class Names:
    def __init__(self, *, writing=False):
        self.writing = writing
        self.count = 0
        self.named = {}  # full name -> schema

    def fresh(self, prefix):
        self.count += 1
        return f"{prefix}{self.count}{R.choice(['', '_x', 'Y'])}"


def gen_schema(names, depth=0, in_union=False):
    roll = R.random()
    if depth >= 3 or roll < 0.45:
        return gen_primitive(names, in_union)
    roll = R.random()
    if roll < 0.3:
        fields = []
        for i in range(R.randint(0, 4)):
            earlier = [f["type"] for f in fields if isinstance(f["type"], dict) and f["type"]["type"] in ("record", "enum", "fixed")]
            if earlier and R.random() < 0.3:
                named = R.choice(earlier)
                # A reference by name, full or relative to the record's namespace.
                kind = named["namespace"] + "." + named["name"] if named.get("namespace") else named["name"]
            else:
                kind = gen_schema(names, depth + 1)
            fields.append({"name": f"{R.choice(NAME_CHARS)}{i}", "type": kind})
        name = names.fresh("Rec")
        schema = {"type": "record", "name": name, "fields": fields}
        if R.random() < 0.3:
            schema["namespace"] = "ns.inner"
            names.named["ns.inner." + name] = schema
        names.named[name] = schema
        return schema
    if roll < 0.5:
        return {"type": "array", "items": gen_schema(names, depth + 1)}
    if roll < 0.65:
        return {"type": "map", "values": gen_schema(names, depth + 1)}
    if roll < 0.85 and not in_union:
        branches, seen = [], set()
        for _ in range(R.randint(1, 4)):
            branch = gen_schema(names, depth + 1, in_union=True)
            key = branch_key(branch)
            if key not in seen:
                seen.add(key)
                branches.append(branch)
        return branches
    return gen_primitive(names, in_union)


def branch_key(schema):
    """Two branches of a union may not have the same type (named types by name)."""
    if isinstance(schema, str):
        # One floating branch: a float written to a union with a double before it
        # comes back as that double, which the model does not follow.
        return "floating" if schema in ("float", "double") else schema
    if isinstance(schema, list):
        return "union"
    if schema["type"] in ("record", "enum", "fixed"):
        return "named:" + schema["name"]
    return schema["type"]


def gen_primitive(names, in_union=False):
    roll = R.random()
    if roll < 0.5:
        return R.choice(["null", "boolean", "int", "long", "float", "double", "bytes", "string"])
    if roll < 0.6:
        name = names.fresh("E")
        schema = {"type": "enum", "name": name, "symbols": R.sample(["A", "B", "C_d", "e1", "_Z", "RED", "x"], R.randint(1, 5))}
        names.named[name] = schema
        return schema
    if roll < 0.68:
        name = names.fresh("F")
        schema = {"type": "fixed", "name": name, "size": R.choice([0, 1, 4, 16])}
        names.named[name] = schema
        return schema
    if in_union:
        # Logical types share the base type's union slot; keep unions simple.
        return R.choice(["null", "int", "string", "bytes"])
    logical = R.choice(["decimal-bytes", "decimal-fixed", "uuid", "date", "time-millis", "time-micros", "timestamp-millis",
                        "timestamp-micros", "local-timestamp-millis", "local-timestamp-micros"])
    if logical.startswith("decimal"):
        precision = R.randint(1, 30)
        scale = R.randint(0, precision)
        if logical == "decimal-bytes":
            return {"type": "bytes", "logicalType": "decimal", "precision": precision, "scale": scale}
        size = R.randint(math.ceil((precision * math.log2(10) + 1) / 8), 16)
        name = names.fresh("D")
        schema = {"type": "fixed", "name": name, "size": size, "logicalType": "decimal", "precision": precision, "scale": scale}
        names.named[name] = schema
        return schema
    base = {"uuid": "string", "date": "int", "time-millis": "int"}.get(logical, "long")
    return {"type": base, "logicalType": logical}


def base_type(schema):
    if isinstance(schema, str):
        return schema
    if isinstance(schema, list):
        return "union"
    return schema["type"]


# Values: (Avro datum for the encoder, model of the value Lina reads) ---------------------


def gen_int(bits):
    roll = R.random()
    top = 2 ** (bits - 1)
    if roll < 0.2:
        return R.choice([0, 1, -1, top - 1, -top, 63, 64, -64, -65, 127, 128, 8191, 8192])
    if roll < 0.6:
        return R.randint(-1000, 1000)
    return R.randint(-top, top - 1)


def gen_float(single, *, writing):
    roll = R.random()
    if roll < 0.08 and not writing:
        value = R.choice([math.nan, math.inf, -math.inf])
    elif roll < 0.2:
        value = R.choice([0.0, 1.0, -1.5, 0.1, 1e-45 if single else 5e-324, 3.4028234663852886e38 if single else 1.7976931348623157e308])
    elif roll < 0.6:
        value = round(R.uniform(-1000, 1000), R.randint(0, 6))
    else:
        value = math.nan
        while math.isnan(value) or (math.isinf(value) and writing):
            bits = R.getrandbits(32 if single else 64)
            value = struct.unpack("<f" if single else "<d", bits.to_bytes(4 if single else 8, "little"))[0]
    if single:
        value = struct.unpack("<f", struct.pack("<f", value))[0]
    return value


def gen_text():
    return "".join(R.choice(TEXT) for _ in range(R.randint(0, 8)))


def gen_datum(schema, names):
    """(datum, model): the datum the encoder writes, the value Lina must read."""
    kind = base_type(schema)
    if isinstance(schema, str) and schema in names.named:
        return gen_datum(names.named[schema], names)
    logical = schema.get("logicalType") if isinstance(schema, dict) else None
    if logical:
        return gen_logical(schema, logical)
    if kind == "null":
        return None, None
    if kind == "boolean":
        b = R.random() < 0.5
        return b, b
    if kind == "int":
        i = gen_int(32)
        return i, i
    if kind == "long":
        i = gen_int(64)
        return i, i
    if kind in ("float", "double"):
        single = kind == "float"
        f = gen_float(single, writing=names.writing)
        if not math.isfinite(f):
            return f, None
        model = F32(f) if single else F64(f)
        if names.writing:
            model = WrittenNumber(shortest_single(f) if single else repr(f), model)
        return f, model
    if kind == "bytes":
        data = R.randbytes(R.randint(0, 10))
        return data, data
    if kind == "string":
        s = gen_text()
        return s, s
    if kind == "enum":
        index = R.randrange(len(schema["symbols"]))
        return index, schema["symbols"][index]
    if kind == "fixed":
        data = R.randbytes(schema["size"])
        return data, data
    if kind == "record":
        datum, model = [], Obj()
        for field in schema["fields"]:
            d, m = gen_datum(field["type"], names)
            datum.append(d)
            model.append((field["name"], m))
        return datum, model
    if kind == "array":
        items = [gen_datum(schema["items"], names) for _ in range(R.randint(0, 4))]
        return [d for d, _ in items], [m for _, m in items]
    if kind == "map":
        keys = list(dict.fromkeys(gen_text() for _ in range(R.randint(0, 4))))
        items = [(k, *gen_datum(schema["values"], names)) for k in keys]
        return [(k, d) for k, d, _ in items], Obj((k, m) for k, _, m in items)
    if kind == "union":
        index = R.randrange(len(schema))
        d, m = gen_datum(schema[index], names)
        if names.writing and type(m) is int:
            m = written_integer(m, schema)
        return (index, d), m
    raise ValueError(schema)


def date_text(days):
    return (EPOCH + timedelta(days=days)).isoformat()


def time_text(micros):
    seconds, micro = divmod(micros, 1_000_000)
    return f"{seconds // 3600:02d}:{seconds // 60 % 60:02d}:{seconds % 60:02d}{fraction(f'{micro:06d}')}"


def timestamp_text(micros, zone):
    day, rest = divmod(micros, 86_400_000_000)
    return date_text(day) + "T" + time_text(rest) + ("Z" if zone else "")


# Timestamps from year 1 to 9999.
MIN_MICROS = (date(1, 1, 1) - EPOCH).days * 86_400_000_000
MAX_MICROS = (date(9999, 12, 31) - EPOCH).days * 86_400_000_000 + 86_399_999_999


def decimal_value(unscaled, schema):
    # Decimal.scaleb rounds to the active context (28 digits by default).
    # The coefficient of an Avro decimal is exact, even at higher precision.
    return Decimal(f"{unscaled}e-{schema.get('scale', 0)}")


def gen_logical(schema, logical):
    if logical == "decimal":
        digits = R.randint(0, schema["precision"])
        unscaled = R.randint(0, 10 ** digits - 1) * R.choice([1, -1])
        return unscaled, decimal_value(unscaled, schema)
    if logical == "uuid":
        u = "%08x-%04x-%04x-%04x-%012x" % tuple(R.getrandbits(b) for b in (32, 16, 16, 16, 48))
        return u, u
    if logical == "date":
        days = R.choice([0, -1, 1, R.randint(-719162, 2932896), R.randint(-30000, 30000)])
        return days, T("Date", date_text(days))
    if logical == "time-millis":
        millis = R.randrange(86_400_000)
        return millis, T("LocalTime", time_text(millis * 1000))
    if logical == "time-micros":
        micros = R.randrange(86_400_000_000)
        return micros, T("LocalTime", time_text(micros))
    millis = logical.endswith("millis")
    micros = R.choice([0, -1000, R.randint(MIN_MICROS, MAX_MICROS), R.randint(-10 ** 15, 10 ** 15)])
    if millis:
        micros -= micros % 1000
    kind = "DateTime" if logical.startswith("timestamp") else "LocalDateTime"
    return micros // 1000 if millis else micros, T(kind, timestamp_text(micros, kind == "DateTime"))


# Encoding ----------------------------------------------------------------------------


def zigzag(n):
    n = (n << 1) ^ (n >> 63)
    out = bytearray()
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def twos(unscaled, size=None):
    length = size or max(1, (unscaled.bit_length() + 8) // 8)
    return unscaled.to_bytes(length, "big", signed=True)


def encode(schema, datum, names):
    if isinstance(schema, str) and schema in names.named:
        return encode(names.named[schema], datum, names)
    kind = base_type(schema)
    logical = schema.get("logicalType") if isinstance(schema, dict) else None
    if logical == "decimal":
        data = twos(datum, schema["size"] if kind == "fixed" else None)
        return data if kind == "fixed" else zigzag(len(data)) + data
    if kind == "null":
        return b""
    if kind == "boolean":
        return b"\x01" if datum else b"\x00"
    if kind in ("int", "long", "enum"):
        return zigzag(datum)
    if kind == "float":
        return struct.pack("<f", datum)
    if kind == "double":
        return struct.pack("<d", datum)
    if kind == "bytes":
        return zigzag(len(datum)) + datum
    if kind == "string":
        data = datum.encode("utf-8")
        return zigzag(len(data)) + data
    if kind == "fixed":
        return datum
    if kind == "record":
        return b"".join(encode(f["type"], d, names) for f, d in zip(schema["fields"], datum))
    if kind in ("array", "map"):
        return blocks(datum, lambda item: encode(schema["items"], item, names) if kind == "array"
                      else encode("string", item[0], names) + encode(schema["values"], item[1], names))
    if kind == "union":
        index, d = datum
        return zigzag(index) + encode(schema[index], d, names)
    raise ValueError(schema)


def blocks(items, encode_item):
    """Items in blocks of random sizes, some with a negative count and a byte size."""
    out = bytearray()
    start = 0
    while start < len(items):
        size = R.randint(1, len(items) - start)
        body = b"".join(encode_item(item) for item in items[start:start + size])
        if R.random() < 0.3:
            out += zigzag(-size) + zigzag(len(body))
        else:
            out += zigzag(size)
        out += body
        start += size
    return bytes(out + b"\x00")


def snappy(data):
    """Snappy's block format: literals and copies (1-, 2- and 4-byte offsets, overlapping too)."""
    out = bytearray()
    n = len(data)
    v = n
    while True:
        out.append((v & 0x7F) | (0x80 if v > 0x7F else 0))
        v >>= 7
        if not v:
            break
    i, literal, table = 0, 0, {}

    def emit_literal(start, end):
        while start < end:
            length = min(end - start, R.choice([60, 256, 70000]))
            if length <= 60:
                out.append((length - 1) << 2)
            elif length <= 256:
                out.extend(bytes([60 << 2, length - 1]))
            else:
                out.append(61 << 2)
                out.extend((length - 1).to_bytes(2, "little"))
            out.extend(data[start:start + length])
            start += length

    while i + 4 <= n:
        key = data[i:i + 4]
        candidate = table.get(key)
        table[key] = i
        if candidate is not None and i - candidate < 65536:
            emit_literal(literal, i)
            length = 4
            while i + length < n and data[candidate + length] == data[i + length] and length < 64:
                length += 1
            offset = i - candidate
            if 4 <= length <= 11 and offset < 2048 and R.random() < 0.5:
                out += bytes([((offset >> 8) << 5) | ((length - 4) << 2) | 1, offset & 0xFF])
            elif R.random() < 0.7:
                out.append(((length - 1) << 2) | 2)
                out += offset.to_bytes(2, "little")
            else:
                out.append(((length - 1) << 2) | 3)
                out += offset.to_bytes(4, "little")
            i += length
            literal = i
        else:
            i += 1
    emit_literal(literal, n)
    return bytes(out)


def container(schema_json, data_items, codec, names_meta=None):
    """An object container file of already encoded values."""
    sync = R.randbytes(16)
    meta = [("avro.schema", schema_json.encode())]
    if codec != "null" or R.random() < 0.5:
        meta.append(("avro.codec", codec.encode()))
    if R.random() < 0.3:
        meta.append(("user.note", R.randbytes(5)))
    R.shuffle(meta)
    out = bytearray(b"Obj\x01")
    out += blocks(meta, lambda kv: zigzag(len(kv[0])) + kv[0].encode() + zigzag(len(kv[1])) + kv[1]) if meta else b"\x00"
    out += sync
    start = 0
    while start < len(data_items):
        size = R.randint(1, len(data_items) - start)
        body = b"".join(data_items[start:start + size])
        if codec == "deflate":
            compressor = zlib.compressobj(R.randint(0, 9), zlib.DEFLATED, -15)
            body = compressor.compress(body) + compressor.flush()
        elif codec == "snappy":
            body = snappy(body) + zlib.crc32(body).to_bytes(4, "big")
        out += zigzag(size) + zigzag(len(body)) + body + sync
        start += size
    return bytes(out)


# Decoding -----------------------------------------------------------------------------


class Reader:
    def __init__(self, data):
        self.data = data
        self.pos = 0

    def take(self, n):
        if self.pos + n > len(self.data):
            raise ValueError("the data ends early")
        chunk = self.data[self.pos:self.pos + n]
        self.pos += n
        return chunk

    def long(self):
        shift, n = 0, 0
        while True:
            byte = self.take(1)[0]
            n |= (byte & 0x7F) << shift
            shift += 7
            if not byte & 0x80:
                return (n >> 1) ^ -(n & 1)

    def bytes(self):
        return self.take(self.long())


def decode(schema, reader, named):
    """The model of the value at the reader, by the Avro specification and 5.15.2."""
    if isinstance(schema, str) and schema not in PRIMITIVES:
        return decode(named[schema], reader, named)
    kind = base_type(schema)
    logical = schema.get("logicalType") if isinstance(schema, dict) else None
    if kind in ("record", "enum", "fixed") and isinstance(schema, dict):
        named.setdefault(schema["name"], schema)
        if schema.get("namespace"):
            named.setdefault(schema["namespace"] + "." + schema["name"], schema)
    if logical == "decimal":
        data = reader.take(schema["size"]) if kind == "fixed" else reader.bytes()
        return decimal_value(int.from_bytes(data, "big", signed=True), schema)
    if kind == "null":
        return None
    if kind == "boolean":
        return reader.take(1) == b"\x01"
    if kind in ("int", "long"):
        n = reader.long()
        if logical == "date":
            return T("Date", date_text(n))
        if logical in ("time-millis", "time-micros"):
            return T("LocalTime", time_text(n * 1000 if logical == "time-millis" else n))
        if logical and "timestamp" in logical:
            micros = n * 1000 if logical.endswith("millis") else n
            kind_ = "LocalDateTime" if logical.startswith("local") else "DateTime"
            return T(kind_, timestamp_text(micros, kind_ == "DateTime"))
        return n
    if kind == "float":
        f = struct.unpack("<f", reader.take(4))[0]
        return None if math.isnan(f) or math.isinf(f) else F32(f)
    if kind == "double":
        f = struct.unpack("<d", reader.take(8))[0]
        return None if math.isnan(f) or math.isinf(f) else F64(f)
    if kind == "bytes":
        return reader.bytes()
    if kind == "string":
        return reader.bytes().decode("utf-8")
    if kind == "enum":
        return schema["symbols"][reader.long()]
    if kind == "fixed":
        return reader.take(schema["size"])
    if kind == "record":
        return Obj((f["name"], decode(f["type"], reader, named)) for f in schema["fields"])
    if kind in ("array", "map"):
        items = []
        while True:
            count = reader.long()
            if count == 0:
                break
            if count < 0:
                count = -count
                reader.long()
            for _ in range(count):
                if kind == "array":
                    items.append(decode(schema["items"], reader, named))
                else:
                    key = reader.bytes().decode("utf-8")
                    items.append((key, decode(schema["values"], reader, named)))
        return items if kind == "array" else Obj(items)
    if kind == "union":
        return decode(schema[reader.long()], reader, named)
    raise ValueError(schema)


PRIMITIVES = ("null", "boolean", "int", "long", "float", "double", "bytes", "string")


def decode_container(data):
    """(schema, codec, values) of an object container file, checking its framing."""
    reader = Reader(data)
    if reader.take(4) != b"Obj\x01":
        raise ValueError("the file does not start with Obj 0x01")
    meta = {}
    while True:
        count = reader.long()
        if count == 0:
            break
        if count < 0:
            count = -count
            reader.long()
        for _ in range(count):
            key = reader.bytes().decode("utf-8")
            meta[key] = reader.bytes()
    sync = reader.take(16)
    schema = json.loads(meta["avro.schema"])
    codec = meta.get("avro.codec", b"null").decode()
    values, bodies = [], []
    while reader.pos < len(data):
        count = reader.long()
        body = reader.take(reader.long())
        if codec == "deflate":
            body = zlib.decompress(body, -15)
        elif codec != "null":
            raise ValueError(f"unexpected codec {codec}")
        bodies.append(body)
        block = Reader(body)
        for _ in range(count):
            values.append(decode(schema, block, {}))
        if block.pos != len(body):
            raise ValueError("a block has bytes after its values")
        if reader.take(16) != sync:
            raise ValueError("a block is not followed by the file's sync marker")
    return schema, codec, meta, values, b"".join(bodies)


# Kinds -----------------------------------------------------------------------------------


def avro_kinds():
    read_single = Kind("avro-read-value")
    read_files = {codec: Kind(f"avro-read-container-{codec}") for codec in ("null", "deflate", "snappy")}
    for index in range(COUNT):
        names = Names()
        schema = gen_schema(names)
        datum, model = gen_datum(schema, names)
        data = encode(schema, datum, names)
        resource = f"s{index}.avsc"
        text = json.dumps(schema)
        expr = read_expr(data, MIME, {"schemaUrl": resource})
        read_single.add(expr, expect_value(f"read of {data.hex()} with the schema {show(schema)}", model), {resource: text})

        for codec, kind in read_files.items():
            values = [gen_datum(schema, names) for _ in range(R.randint(0, 6))]
            file = container(text, [encode(schema, d, names) for d, _ in values], codec)
            what = f"read of a {codec} container ({len(values)} values, schema {show(schema)})"
            kind.add(read_expr(file, MIME, {}), expect_value(what, [m for _, m in values]))

    # Keep a value that would have rounded in a 28-digit decimal context.
    schema = {"type": "bytes", "logicalType": "decimal", "precision": 30, "scale": 28}
    data = encode(schema, 13577530814255485161866889077, Names())
    expr = read_expr(data, MIME, {"schemaUrl": "precise.avsc"})
    read_single.add(expr, expect_value("read an exact 29-digit decimal", Decimal("1.3577530814255485161866889077")),
                    {"precise.avsc": json.dumps(schema)})
    for kind in (read_single, *read_files.values()):
        kind.run()
    write_kinds()
    reject_kinds()


def write_kinds():
    """Lina writes; the decoder reads the container and finds the values."""
    write = Kind("avro-write")
    for index in range(COUNT):
        names = Names(writing=True)
        schema = gen_schema(names)
        resource = f"w{index}.avsc"
        many = base_type(schema) != "array" and R.random() < 0.5
        values = [gen_datum(schema, names)[1] for _ in range(R.randint(0, 4) if many else 1)]
        if not many and base_type(schema) != "array" and isinstance(values[0], list):
            many = True  # an array is written as one value per item
        value = values if many else values[0]
        call = f'write({lina(value)}, "{MIME}", {{schemaUrl: "{resource}"}})'
        expr = f"{{data: Binaries::toBase64({call}), same: {call} == {call}}}"

        def check(ok, got, schema=schema, values=values, value=value):
            what = f"write({show(value)}) with the schema {show(schema)}"
            if not ok:
                return False, f"{what} failed: {got}"
            if get(got, "same") is not True:
                return False, f"{what} gave different bytes the second time (5.15.3)"
            data = base64.b64decode(get(got, "data"))
            try:
                file_schema, codec, meta, decoded, _ = decode_container(data)
            except Exception as error:
                return False, f"{what} gave {data.hex()[:200]}, which does not decode: {error!r}"
            if codec != "null":
                return False, f"{what}: the container has the codec {codec}, expected null (5.15.3)"
            if meta.get("avro.schema") != json.dumps(file_schema, separators=(",", ":"), ensure_ascii=False).encode():
                return False, f"{what}: the file's schema {meta.get('avro.schema')!r} is not compact JSON (5.15.3)"
            want = [read_back(v) for v in values]
            return eq(want, decoded), f"{what} decodes to {show(decoded)}, expected {show(want)}"

        write.add(expr, check, {resource: json.dumps(schema)})
    write.run()


class WrittenNumber(Decimal):
    """The exact number supplied to Lina and the value its Avro type can store."""

    def __new__(cls, text, decoded):
        self = Decimal.__new__(cls, text)
        self.decoded = decoded
        return self


def written_integer(n, branches):
    # A writer chooses the first branch that fits, regardless of which
    # branch generated the input integer. Preserve the integer in the script.
    for branch in branches:
        if branch == "long" or (branch == "int" and -(2 ** 31) <= n < 2 ** 31):
            return n
        if branch == "float":
            return WrittenNumber(n, F32(struct.unpack("<f", struct.pack("<f", n))[0]))
        if branch == "double":
            return WrittenNumber(n, F64(float(n)))
    raise ValueError(f"{n} has no numeric branch in {branches}")


def shortest_single(value):
    for digits in range(1, 18):
        text = f"{value:.{digits}g}"
        try:
            if struct.unpack("<f", struct.pack("<f", float(text)))[0] == value:
                return text
        except OverflowError:  # rounded past the largest single
            pass
    return repr(value)


def read_back(v):
    if isinstance(v, WrittenNumber):
        return v.decoded
    if isinstance(v, Obj):
        return Obj((k, read_back(x)) for k, x in v)
    if isinstance(v, list):
        return [read_back(x) for x in v]
    return v


def reject_kinds():
    """Values that do not fit their schema, and input that is not Avro, are errors (5.15.2, 5.15.3)."""
    reject = Kind("avro-write-reject")
    cases = [
        ("int", 2 ** 31, "int"), ("int", -2 ** 31 - 1, "int"), ("long", 2 ** 63, "long"), ("int", Decimal("1.5"), "int"),
        ("int", "5", "int"), ("string", 5, "string"), ("bytes", "ab", "bytes"), ("boolean", 1, "boolean"),
        ("float", Decimal("1e39"), "float"), ("double", Decimal("1e309"), "double"), ("null", 0, "null"),
        ({"type": "enum", "name": "E", "symbols": ["A", "B"]}, "C", "C"),
        ({"type": "fixed", "name": "F", "size": 4}, b"abc", "F"),
        ({"type": "bytes", "logicalType": "decimal", "precision": 4, "scale": 2}, Decimal("1.234"), "1.234"),
        ({"type": "bytes", "logicalType": "decimal", "precision": 4, "scale": 2}, Decimal("123.4"), "123.4"),
        ({"type": "int", "logicalType": "date"}, "2020-01-01", "date"),
        ({"type": "long", "logicalType": "timestamp-millis"}, T("LocalDateTime", "2020-01-01T00:00:00"), "timestamp-millis"),
        ({"type": "long", "logicalType": "local-timestamp-micros"}, T("DateTime", "2020-01-01T00:00:00Z"), "local-timestamp-micros"),
        ({"type": "int", "logicalType": "time-millis"}, T("LocalTime", "10:00:00.0001"), "time-millis"),
        ({"type": "long", "logicalType": "time-micros"}, T("LocalTime", "10:00:00.0000001"), "time-micros"),
        ({"type": "long", "logicalType": "timestamp-millis"}, T("DateTime", "2020-01-01T00:00:00.0005Z"), "timestamp-millis"),
        ({"type": "long", "logicalType": "timestamp-micros"}, T("DateTime", "1960-01-01T00:00:00.0000005Z"), "timestamp-micros"),
        ({"type": "long", "logicalType": "local-timestamp-millis"}, T("LocalDateTime", "1969-12-31T23:59:59.9995"), "local-timestamp-millis"),
        ({"type": "record", "name": "R", "fields": [{"name": "a", "type": "int"}]}, Obj(), "a"),
        (["null", "int"], "x", "x"),
        ({"type": "record", "name": "R", "fields": [{"name": "a", "type": "int"}]}, Obj([("a", 1), ("b", 2)]), "b"),
        (["float", "string"], Decimal("3.5e38"), "union"),
    ]
    for schema, value, fragment in cases:
        resource = f"r{len(reject.cases)}.avsc"
        expr = f'write({lina(value)}, "{MIME}", {{schemaUrl: "{resource}"}})'
        reject.add(expr, expect_value(f"write({show(value)}) with the schema {show(schema)}", Err("")), {resource: json.dumps(schema)})

    # Defaults and unions on the writer: a missing field takes its default, or null.
    defaults = Kind("avro-write-defaults")
    schema = {"type": "record", "name": "R", "fields": [
        {"name": "a", "type": "int", "default": 7},
        {"name": "b", "type": ["null", "string"]},
        {"name": "c", "type": "string", "default": "x"},
        {"name": "d", "type": ["long", "double", "string"]},
    ]}

    def add_case(schema, value, datum):
        body = encode(schema, datum, Names())
        resource = f"d{len(defaults.cases)}.avsc"
        expr = f'Binaries::toBase64(write({lina(value)}, "{MIME}", {{schemaUrl: "{resource}"}}))'

        def check(data):
            if isinstance(data, Err):
                return False, f"write({show(value)}) with {show(schema)} failed: {data.fragment}"
            _, _, _, _, got = decode_container(data)
            return got == body, f"write({show(value)}) with {show(schema)} gave the data {got.hex()}, expected {body.hex()} (defaults, first union branch that fits)"

        defaults.add(expr, written(check), {resource: json.dumps(schema)})

    for d, branch in ((5, 0), (2 ** 40, 0), (Decimal("1.5"), 1), ("s", 2), (Decimal("1e300"), 1), (Decimal("-0.5"), 1)):
        value = Obj([("d", d)])
        datum = [7, (0, None), "x", (branch, float(d) if branch == 1 else d)]
        add_case(schema, value, datum)

    # Reordering a numeric union changes both the branch and its precision.
    for value, whole, real in ((867296807, "int", "float"), (2 ** 53 + 1, "long", "double")):
        add_case([whole, real], value, (0, value))
        add_case([real, whole], value, (0, float(value)))
    add_case(["int", "double", "long"], 2 ** 53 + 1, (1, float(2 ** 53 + 1)))

    # The largest single: 3.4028235E+38 is its shortest text and rounds to it,
    # and a number rounds to the nearest single once, not through a double.
    floats = Kind("avro-write-float-edges")
    for text, want in (("3.4028235E+38", "7f7fffff"), ("-3.4028235E+38", "ff7fffff"), ("3.40282356e38", "7f7fffff"),
                       ("1.00000005960464477550", "3f800001"), ("1E-46", "00000000"), ("1.401298464324817E-45", "00000001")):
        resource = f"f{len(floats.cases)}.avsc"
        expr = f'Binaries::toBase64(write({text}, "{MIME}", {{schemaUrl: "{resource}"}}))'

        def check(data, text=text, want=want):
            if isinstance(data, Err):
                return False, f"write({text}) as an Avro float failed: {data.fragment}"
            *_, body = decode_container(data)
            return body == bytes.fromhex(want)[::-1], f"write({text}) as an Avro float gave {body[::-1].hex()}, expected {want} (IEEE, rounded once)"

        floats.add(expr, written(check), {resource: '"float"'})

    # Single values: bytes after the value, a value cut short, and empty input.
    single = Kind("avro-read-bad")
    for schema, data, want in (("int", b"\x02\x00", Err("")), ("string", b"\x08ab", Err("")), ("null", b"", None),
                               ("long", b"\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01", Err("")),
                               ({"type": "fixed", "name": "F", "size": 2}, b"\x01", Err("")),
                               ("boolean", b"\x02", Err(""))):
        resource = f"b{len(single.cases)}.avsc"
        single.add(read_expr(data, MIME, {"schemaUrl": resource}), expect_value(f"read of {data.hex()} as {show(schema)}", want),
                   {resource: json.dumps(schema)})
    single.add(read_expr(b"", MIME, {}), expect_value("read of empty input without a schema", Err("empty")))
    for kind in (reject, defaults, floats, single):
        kind.run()
