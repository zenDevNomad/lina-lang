"""Protobuf (formats.md 5.16) against an encoder and decoder of the wire
format written from the Protocol Buffers encoding guide, with the
FileDescriptorSet that names the message types built here by hand from
descriptor.proto."""

import base64
import math
import struct
from datetime import datetime, timedelta, timezone
from decimal import Decimal

from harness import COUNT, F32, F64, Err, Kind, Obj, R, T, diff, eq, expect_value, fraction, get, lina, read_expr, show

MIME = "application/protobuf"
TEXT = "abcXYZ019 _-.,\"'\\/\t\n\x00\x7f\xe9€中\U0001F600"

# descriptor.proto field types
DOUBLE, FLOAT, INT64, UINT64, INT32, FIXED64, FIXED32, BOOL, STRING, GROUP, MESSAGE, BYTES, UINT32, ENUM, SFIXED32, SFIXED64, SINT32, SINT64 = range(1, 19)
SCALARS = [DOUBLE, FLOAT, INT64, UINT64, INT32, FIXED64, FIXED32, BOOL, STRING, BYTES, UINT32, SFIXED32, SFIXED64, SINT32, SINT64]
MAP_KEYS = [INT64, UINT64, INT32, FIXED64, FIXED32, BOOL, STRING, UINT32, SFIXED32, SFIXED64, SINT32, SINT64]
OPTIONAL, REQUIRED, REPEATED = 1, 2, 3
RANGES = {INT32: (-2 ** 31, 2 ** 31 - 1), SINT32: (-2 ** 31, 2 ** 31 - 1), SFIXED32: (-2 ** 31, 2 ** 31 - 1),
          INT64: (-2 ** 63, 2 ** 63 - 1), SINT64: (-2 ** 63, 2 ** 63 - 1), SFIXED64: (-2 ** 63, 2 ** 63 - 1),
          UINT32: (0, 2 ** 32 - 1), FIXED32: (0, 2 ** 32 - 1), UINT64: (0, 2 ** 64 - 1), FIXED64: (0, 2 ** 64 - 1)}
VARINT_TYPES = {INT32, INT64, UINT32, UINT64, SINT32, SINT64, BOOL, ENUM}
I32_TYPES = {FIXED32, SFIXED32, FLOAT}
I64_TYPES = {FIXED64, SFIXED64, DOUBLE}
TYPE_NAMES = {DOUBLE: "double", FLOAT: "float", INT64: "int64", UINT64: "uint64", INT32: "int32", FIXED64: "fixed64",
              FIXED32: "fixed32", BOOL: "bool", STRING: "string", BYTES: "bytes", UINT32: "uint32", SFIXED32: "sfixed32",
              SFIXED64: "sfixed64", SINT32: "sint32", SINT64: "sint64", ENUM: "enum", MESSAGE: "message", GROUP: "group"}


# Wire format -------------------------------------------------------------------------


def varint(n):
    n &= (1 << 64) - 1
    out = bytearray()
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)


def tag(number, wire):
    return varint(number << 3 | wire)


def ld(number, data):
    return tag(number, 2) + varint(len(data)) + data


def zigzag(n, bits):
    return (n << 1) ^ (n >> (bits - 1))


def scalar_bytes(kind, value):
    """The bytes of one scalar without its tag."""
    if kind in (INT32, INT64, UINT32, UINT64, ENUM):
        return varint(value)
    if kind == SINT32:
        return varint(zigzag(value, 32))
    if kind == SINT64:
        return varint(zigzag(value, 64))
    if kind == BOOL:
        return varint(1 if value else 0)
    if kind == FIXED32:
        return struct.pack("<I", value)
    if kind == SFIXED32:
        return struct.pack("<i", value)
    if kind == FLOAT:
        return struct.pack("<f", value)
    if kind == FIXED64:
        return struct.pack("<Q", value)
    if kind == SFIXED64:
        return struct.pack("<q", value)
    if kind == DOUBLE:
        return struct.pack("<d", value)
    raise ValueError(kind)


def wire_type(kind):
    if kind in VARINT_TYPES:
        return 0
    if kind in I64_TYPES:
        return 1
    if kind in I32_TYPES:
        return 5
    return 2


class Wire:
    def __init__(self, data):
        self.data = data
        self.pos = 0

    def varint(self):
        n, shift = 0, 0
        while True:
            if self.pos >= len(self.data):
                raise ValueError("a varint runs past the end")
            byte = self.data[self.pos]
            self.pos += 1
            n |= (byte & 0x7F) << shift
            shift += 7
            if not byte & 0x80:
                return n

    def take(self, n):
        if self.pos + n > len(self.data):
            raise ValueError("a field runs past the end")
        chunk = self.data[self.pos:self.pos + n]
        self.pos += n
        return chunk

    def records(self, end_group=None):
        """(number, wire type, payload) until the end, or the end of a group."""
        while self.pos < len(self.data):
            key = self.varint()
            number, wire = key >> 3, key & 7
            if wire == 0:
                yield number, 0, self.varint()
            elif wire == 1:
                yield number, 1, self.take(8)
            elif wire == 5:
                yield number, 5, self.take(4)
            elif wire == 2:
                yield number, 2, self.take(self.varint())
            elif wire == 3:
                start = self.pos
                inner = list(self.records(end_group=number))
                yield number, 3, (self.data[start:self.pos], inner)
            elif wire == 4:
                if number != end_group:
                    raise ValueError(f"an unmatched end of group {number}")
                return
            else:
                raise ValueError(f"wire type {wire}")
        if end_group is not None:
            raise ValueError("a group has no end")


def scalar_value(kind, wire, payload):
    """The value of one scalar record."""
    if kind in (INT32, INT64, ENUM):
        bits = 64
        v = payload - (1 << 64) if payload >= 1 << 63 else payload
        if kind == INT32:
            v = (payload & 0xFFFFFFFF) - (1 << 32) if payload & 0x80000000 else payload & 0xFFFFFFFF
        return v
    if kind in (UINT32, UINT64):
        return payload & (0xFFFFFFFF if kind == UINT32 else (1 << 64) - 1)
    if kind in (SINT32, SINT64):
        return (payload >> 1) ^ -(payload & 1)
    if kind == BOOL:
        return payload != 0
    fmt = {FIXED32: "<I", SFIXED32: "<i", FLOAT: "<f", FIXED64: "<Q", SFIXED64: "<q", DOUBLE: "<d"}[kind]
    v = struct.unpack(fmt, payload)[0]
    return F32(v) if kind == FLOAT else F64(v) if kind == DOUBLE else v


# Descriptors --------------------------------------------------------------------------


class Field:
    def __init__(self, name, number, kind, label=OPTIONAL, type_name=None, packed=None, oneof=None, proto3_optional=False):
        self.name, self.number, self.kind, self.label = name, number, kind, label
        self.type_name, self.packed, self.oneof, self.proto3_optional = type_name, packed, oneof, proto3_optional


class Message:
    def __init__(self, name, fields=(), nested=(), oneofs=(), map_entry=False):
        self.name = name
        self.fields = list(fields)
        self.nested = list(nested)
        self.oneofs = list(oneofs)
        self.map_entry = map_entry


class Enum:
    def __init__(self, name, values):
        self.name = name
        self.values = values  # [(name, number)]


class File:
    def __init__(self, name, package, syntax, messages=(), enums=(), deps=()):
        self.name, self.package, self.syntax = name, package, syntax
        self.messages, self.enums, self.deps = list(messages), list(enums), list(deps)


def encode_field(f):
    out = ld(1, f.name.encode()) + tag(3, 0) + varint(f.number) + tag(4, 0) + varint(f.label) + tag(5, 0) + varint(f.kind)
    if f.type_name:
        out += ld(6, f.type_name.encode())
    if f.packed is not None:
        out += ld(8, tag(2, 0) + varint(1 if f.packed else 0))
    if f.oneof is not None:
        out += tag(9, 0) + varint(f.oneof)
    if f.proto3_optional:
        out += tag(17, 0) + varint(1)
    return out


def encode_message_type(m):
    out = ld(1, m.name.encode())
    for f in m.fields:
        out += ld(2, encode_field(f))
    for n in m.nested:
        out += ld(3, encode_message_type(n))
    if m.map_entry:
        out += ld(7, tag(7, 0) + varint(1))
    for o in m.oneofs:
        out += ld(8, ld(1, o.encode()))
    return out


def encode_enum(e):
    return ld(1, e.name.encode()) + b"".join(ld(2, ld(1, n.encode()) + tag(2, 0) + varint(v)) for n, v in e.values)


def encode_file(f):
    out = ld(1, f.name.encode()) + ld(2, f.package.encode())
    for d in f.deps:
        out += ld(3, d.encode())
    for m in f.messages:
        out += ld(4, encode_message_type(m))
    for e in f.enums:
        out += ld(5, encode_enum(e))
    if f.syntax != "proto2" or R.random() < 0.5:
        out += ld(12, f.syntax.encode())
    return out


def descriptor_set(files):
    return b"".join(ld(1, encode_file(f)) for f in files)


# Random schemas -----------------------------------------------------------------------


class Schema:
    """The types of one file `t.proto`, package `t`, and lookups by full name."""

    def __init__(self, syntax):
        self.syntax = syntax
        self.messages = {}  # full name -> Message
        self.enums = {}
        self.top = []
        self.top_enums = []
        self.count = 0

    def fresh(self, prefix):
        self.count += 1
        return f"{prefix}{self.count}"

    def proto3(self):
        return self.syntax == "proto3"


def gen_enum(schema):
    name = schema.fresh("E")
    numbers = R.sample(range(-3, 40), R.randint(1, 5))
    if schema.proto3() or R.random() < 0.5:
        numbers = [0] + [n for n in numbers if n != 0]
    e = Enum(name, [(f"{name}_V{n}".replace("-", "M"), n) for n in numbers])
    schema.enums[f".t.{name}"] = e
    schema.top_enums.append(e)
    return f".t.{name}"


def gen_message(schema, depth=0, name=None, nested_in=None):
    name = name or schema.fresh("M")
    full = f"{nested_in}.{name}" if nested_in else f".t.{name}"
    m = Message(name)
    schema.messages[full] = m
    # Descriptors for successful reads and writes must stay outside
    # Protobuf's reserved range. Test both sides of that range below.
    numbers = R.sample(list(range(1, 30)) + [536870911, 1000, 18999, 20000], R.randint(0, 7))
    oneof_count = 0
    for i, number in enumerate(numbers):
        fname = f"f{i}_{R.choice('abcxyz')}"
        roll = R.random()
        if roll < 0.55:
            f = Field(fname, number, R.choice(SCALARS))
        elif roll < 0.65:
            f = Field(fname, number, ENUM, type_name=gen_enum(schema))
        elif roll < 0.75 and depth < 2:
            f = Field(fname, number, MESSAGE, type_name=gen_message(schema, depth + 1))
        elif roll < 0.85 and depth < 2:
            entry = Message(f"F{i}Entry", map_entry=True)
            value_kind = R.choice(SCALARS + [ENUM, MESSAGE])
            entry.fields = [Field("key", 1, R.choice(MAP_KEYS)), Field("value", 2, value_kind)]
            if value_kind == ENUM:
                entry.fields[1].type_name = gen_enum(schema)
            elif value_kind == MESSAGE:
                entry.fields[1].type_name = gen_message(schema, depth + 1)
            m.nested.append(entry)
            schema.messages[f"{full}.F{i}Entry"] = entry
            f = Field(fname, number, MESSAGE, REPEATED, f"{full}.F{i}Entry")
        elif roll < 0.9 and depth < 2 and not schema.proto3():
            sub = gen_message(schema, depth + 1, f"G{i}x", full)
            m.nested.append(schema.messages[sub])
            f = Field(f"g{i}x", number, GROUP, R.choice([OPTIONAL, REPEATED]), f"{full}.G{i}x")
        else:
            f = Field(fname, number, R.choice(SCALARS))
        if f.label == OPTIONAL and f.kind != GROUP:
            roll = R.random()
            if roll < 0.3:
                f.label = REPEATED
                if f.kind not in (STRING, BYTES, MESSAGE) and R.random() < 0.5:
                    f.packed = R.random() < 0.5
            elif roll < 0.4 and not schema.proto3() and f.kind != MESSAGE:
                f.label = REQUIRED
            elif roll < 0.55:
                if schema.proto3() and R.random() < 0.5:
                    f.proto3_optional = True
                    m.oneofs.append(f"_{fname}")
                    f.oneof = len(m.oneofs) - 1
                else:
                    if oneof_count == 0:
                        m.oneofs.append(f"choice{len(m.oneofs)}")
                        oneof_count = len(m.oneofs)
                    f.oneof = oneof_count - 1
        m.fields.append(f)
    # Synthetic oneofs come after the real ones in descriptor.proto's rules.
    real = [i for i, o in enumerate(m.oneofs) if not o.startswith("_")]
    order = real + [i for i in range(len(m.oneofs)) if i not in real]
    remap = {old: new for new, old in enumerate(order)}
    m.oneofs = [m.oneofs[i] for i in order]
    for f in m.fields:
        if f.oneof is not None:
            f.oneof = remap[f.oneof]
    if not nested_in:
        schema.top.append(m)
    return full


def packed(field, schema):
    """Whether the writer packs a repeated scalar field (5.16.3)."""
    if field.kind in (STRING, BYTES, MESSAGE, GROUP):
        return False
    if field.packed is not None:
        return field.packed
    return schema.proto3()


def has_presence(field, schema, message):
    return (not schema.proto3() or field.proto3_optional or field.oneof is not None or field.kind in (MESSAGE, GROUP)) and field.label != REPEATED


# Values ---------------------------------------------------------------------------------

SPECIAL = [False]


def gen_scalar(kind, schema=None, type_name=None, unknown_enum=False):
    if kind in RANGES:
        lo, hi = RANGES[kind]
        roll = R.random()
        if roll < 0.25:
            return R.choice([lo, hi, 0, 1, max(lo, -1), 127, 128])
        if roll < 0.6:
            return R.randint(max(lo, -300), 300)
        return R.randint(lo, hi)
    if kind == BOOL:
        return R.random() < 0.5
    if kind == STRING:
        return "".join(R.choice(TEXT) for _ in range(R.randint(0, 6)))
    if kind == BYTES:
        return R.randbytes(R.randint(0, 6))
    if kind in (FLOAT, DOUBLE):
        if R.random() < 0.4:
            f = round(R.uniform(-1000, 1000), R.randint(0, 4))
        else:
            f = math.inf
            while math.isinf(f) or math.isnan(f):
                f = struct.unpack("<f" if kind == FLOAT else "<d", R.randbytes(4 if kind == FLOAT else 8))[0]
        return struct.unpack("<f", struct.pack("<f", f))[0] if kind == FLOAT else f
    if kind == ENUM:
        e = schema.enums[type_name]
        if unknown_enum and R.random() < 0.15:
            known = {n for _, n in e.values}
            return R.choice([n for n in range(-5, 50) if n not in known])
        return R.choice(e.values)[1]
    raise ValueError(kind)


def is_default(kind, value):
    return value in (0, False, "", b"") and not isinstance(value, Obj) or (kind in (FLOAT, DOUBLE) and value == 0)


def scalar_model(field, value, schema):
    if field.kind == ENUM:
        names = {n: name for name, n in schema.enums[field.type_name].values}
        return names.get(value, value)
    if field.kind == FLOAT:
        return F32(value)
    if field.kind == DOUBLE:
        return F64(value)
    return value


def strip_defaults(schema, full, model):
    """What the writer writes of a value: no nulls, no proto3 defaults without presence (5.16.3)."""
    m = schema.messages[full]
    out = Obj()
    for f in m.fields:
        if not any(k == f.name for k, _ in model):
            continue
        v = get(model, f.name)
        if v is None or (f.label == REPEATED and not v):
            continue
        target = schema.messages.get(f.type_name)
        if target and target.map_entry and target.fields[1].kind == MESSAGE:
            v = Obj((k, strip_defaults(schema, target.fields[1].type_name, x)) for k, x in v)
        elif f.kind in (MESSAGE, GROUP) and not (target and target.map_entry):
            v = [strip_defaults(schema, f.type_name, x) for x in v] if f.label == REPEATED else strip_defaults(schema, f.type_name, v)
        elif f.label != REPEATED and not has_presence(f, schema, m):
            raw = v.value if isinstance(v, F32) else v
            if f.kind == ENUM:
                raw = dict(schema.enums[f.type_name].values).get(v, v)
            if is_default(f.kind, raw):
                continue
        out.append((f.name, v))
    return out


def gen_message_value(schema, full, reading, depth=0):
    """(records, model): `records` lists (field, value) in wire order, where value
    is a scalar, a nested (records, model) pair or, for maps, (key, value) pairs."""
    m = schema.messages[full]
    chosen = {}
    used_oneofs = set()
    for f in m.fields:
        if f.oneof is not None and not (schema.proto3() and f.proto3_optional):
            if f.oneof in used_oneofs or R.random() < 0.5:
                continue
        if f.label != REQUIRED and R.random() < 0.3:
            continue
        if f.oneof is not None:
            used_oneofs.add(f.oneof)
        chosen[f.name] = gen_field_value(schema, f, m, reading, depth)
    for f in m.fields:  # drop proto3 defaults without presence: they are never on the wire
        if reading and f.name in chosen and f.label != REPEATED and not has_presence(f, schema, m) and is_default(f.kind, chosen[f.name][0]):
            del chosen[f.name]
    for f in m.fields:  # an empty repeated field or map is not on the wire
        if reading and f.name in chosen and f.label == REPEATED and not chosen[f.name][1]:
            del chosen[f.name]
    model = Obj((f.name, chosen[f.name][1]) for f in m.fields if f.name in chosen)
    return chosen, model


def gen_field_value(schema, f, m, reading, depth):
    """(wire value, model) of one field."""
    target = schema.messages.get(f.type_name)
    if target is not None and target.map_entry:
        key_f, value_f = target.fields
        entries, model = [], Obj()
        keys = []
        for _ in range(R.randint(0, 3)):
            # The default key is common, as encoders leave it off the wire.
            k = default_of(key_f) if R.random() < 0.2 else gen_scalar(key_f.kind)
            if k in keys and not reading:
                continue
            v = single_value(schema, value_f, reading, depth)
            entries.append((k, v))
            key_text = ("true" if k else "false") if key_f.kind == BOOL else str(k)
            if k in keys:
                # A repeated key keeps its last value, in the place of its first (5.16.2).
                model[keys.index(k)] = (key_text, v[1])
            else:
                keys.append(k)
                model.append((key_text, v[1]))
        return entries, model
    if f.label == REPEATED:
        items = [single_value(schema, f, reading, depth) for _ in range(R.randint(0, 4))]
        return items, [v[1] for v in items]
    return single_value(schema, f, reading, depth)


def single_value(schema, f, reading, depth):
    if f.kind in (MESSAGE, GROUP):
        records, model = gen_message_value(schema, f.type_name, reading, depth + 1)
        return records, model
    value = gen_scalar(f.kind, schema, f.type_name, unknown_enum=reading)
    return value, scalar_model(f, value, schema)


def encode_message(schema, full, chosen, unknown=True, shuffle=True):
    """Wire bytes for the chosen fields, in a random order, sometimes packed
    differently than declared, with unknown fields and repeated scalars."""
    m = schema.messages[full]
    parts = []
    for f in m.fields:
        if f.name not in chosen:
            continue
        value = chosen[f.name][0]
        target = schema.messages.get(f.type_name)
        if target is not None and target.map_entry:
            key_f, value_f = target.fields
            parts.append([ld(f.number, encode_entry(schema, key_f, value_f, k, v)) for k, v in value])
        elif f.label == REPEATED:
            if f.kind in SCALARS + [ENUM] and f.kind not in (STRING, BYTES) and value and R.random() < 0.5:
                parts.append([ld(f.number, b"".join(scalar_bytes(f.kind, v[0]) for v in value))])
            else:
                parts.append([encode_one(schema, f, f.number, v) for v in value])
        else:
            records = []
            if f.kind not in (MESSAGE, GROUP) and R.random() < 0.15:
                # An earlier value of the same field: the last one wins (5.16.2).
                records.append(encode_one(schema, f, f.number, (gen_scalar(f.kind, schema, f.type_name), None)))
            records.append(encode_one(schema, f, f.number, chosen[f.name]))
            parts.append(records)
    if unknown and R.random() < 0.4:
        number = R.choice([50, 99, 12345])
        parts.append([R.choice([tag(number, 0) + varint(R.getrandbits(40)), tag(number, 1) + R.randbytes(8),
                                tag(number, 5) + R.randbytes(4), ld(number, R.randbytes(3)),
                                tag(number, 3) + tag(1, 0) + varint(5) + tag(number, 4)])])
    if shuffle:
        R.shuffle(parts)  # records of different fields in any order; one field's stay in order
    return b"".join(b"".join(p) for p in parts)


def encode_entry(schema, key_f, value_f, k, v):
    """A map entry. A key or value at its type's default may be left out,
    and is then read as that default (5.16.2)."""
    out = b""
    if not (is_default_raw(schema, key_f, k) and R.random() < 0.6):
        out += encode_one(schema, key_f, 1, (k, None))
    if not (is_default_raw(schema, value_f, v[0]) and R.random() < 0.6):
        out += encode_one(schema, value_f, 2, v)
    return out


def is_default_raw(schema, f, raw):
    """Whether a wire value is its field's default: a message without
    fields, an enum's first value, zero (not -0.0), false or empty."""
    if f.kind == MESSAGE:
        return not raw
    if f.kind == ENUM:
        return raw == schema.enums[f.type_name].values[0][1]
    if f.kind in (FLOAT, DOUBLE):
        return raw == 0 and math.copysign(1, raw) > 0
    return is_default(f.kind, raw)


def encode_one(schema, f, number, value):
    v = value[0]
    if f.kind == MESSAGE:
        return ld(number, encode_message(schema, f.type_name, v))
    if f.kind == GROUP:
        return tag(number, 3) + encode_message(schema, f.type_name, v) + tag(number, 4)
    if f.kind in (STRING, BYTES):
        return ld(number, v.encode() if isinstance(v, str) else v)
    return tag(number, wire_type(f.kind)) + scalar_bytes(f.kind, v)


# Decoding what Lina writes, checking the writer's rules ----------------------------------------


def decode_message(schema, full, data, path="$"):
    """The model of a message Lina wrote; raises ValueError where the bytes break 5.16.3."""
    m = schema.messages[full]
    by_number = {f.number: f for f in m.fields}
    values = {}
    last = 0
    reader = Wire(data)
    seen = []
    for number, wire, payload in reader.records():
        f = by_number.get(number)
        if f is None:
            raise ValueError(f"{path}: an unknown field {number}")
        if number < last:
            raise ValueError(f"{path}: field {number} after field {last}; fields go in field-number order")
        if number != last and number in seen:
            raise ValueError(f"{path}: field {number} is split")
        seen.append(number)
        last = number
        target = schema.messages.get(f.type_name)
        if target is not None and target.map_entry:
            key_f, value_f = target.fields
            entry = {n: (w, p) for n, w, p in Wire(payload).records()}
            k = field_value(schema, key_f, *entry[1], path) if 1 in entry else default_of(key_f)
            v = field_value(schema, value_f, *entry[2], path) if 2 in entry else default_model(schema, value_f)
            key_text = ("true" if k else "false") if key_f.kind == BOOL else str(k)
            values.setdefault(f.name, Obj()).append((key_text, v))
        elif f.label == REPEATED:
            if wire == 2 and f.kind not in (STRING, BYTES, MESSAGE):
                if not packed(f, schema):
                    raise ValueError(f"{path}.{f.name}: packed, but the field is not packed (5.16.3)")
                inner = Wire(payload)
                while inner.pos < len(payload):
                    if f.kind in VARINT_TYPES:
                        raw = inner.varint()
                    else:
                        raw = inner.take(8 if f.kind in I64_TYPES else 4)
                    values.setdefault(f.name, []).append(model_of(schema, f, scalar_value(f.kind, wire_type(f.kind), raw)))
            else:
                if packed(f, schema):
                    raise ValueError(f"{path}.{f.name}: not packed, but the field is packed (5.16.3)")
                values.setdefault(f.name, []).append(field_value(schema, f, wire, payload, path))
        else:
            if f.name in values:
                raise ValueError(f"{path}.{f.name}: written twice")
            value = field_value(schema, f, wire, payload, path)
            if not has_presence(f, schema, m) and is_default(f.kind, value if not isinstance(value, F32) else value.value):
                raise ValueError(f"{path}.{f.name}: a proto3 field at its default is written (5.16.3)")
            values[f.name] = value
    return Obj((f.name, values[f.name]) for f in m.fields if f.name in values)


def default_of(f):
    return {BOOL: False, STRING: "", BYTES: b""}.get(f.kind, 0)


def default_model(schema, f):
    if f.kind == MESSAGE:
        return Obj()
    if f.kind == ENUM:
        return scalar_model(f, schema.enums[f.type_name].values[0][1], schema)
    return scalar_model(f, default_of(f), schema)


def model_of(schema, f, raw):
    if f.kind == ENUM:
        return scalar_model(f, raw, schema)
    return raw


def field_value(schema, f, wire, payload, path):
    if f.kind == MESSAGE:
        return decode_message(schema, f.type_name, payload, f"{path}.{f.name}")
    if f.kind == GROUP:
        if wire != 3:
            raise ValueError(f"{path}.{f.name}: a group written with wire type {wire}")
        return decode_message(schema, f.type_name, payload[0][:-len(tag(f.number, 4))], f"{path}.{f.name}")
    if f.kind == STRING:
        return payload.decode("utf-8")
    if f.kind == BYTES:
        return payload
    if wire != wire_type(f.kind):
        raise ValueError(f"{path}.{f.name}: wire type {wire} for a {TYPE_NAMES[f.kind]}")
    return model_of(schema, f, scalar_value(f.kind, wire, payload))


# Kinds -------------------------------------------------------------------------------------------


def files_for(schema):
    return [File("t.proto", "t", schema.syntax, schema.top, schema.top_enums)]


def protobuf_kinds():
    read = Kind("protobuf-read")
    for index in range(COUNT):
        schema = Schema(R.choice(["proto2", "proto3"]))
        root = gen_message(schema)
        chosen, model = gen_message_value(schema, root, reading=True)
        data = encode_message(schema, root, chosen)
        resource = f"p{index}.desc"
        expr = read_expr(data, MIME, {"descriptorUrl": resource, "messageType": root.lstrip(".") if R.random() < 0.5 else root})
        read.add(expr, expect_value(f"read of {data.hex()[:300]} as {root} ({schema.syntax})", model),
                 {resource: descriptor_set(files_for(schema))})
    read.run()

    write = Kind("protobuf-write")
    for index in range(COUNT):
        schema = Schema(R.choice(["proto2", "proto3"]))
        root = gen_message(schema)
        _, given = gen_message_value(schema, root, reading=False)
        model = strip_defaults(schema, root, given)
        value = written_value(given)
        absent = [f.name for f in schema.messages[root].fields if not any(k == f.name for k, _ in value)]
        if absent and R.random() < 0.3:
            value.append((R.choice(absent), None))  # null values are not written
        resource = f"q{index}.desc"
        expr = f'Binaries::toBase64(write({lina(value)}, "{MIME}", {{descriptorUrl: "{resource}", messageType: "{root[1:]}"}}))'

        def check(ok, got, schema=schema, root=root, value=value, model=model):
            what = f"write({show(value)}) as {root} ({schema.syntax})"
            if not ok:
                return False, f"{what} failed: {got}"
            data = base64.b64decode(got)
            try:
                decoded = decode_message(schema, root, data)
            except Exception as error:
                return False, f"{what} gave {data.hex()[:300]}: {error}"
            return eq(model, decoded), f"{what} decodes to {show(decoded)}, expected {show(model)}; {diff(model, decoded)}"

        write.add(expr, check, {resource: descriptor_set(files_for(schema))})
    write.run()
    reject_kinds()
    well_known_kinds()


def written_value(model, shuffle=True):
    """The value given to the writer for a model: floats as their shortest text,
    the message's own keys in a shuffled order (fields go by number)."""
    if isinstance(model, F32):
        return Decimal(repr(model.value) if type(model) is F64 else shortest_single(model.value))
    if isinstance(model, Obj):
        items = [(k, written_value(v, False)) for k, v in model]
        if shuffle:
            R.shuffle(items)
        return Obj(items)
    if isinstance(model, list):
        return [written_value(v, False) for v in model]
    return model


def shortest_single(value):
    for digits in range(1, 18):
        text = f"{value:.{digits}g}"
        if struct.unpack("<f", struct.pack("<f", float(text)))[0] == value:
            return text
    return repr(value)


def reject_kinds():
    """Values of the wrong type or range, and unknown keys, are errors (5.16.3)."""
    reject = Kind("protobuf-write-reject")
    m = Message("R", [Field("i64", 1, INT64), Field("s", 2, STRING), Field("u32", 3, UINT32), Field("f", 4, FLOAT),
                      Field("b", 5, BOOL), Field("by", 6, BYTES), Field("e", 7, ENUM, type_name=".t.E"),
                      Field("i32", 8, INT32), Field("d", 9, DOUBLE)])
    e = Enum("E", [("ZERO", 0), ("ONE", 1)])
    desc = descriptor_set([File("t.proto", "t", "proto3", [m], [e])])
    for key, value in (("i64", "5"), ("s", 5), ("u32", -1), ("u32", 2 ** 32), ("i64", 2 ** 63), ("i32", Decimal("1.5")),
                       ("f", Decimal("3.5e38")), ("d", Decimal("1e309")), ("b", 1), ("by", "x"), ("e", "TWO"), ("nope", 1)):
        value_expr = lina(Obj([(key, value)]))
        reject.add(f'write({value_expr}, "{MIME}", {{descriptorUrl: "r.desc", messageType: "t.R"}})',
                   expect_value(f"write({value_expr}) as t.R", Err("")), {"r.desc": desc})
    # The largest float is within range; numbers round to a float once.
    edges = Kind("protobuf-write-float-edges")
    for text, want in (("3.4028235E+38", "7f7fffff"), ("1.00000005960464477550", "3f800001")):
        expr = f'Binaries::toBase64(write({{f: {text}}}, "{MIME}", {{descriptorUrl: "r.desc", messageType: "t.R"}}))'

        def check(ok, got, text=text, want=want):
            if not ok:
                return False, f"write({{f: {text}}}) failed: {got}"
            data = base64.b64decode(got)
            return data == bytes([0x25]) + bytes.fromhex(want)[::-1], f"write({{f: {text}}}) gave {data.hex()}, expected 25{bytes.fromhex(want)[::-1].hex()}"

        edges.add(expr, check, {"r.desc": desc})
    reject.run()
    edges.run()

    numbers = Kind("protobuf-field-numbers")
    for syntax in ("proto2", "proto3"):
        for number in (18999, 19000, 19999, 20000):
            message = Message("M", [Field("v", number, INT32)])
            resource = f"{syntax}-{number}.desc"
            files = {resource: descriptor_set([File("t.proto", "t", syntax, [message])])}
            reserved = 19000 <= number <= 19999
            data = tag(number, 0) + varint(7)
            # Unknown tags are skipped, even when a descriptor would be
            # forbidden from declaring them as ordinary message fields.
            unknown = tag(19000, 0) + varint(3) + tag(19999, 0) + varint(4)
            expr = read_expr(unknown + data, MIME, {"descriptorUrl": resource, "messageType": "t.M"})
            expected = Err("reserved") if reserved else Obj([("v", 7)])
            numbers.add(expr, expect_value(f"{syntax} read field {number}", expected), files)
            expr = f'Binaries::toBase64(write({{v: 7}}, "{MIME}", {{descriptorUrl: "{resource}", messageType: "t.M"}}))'
            expected = Err("reserved") if reserved else base64.b64encode(data).decode("ascii")
            numbers.add(expr, expect_value(f"{syntax} write field {number}", expected), files)
    numbers.run()


# Well-known types ------------------------------------------------------------------------------------

WKT_WRAPPERS = [("DoubleValue", DOUBLE), ("FloatValue", FLOAT), ("Int64Value", INT64), ("UInt64Value", UINT64),
                ("Int32Value", INT32), ("UInt32Value", UINT32), ("BoolValue", BOOL), ("StringValue", STRING),
                ("BytesValue", BYTES)]


def wkt_files():
    files = [
        File("google/protobuf/timestamp.proto", "google.protobuf", "proto3",
             [Message("Timestamp", [Field("seconds", 1, INT64), Field("nanos", 2, INT32)])]),
        File("google/protobuf/duration.proto", "google.protobuf", "proto3",
             [Message("Duration", [Field("seconds", 1, INT64), Field("nanos", 2, INT32)])]),
        File("google/protobuf/wrappers.proto", "google.protobuf", "proto3",
             [Message(name, [Field("value", 1, kind)]) for name, kind in WKT_WRAPPERS]),
        File("google/protobuf/empty.proto", "google.protobuf", "proto3", [Message("Empty")]),
        File("google/protobuf/struct.proto", "google.protobuf", "proto3", [
            Message("Struct", [Field("fields", 1, MESSAGE, REPEATED, ".google.protobuf.Struct.FieldsEntry")],
                    [Message("FieldsEntry", [Field("key", 1, STRING), Field("value", 2, MESSAGE, type_name=".google.protobuf.Value")], map_entry=True)]),
            Message("Value", [Field("null_value", 1, ENUM, type_name=".google.protobuf.NullValue", oneof=0),
                              Field("number_value", 2, DOUBLE, oneof=0), Field("string_value", 3, STRING, oneof=0),
                              Field("bool_value", 4, BOOL, oneof=0), Field("struct_value", 5, MESSAGE, type_name=".google.protobuf.Struct", oneof=0),
                              Field("list_value", 6, MESSAGE, type_name=".google.protobuf.ListValue", oneof=0)], oneofs=["kind"]),
            Message("ListValue", [Field("values", 1, MESSAGE, REPEATED, ".google.protobuf.Value")]),
        ], [Enum("NullValue", [("NULL_VALUE", 0)])]),
    ]
    fields = [Field("ts", 1, MESSAGE, type_name=".google.protobuf.Timestamp"),
              Field("du", 2, MESSAGE, type_name=".google.protobuf.Duration"),
              Field("st", 3, MESSAGE, type_name=".google.protobuf.Struct"),
              Field("va", 4, MESSAGE, type_name=".google.protobuf.Value"),
              Field("li", 5, MESSAGE, type_name=".google.protobuf.ListValue"),
              Field("em", 6, MESSAGE, type_name=".google.protobuf.Empty"),
              Field("tss", 7, MESSAGE, REPEATED, ".google.protobuf.Timestamp")]
    fields += [Field(f"w{i}", 10 + i, MESSAGE, type_name=f".google.protobuf.{name}") for i, (name, _) in enumerate(WKT_WRAPPERS)]
    files.append(File("w.proto", "t", "proto3", [Message("W", fields)], deps=[f.name for f in files]))
    return files


EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)


def gen_timestamp():
    seconds = R.choice([0, -1, R.randint(-62135596800, 253402300799), R.randint(-10 ** 9, 2 * 10 ** 9)])
    nanos = R.choice([0, R.randrange(10 ** 9), R.randrange(1000) * 10 ** 6])
    w = EPOCH + timedelta(seconds=seconds)
    text = f"{w.year:04d}-{w.month:02d}-{w.day:02d}T{w.hour:02d}:{w.minute:02d}:{w.second:02d}"
    return (seconds, nanos), T("DateTime", text + fraction(f"{nanos:09d}") + "Z")


def gen_duration():
    """Durations of hours, minutes and seconds, the same sign throughout."""
    seconds = R.choice([0, R.randint(0, 100000), R.randint(0, 10 ** 7)])
    nanos = R.choice([0, R.randrange(10 ** 9)])
    sign = R.choice([1, -1]) if seconds or nanos else 1
    h, rest = divmod(seconds, 3600)
    mi, s = divmod(rest, 60)
    # Lina writes a negative period with a sign on every part: PT-1H-2M-3.5S.
    minus = "-" if sign < 0 else ""
    text = "PT" + (f"{minus}{h}H" if h else "") + (f"{minus}{mi}M" if mi else "") + (f"{minus}{s}{fraction(f'{nanos:09d}')}S" if s or nanos or not (h or mi) else "")
    return (sign * seconds, sign * nanos), T("Period", text)


def gen_json_value(depth=0):
    """(Value message bytes, model)."""
    roll = R.random()
    if roll < 0.15:
        return tag(1, 0) + varint(0), None
    if roll < 0.35:
        f = R.choice([0.0, 1.5, -2.0, R.uniform(-1e6, 1e6)])
        return tag(2, 1) + struct.pack("<d", f), F64(f)
    if roll < 0.55:
        s = "".join(R.choice(TEXT) for _ in range(R.randint(0, 5)))
        return ld(3, s.encode()), s
    if roll < 0.7:
        b = R.random() < 0.5
        return tag(4, 0) + varint(int(b)), b
    if roll < 0.85 and depth < 2:
        data, model = gen_struct(depth + 1)
        return ld(5, data), model
    if depth < 2:
        data, model = gen_list(depth + 1)
        return ld(6, data), model
    return tag(4, 0) + varint(1), True


def gen_struct(depth=0):
    data, model = b"", Obj()
    for key in dict.fromkeys("".join(R.choice("abcxyz_ ") for _ in range(R.randint(0, 4))) for _ in range(R.randint(0, 3))):
        value, vmodel = gen_json_value(depth)
        data += ld(1, ld(1, key.encode()) + ld(2, value))
        model.append((key, vmodel))
    return data, model


def gen_list(depth=0):
    items = [gen_json_value(depth) for _ in range(R.randint(0, 3))]
    return b"".join(ld(1, d) for d, _ in items), [m for _, m in items]


def well_known_kinds():
    desc = descriptor_set(wkt_files())
    read = Kind("protobuf-read-well-known")
    write = Kind("protobuf-write-well-known")
    for _ in range(COUNT):
        parts, model = [], Obj()
        (s, n), ts = gen_timestamp()
        if R.random() < 0.7:
            parts.append(ld(1, (tag(1, 0) + varint(s) if s else b"") + (tag(2, 0) + varint(n) if n else b"")))
            model.append(("ts", ts))
        (s, n), du = gen_duration()
        if R.random() < 0.6:
            parts.append(ld(2, (tag(1, 0) + varint(s) if s else b"") + (tag(2, 0) + varint(n) if n else b"")))
            model.append(("du", du))
        if R.random() < 0.6:
            data, m = gen_struct()
            parts.append(ld(3, data))
            model.append(("st", m))
        if R.random() < 0.6:
            data, m = gen_json_value()
            parts.append(ld(4, data))
            model.append(("va", m))
        if R.random() < 0.5:
            data, m = gen_list()
            parts.append(ld(5, data))
            model.append(("li", m))
        if R.random() < 0.3:
            parts.append(ld(6, b""))
            model.append(("em", Obj()))
        stamps = [gen_timestamp() for _ in range(R.randint(0, 2))]
        for (s, n), _ in stamps:
            parts.append(ld(7, tag(1, 0) + varint(s) + tag(2, 0) + varint(n)))
        if stamps:
            model.append(("tss", [t for _, t in stamps]))
        for i, (name, kind) in enumerate(WKT_WRAPPERS):
            if R.random() < 0.4:
                v = gen_scalar(kind)
                inner = b"" if is_default(kind, v) else encode_one(None, Field("value", 1, kind), 1, (v, None))
                parts.append(ld(10 + i, inner))
                model.append((f"w{i}", F32(v) if kind == FLOAT else F64(v) if kind == DOUBLE else v))
        data = b"".join(parts)
        read.add(read_expr(data, MIME, {"descriptorUrl": "w.desc", "messageType": "t.W"}),
                 expect_value(f"read of {data.hex()[:300]} as t.W", model), {"w.desc": desc})

        model = Obj((k, v) for k, v in model if not (k == "va" and v is None))  # a null field is not written
        value = written_value(model)
        if R.random() < 0.3:  # a DateTime in another zone stands for the same instant
            for i, (k, v) in enumerate(value):
                if k == "ts":
                    value[i] = (k, T("DateTime", v.text[:-1] + "+00:00"))
        expr = f'Binaries::toBase64(write({lina(value)}, "{MIME}", {{descriptorUrl: "w.desc", messageType: "t.W"}}))'
        expr = f'read(Binaries::fromBase64({expr}), "{MIME}", {{descriptorUrl: "w.desc", messageType: "t.W"}})'
        write.add(expr, expect_value(f"write and read of {show(value)} as t.W", model), {"w.desc": desc})
    read.run()
    write.run()
