"""Builds the Avro test fixtures with fastavro, and checks a file Lina wrote."""

import datetime
import decimal
import json
import os
import sys

import fastavro

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

schema = {
    "type": "record",
    "name": "Reading",
    "namespace": "lab",
    "fields": [
        {"name": "sensor", "type": "string"},
        {"name": "seq", "type": "long"},
        {"name": "value", "type": ["null", "double"]},
        {"name": "ok", "type": "boolean"},
        {"name": "kind", "type": {"type": "enum", "name": "Kind", "symbols": ["TEMP", "HUM"]}},
        {"name": "price", "type": {"type": "fixed", "name": "Money", "size": 6, "logicalType": "decimal", "precision": 12, "scale": 3}},
        {"name": "day", "type": {"type": "int", "logicalType": "date"}},
        {"name": "at", "type": {"type": "long", "logicalType": "timestamp-micros"}},
        {"name": "tags", "type": {"type": "map", "values": "int"}},
        {"name": "raw", "type": "bytes"},
    ],
}
open(os.path.join(out, "reading.avsc"), "w").write(json.dumps(schema, indent=2) + "\n")
parsed = fastavro.parse_schema(schema)

records = []
for index in range(300):
    records.append({
        "sensor": "s%d" % (index % 7),
        "seq": index * 1000003 - 150000000,
        "value": None if index % 5 == 0 else index / 8,
        "ok": index % 2 == 0,
        "kind": "TEMP" if index % 3 else "HUM",
        "price": decimal.Decimal(index * 37 - 2000) / 1000,
        "day": datetime.date(2024, 1, 1) + datetime.timedelta(days=index),
        "at": datetime.datetime(2024, 1, 1, tzinfo=datetime.timezone.utc) + datetime.timedelta(microseconds=index * 1234567),
        "tags": {"a": index, "b": -index},
        "raw": bytes([index % 256, 0, 255]),
    })

for codec in ["null", "deflate", "snappy"]:
    with open(os.path.join(out, "readings-%s.avro" % codec), "wb") as handle:
        fastavro.writer(handle, parsed, records, codec=codec, sync_interval=4000)

if len(sys.argv) > 2:
    with open(sys.argv[2], "rb") as handle:
        for record in fastavro.reader(handle):
            print(record)
