"""Writes the hand-written format cases under tests/formats."""

import os
import shutil
import sys

root = sys.argv[1]
data = sys.argv[2]  # crates/lina-formats/tests/data

ORDERS_FFD = """form: FIXEDWIDTH
id: order
values:
  - { name: id, type: Integer, length: 5 }
  - { name: customer, length: 10 }
  - { name: total, type: Decimal, length: 8, format: { implicit: 2 } }
  - { name: paid, type: Boolean, length: 1 }
  - { name: placed, type: Date, length: 8, format: { pattern: yyyyMMdd } }
"""

BATCH_FFD = """form: FLATFILE
tag: { length: 3 }
segments:
  - id: HDR
    tag: HDR
    values:
      - { name: batch, type: Integer, length: 4 }
      - { name: source, length: 6 }
  - id: ITM
    tag: ITM
    values:
      - { name: sku, length: 6 }
      - { name: qty, type: Integer, length: 3, format: { sign: LEADING } }
  - id: NTE
    tag: NTE
    values:
      - { name: text, length: 12 }
  - id: TRL
    tag: TRL
    values:
      - { name: count, type: Integer, length: 4 }
structures:
  - id: batch
    data:
      - { idRef: HDR }
      - groupId: lines
        count: '>1'
        usage: O
        items:
          - { idRef: ITM }
          - { idRef: NTE, usage: O, count: 2 }
      - { idRef: TRL }
"""

ACCOUNT_CPY = """      * Account records, as a COBOL program would declare them.
       01  ACCOUNT.
           05  ACCT-ID      PIC 9(4).
           05  NAME         PIC X(6).
           05  BALANCE      PIC S9(5)V99 COMP-3.
           05  FLAGS        PIC S9(4) COMP.
           05  DELTA        PIC S9(3).
           05  N-ITEMS      PIC 9.
           05  ITEMS OCCURS 0 TO 3 TIMES DEPENDING ON N-ITEMS.
               10  CODE     PIC XX.
               10  FILLER   PIC X.
"""

ORDER_AVSC = """{
  "type": "record",
  "name": "Order",
  "namespace": "shop",
  "fields": [
    {"name": "id", "type": "long"},
    {"name": "note", "type": ["null", "string"], "default": null},
    {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID"]}},
    {"name": "amount", "type": {"type": "bytes", "logicalType": "decimal", "precision": 9, "scale": 2}},
    {"name": "placed", "type": {"type": "int", "logicalType": "date"}},
    {"name": "tags", "type": {"type": "array", "items": "string"}}
  ]
}
"""


def case(area, name, script, inputs=None, resources=None, binary_inputs=None):
    path = os.path.join(root, area, name)
    if os.path.exists(path):
        shutil.rmtree(path)
    os.makedirs(path)
    with open(os.path.join(path, "script.lina"), "w") as handle:
        handle.write(script)
    for file, text in (inputs or {}).items():
        if isinstance(text, bytes):
            open(os.path.join(path, file), "wb").write(text)
            continue
        with open(os.path.join(path, file), "w", newline="") as handle:
            handle.write(text)
    for file, source in (binary_inputs or {}).items():
        shutil.copyfile(source, os.path.join(path, file))
    for file, text in (resources or {}).items():
        os.makedirs(os.path.join(path, "resources"), exist_ok=True)
        target = os.path.join(path, "resources", file)
        if isinstance(text, bytes):
            open(target, "wb").write(text)
        elif text.startswith("@"):
            shutil.copyfile(text[1:], target)
        else:
            with open(target, "w", newline="") as handle:
                handle.write(text)


ORDERS_TXT = "00042Ann       00001250Y20240305\n-0007Bo        00000099N20231231\n"

# ---------------------------------------------------------------- flatfile
case("flatfile", "fixed-width-read", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd"
output application/json
---
payload
""", {"payload.txt": ORDERS_TXT}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-map", """%lina 0.1
input payload application/flatfile schemaPath="classpath://resources/orders.ffd"
output application/json
---
payload map { id: $.id, doubled: $.total * 2 }
""", {"payload.txt": ORDERS_TXT}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[
  { id: 1, customer: "Zoe", total: 3.5, paid: true, placed: |2024-01-31| },
  { id: -12, customer: "Al", total: 0.02, paid: false, placed: |1999-12-31| },
  { id: 3 }
]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-crlf", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd", recordTerminator="crlf"
---
[{ id: 1, customer: "Zoe", total: 3.5, paid: true, placed: |2024-01-31| }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-too-long", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: 1, customer: "Someone with a long name" }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-trim", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd", trimValues=true
---
[{ id: 1, customer: "Someone with a long name" }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-missing-values", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd"
output application/json
---
payload
""", {"payload.txt": "00001          00000100 20240101\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-retain-empty-strings", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd", keepEmptyStrings=true
output application/json
---
payload
""", {"payload.txt": "00001          00000100 20240101\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-lenient", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd", recordParsing="lenient"
output application/json
---
payload
""", {"payload.txt": "00001Ann\n\n00002Bo        00000099N20231231 and more\n00003"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-strict-length", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd"
output application/json
---
payload
""", {"payload.txt": "00001Ann\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-bad-number", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd"
output application/json
---
payload
""", {"payload.txt": "00x42Ann       00001250Y20240305\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "no-schema-path", """%lina 0.1
input payload application/flatfile
output application/json
---
payload
""", {"payload.txt": ORDERS_TXT})

case("flatfile", "schema-not-found", """%lina 0.1
input payload application/flatfile schemaPath="resources/missing.ffd"
output application/json
---
payload
""", {"payload.txt": ORDERS_TXT})

case("flatfile", "invalid-missing-values", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd", missingValues="blanks"
output application/json
---
payload
""", {"payload.txt": ORDERS_TXT}, {"orders.ffd": ORDERS_FFD})

BATCH_TXT = "HDR0007ERP   \nITMABC123+05\nNTEfragile     \nITMXYZ999-02\nTRL0002\n"

case("flatfile", "structure-read", """%lina 0.1
input payload application/flatfile schemaPath="resources/batch.ffd"
output application/json
---
payload
""", {"payload.txt": BATCH_TXT}, {"batch.ffd": BATCH_FFD})

case("flatfile", "structure-write", """%lina 0.1
output application/flatfile schemaPath="resources/batch.ffd"
---
{
  HDR: { batch: 8, source: "WEB" },
  lines: [
    { ITM: { sku: "A1", qty: 1 }, NTE: [{ text: "gift" }, { text: "wrap" }] },
    { ITM: { sku: "B2", qty: -3 } }
  ],
  TRL: { count: 2 }
}
""", resources={"batch.ffd": BATCH_FFD})

case("flatfile", "structure-unexpected-segment", """%lina 0.1
input payload application/flatfile schemaPath="resources/batch.ffd"
output application/json
---
payload
""", {"payload.txt": "HDR0007ERP   \nTRL0002\nITMABC123+05\n"}, {"batch.ffd": BATCH_FFD})

case("flatfile", "structure-unknown-tag", """%lina 0.1
input payload application/flatfile schemaPath="resources/batch.ffd"
output application/json
---
payload
""", {"payload.txt": "HDR0007ERP   \nXYZ\n"}, {"batch.ffd": BATCH_FFD})

case("flatfile", "segment-ident", """%lina 0.1
input payload application/flatfile schemaPath="resources/batch.ffd", segmentIdent="ITM"
output application/json
---
payload
""", {"payload.txt": "ITMABC123+05\nITMXYZ999-02\n"}, {"batch.ffd": BATCH_FFD})

SEGMENTS_FFD = BATCH_FFD.split("structures:")[0]
case("flatfile", "segments-read", """%lina 0.1
input payload application/flatfile schemaPath="resources/segments.ffd"
output application/json
---
payload
""", {"payload.txt": BATCH_TXT}, {"segments.ffd": SEGMENTS_FFD})

case("flatfile", "segments-write", """%lina 0.1
output application/flatfile schemaPath="resources/segments.ffd"
---
[{ HDR: { batch: 1, source: "x" } }, { NTE: { text: "hi" } }, { TRL: { count: 0 } }]
""", resources={"segments.ffd": SEGMENTS_FFD})

# Copybook records: ISO-8859-1 text with packed and binary numbers.
def account(acct, name, balance_packed, flags, delta, items):
    out = bytearray()
    out += acct.encode()
    out += name.ljust(6).encode()
    out += bytes(balance_packed)
    out += flags.to_bytes(2, "big", signed=True)
    out += delta.encode()
    out += str(len(items)).encode()
    for item in items:
        out += item.encode() + b" "
    return bytes(out)

records = account("0042", "ANN", [0x00, 0x12, 0x34, 0x5D], -2, "01N", ["AA", "BB"])
records += account("0043", "BO", [0x00, 0x00, 0x05, 0x0C], 300, "12{", [])

case("flatfile", "copybook-read", """%lina 0.1
input payload application/flatfile schemaPath="resources/account.cpy", recordParsing="noTerminator", truncateDependingOn=true, encoding="ISO-8859-1"
output application/json
---
payload
""", inputs={"payload.bin": records}, resources={"account.cpy": ACCOUNT_CPY})

case("flatfile", "copybook-write", """%lina 0.1
output application/flatfile schemaPath="resources/account.cpy", recordTerminator="none", truncateDependingOn=true, encoding="ISO-8859-1"
---
[{ "ACCT-ID": 7, NAME: "ZED", BALANCE: -0.5, FLAGS: 1, DELTA: 9, ITEMS: [{ CODE: "Q1" }] }]
""", resources={"account.cpy": ACCOUNT_CPY})

case("flatfile", "copybook-ebcdic-round-trip", """%lina 0.1
output application/json
var wprops = { schemaPath: "resources/account.cpy", recordTerminator: "none", encoding: "IBM037" }
var rprops = { schemaPath: "resources/account.cpy", recordParsing: "noTerminator", encoding: "IBM037" }
var records = [{ "ACCT-ID": 7, NAME: "ZED", BALANCE: 1234.56, FLAGS: -300, DELTA: -42, ITEMS: [{ CODE: "Q1" }, { CODE: "R2" }, { CODE: "S3" }] }]
var bytes = write(records, "application/flatfile", wprops)
---
{
  hex: lina::core::Binaries::toHex(bytes),
  back: read(bytes, "application/flatfile", rprops)
}
""", resources={"account.cpy": ACCOUNT_CPY})

case("flatfile", "copybook-depends-on-too-many", """%lina 0.1
output application/flatfile schemaPath="resources/account.cpy", truncateDependingOn=true, encoding="ISO-8859-1"
---
[{ "ACCT-ID": 7, NAME: "ZED", BALANCE: 0, FLAGS: 0, DELTA: 0, ITEMS: [{ CODE: "A" }, { CODE: "B" }, { CODE: "C" }, { CODE: "D" }] }]
""", resources={"account.cpy": ACCOUNT_CPY})

case("flatfile", "copybook-too-many-digits", """%lina 0.1
output application/flatfile schemaPath="resources/wide.cpy"
---
[{ AMOUNT: 1 }]
""", resources={"wide.cpy": "       01  WIDE.\n           05  AMOUNT   PIC S9(30)V9(9) COMP-3.\n"})

# ---------------------------------------------------------------- excel
case("excel", "read-workbook", """%lina 0.1
output application/json
---
payload
""", binary_inputs={"payload.xlsx": os.path.join(data, "excel/people.xlsx")})

case("excel", "read-without-header", """%lina 0.1
input payload application/xlsx header=false
output application/json
---
payload.People[0 to 1]
""", binary_inputs={"payload.xlsx": os.path.join(data, "excel/people.xlsx")})

case("excel", "read-table-offset", """%lina 0.1
input payload application/xlsx tableOffset="C3", ignoreEmptyLine=false
output application/json
---
payload.Offset
""", binary_inputs={"payload.xlsx": os.path.join(data, "excel/people.xlsx")})

case("excel", "read-not-a-workbook", """%lina 0.1
input payload application/xlsx
output application/json
---
payload
""", {"payload.txt": "not a zip archive"})

case("excel", "write-read-round-trip", """%lina 0.1
output application/json
var book = {
  Orders: [
    { id: 1, name: "Ann", paid: true, total: 12.5, day: |2024-03-05|, at: |2024-03-05T10:30:00|, time: |08:15:00| },
    { id: 2, name: "Bo & <Co>", paid: false, total: -3, note: "late" }
  ],
  Empty: []
}
---
read(write(book, "application/xlsx"), "application/xlsx")
""")

case("excel", "write-workbook", """%lina 0.1
output application/xlsx
---
{ Sheet: [{ a: 1, b: "x" }, { a: 2, b: "y" }] }
""")

case("excel", "write-bad-sheet-name", """%lina 0.1
output application/xlsx
---
{ "a/b": [] }
""")

case("excel", "write-nested-value", """%lina 0.1
output application/xlsx
---
[{ a: [1, 2] }]
""")

# ---------------------------------------------------------------- avro
case("avro", "read-container-deflate", """%lina 0.1
output application/json
---
{ count: sizeOf(payload), first: payload[0 to 2] }
""", binary_inputs={"payload.avro": os.path.join(data, "avro/readings-deflate.avro")})

case("avro", "read-container-snappy", """%lina 0.1
output application/json
---
payload[-1]
""", binary_inputs={"payload.avro": os.path.join(data, "avro/readings-snappy.avro")})

case("avro", "read-stream-map", """%lina 0.1
output application/json
---
payload map { sensor: $.sensor, seq: $.seq }
""", binary_inputs={"payload.avro": os.path.join(data, "avro/readings-null.avro")})

case("avro", "write-read-round-trip", """%lina 0.1
output application/json
var orders = [
  { id: 1, status: "PAID", amount: 12.34, placed: |2024-03-05|, tags: ["a"] },
  { id: 2, note: "rush", status: "NEW", amount: -0.5, placed: |1970-01-01|, tags: [] }
]
---
read(write(orders, "application/avro", { schemaUrl: "classpath://resources/order.avsc" }), "application/avro")
""", resources={"order.avsc": ORDER_AVSC})

case("avro", "write-container", """%lina 0.1
output application/avro schemaUrl="resources/order.avsc"
---
[{ id: 1, status: "PAID", amount: 1, placed: |2024-03-05|, tags: ["a", "b"] }]
""", resources={"order.avsc": ORDER_AVSC})

case("avro", "write-without-schema", """%lina 0.1
output application/avro
---
[{ id: 1 }]
""")

case("avro", "write-bad-enum", """%lina 0.1
output application/avro schemaUrl="resources/order.avsc"
---
[{ id: 1, status: "LOST", amount: 1, placed: |2024-03-05|, tags: [] }]
""", resources={"order.avsc": ORDER_AVSC})

# ---------------------------------------------------------------- protobuf
case("protobuf", "read-message", """%lina 0.1
input payload application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Order"
output application/json
---
payload
""", binary_inputs={"payload.bin": os.path.join(data, "protobuf/order.bin")},
    resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("protobuf", "write-read-round-trip", """%lina 0.1
output application/json
var props = { descriptorUrl: "classpath://resources/shop.desc", messageType: "shop.Order" }
var order = {
  id: 12, customer: "Zoe", status: "NEW", lines: [{ sku: "q", quantity: 2, price: 1.25 }],
  codes: [5, -6], counts: { a: 7 }, placed: |2024-03-05T10:00:00.25Z|, wait: |PT2M|,
  extra: { k: [1, "two", null, { z: false }] }, note: "n", priority: 0, card: "visa",
  delta: -9, crc: 1, big: 18446744073709551615, rush: false
}
---
read(write(order, "application/protobuf", props), "application/protobuf", props)
""", resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("protobuf", "write-message", """%lina 0.1
output application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Order"
---
{ id: 150, customer: "A", codes: [1, 2, 3] }
""", resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("protobuf", "write-unknown-field", """%lina 0.1
output application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Order"
---
{ id: 1, colour: "red" }
""", resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("protobuf", "unknown-message-type", """%lina 0.1
input payload application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Invoice"
output application/json
---
payload
""", binary_inputs={"payload.bin": os.path.join(data, "protobuf/order.bin")},
    resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

# ------------------------------------------------- values that would change
case("excel", "write-duplicate-key", """%lina 0.1
output application/xlsx
---
[{ a: 1, a: 2 }]
""")

case("excel", "write-inexact-number", """%lina 0.1
output application/xlsx
---
[{ id: 9007199254740993 }]
""")

case("excel", "write-zoned-date-time", """%lina 0.1
output application/xlsx
---
[{ at: |2024-03-05T10:00:00+01:00| }]
""")

case("excel", "write-read-cell-escapes", """%lina 0.1
output application/json
---
read(write([{ t: "x\\u0001y" }, { t: "_x0041_" }], "application/xlsx"), "application/xlsx")
""")

case("avro", "write-decimal-beyond-scale", """%lina 0.1
output application/avro schemaUrl="resources/order.avsc"
---
[{ id: 1, status: "PAID", amount: 12.345, placed: |2024-03-05|, tags: [] }]
""", resources={"order.avsc": ORDER_AVSC})

case("avro", "write-number-as-string", """%lina 0.1
output application/avro schemaUrl="resources/order.avsc"
---
[{ id: 1, status: "PAID", amount: 1, placed: |2024-03-05|, tags: [5] }]
""", resources={"order.avsc": ORDER_AVSC})

case("avro", "read-empty", """%lina 0.1
output application/json
---
payload
""", {"payload.avro": ""})

case("protobuf", "write-string-as-number", """%lina 0.1
output application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Order"
---
{ id: "5" }
""", resources={"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("flatfile", "fixed-width-write-too-many-decimals", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: 1, customer: "Ann", total: 12.345, paid: true, placed: |2024-03-05| }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-string-as-number", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: "1", customer: "Ann", total: 1, paid: true, placed: |2024-03-05| }]
""", resources={"orders.ffd": ORDERS_FFD})

# ---------------------------------------------------------- invalid UTF-8
# Text that is not valid UTF-8 is an error, never replaced with U+FFFD.
case("flatfile", "fixed-width-read-invalid-utf8", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd"
output application/json
---
payload
""", {"payload.txt": b"00042Ann\xe9      00001250Y20240305\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-read-ascii-high-byte", """%lina 0.1
input payload application/flatfile schemaPath="resources/orders.ffd", encoding="US-ASCII"
output application/json
---
payload
""", {"payload.txt": b"00042Ann\xe9      00001250Y20240305\n"}, {"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-invalid-utf8", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: 1, customer: payload, total: 1, paid: true, placed: |2024-03-05| }]
""", {"payload.bin": b"Ann\xe9"}, {"orders.ffd": ORDERS_FFD})

case("avro", "read-invalid-utf8-string", """%lina 0.1
input payload application/avro schemaUrl="resources/name.avsc"
output application/json
---
payload
""", {"payload.avro": b"\x04\xff\xfe"}, {"name.avsc": '"string"\n'})

case("avro", "read-invalid-utf8-map-key", """%lina 0.1
input payload application/avro schemaUrl="resources/counts.avsc"
output application/json
---
payload
""", {"payload.avro": b"\x02\x02\xff\x02\x00"}, {"counts.avsc": '{"type": "map", "values": "long"}\n'})

case("protobuf", "read-invalid-utf8-string", """%lina 0.1
input payload application/protobuf descriptorUrl="resources/shop.desc", messageType="shop.Order"
output application/json
---
payload
""", {"payload.bin": b"\x12\x02\xff\xfe"}, {"shop.desc": "@" + os.path.join(data, "protobuf/shop.desc")})

case("excel", "write-invalid-utf8-binary", """%lina 0.1
output application/xlsx
---
[{ name: payload }]
""", {"payload.bin": b"caf\xe9"})

# ------------------------------------------- flat file keys and line breaks
# A key that is not a field, or a line break in a record that ends with one,
# would lose or split data.
case("flatfile", "fixed-width-write-unknown-key", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: 42, Customer: "Ann", total: 12.5, paid: true, placed: |2024-03-05| }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-line-break", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd"
---
[{ id: 1, customer: "a\\nb", total: 1, paid: true, placed: |2024-03-05| }]
""", resources={"orders.ffd": ORDERS_FFD})

case("flatfile", "fixed-width-write-line-break-no-terminator", """%lina 0.1
output application/flatfile schemaPath="resources/orders.ffd", recordTerminator="none"
---
[{ id: 1, customer: "a\\nb", total: 1, paid: true, placed: |2024-03-05| }]
""", resources={"orders.ffd": ORDERS_FFD})

# An unsigned packed number with a negative sign nibble is not read as negative.
QTY_CPY = "       01  STOCK.\n           05  QTY      PIC 9(3) COMP-3.\n"

case("flatfile", "copybook-unsigned-packed-read", """%lina 0.1
input payload application/flatfile schemaPath="resources/stock.cpy", recordParsing="noTerminator"
output application/json
---
payload
""", {"payload.bin": b"\x00\x1f\x12\x3c"}, {"stock.cpy": QTY_CPY})

case("flatfile", "copybook-unsigned-packed-negative", """%lina 0.1
input payload application/flatfile schemaPath="resources/stock.cpy", recordParsing="noTerminator"
output application/json
---
payload
""", {"payload.bin": b"\x00\x1f\x00\x1d"}, {"stock.cpy": QTY_CPY})

# A cell holds times to the millisecond.
case("excel", "write-time-finer-than-millisecond", """%lina 0.1
output application/xlsx
---
[{ at: |2024-03-05T10:30:15.123456789| }]
""")

case("excel", "write-read-milliseconds", """%lina 0.1
output application/json
---
read(write([{ at: |2024-03-05T10:30:15.123|, t: |23:59:59.999| }], "application/xlsx"), "application/xlsx")
""")
