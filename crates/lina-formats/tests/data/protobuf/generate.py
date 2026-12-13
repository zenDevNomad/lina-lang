"""Builds the Protobuf test fixtures: a descriptor set and sample messages."""

import os
import sys

from grpc_tools import protoc
from google.protobuf import descriptor_pb2, descriptor_pool, message_factory
from google.protobuf import json_format

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
import grpc_tools

include = os.path.join(os.path.dirname(grpc_tools.__file__), "_proto")
desc_path = os.path.join(out, "shop.desc")
rc = protoc.main([
    "protoc",
    "-I" + src,
    "-I" + include,
    "--include_imports",
    "--descriptor_set_out=" + desc_path,
    os.path.join(src, "shop.proto"),
])
assert rc == 0, rc

fds = descriptor_pb2.FileDescriptorSet()
fds.ParseFromString(open(desc_path, "rb").read())
pool = descriptor_pool.DescriptorPool()
for f in fds.file:
    pool.Add(f)
Order = message_factory.GetMessageClass(pool.FindMessageTypeByName("shop.Order"))

order = Order()
order.id = 9007199254740993
order.customer = "Ann"
order.status = 2
line = order.lines.add()
line.sku = "A-1"
line.quantity = 3
line.price = 2.5
line = order.lines.add()
line.sku = "B-2"
line.quantity = -1
line.price = 0.1
order.codes.extend([1, -2, 300])
order.counts["x"] = 1
order.counts["y"] = -5
order.placed.seconds = 1709632800
order.placed.nanos = 500000000
order.wait.seconds = 90
order.extra.update({"a": 1, "b": [True, None, "s"], "c": {"d": "e"}})
order.note.value = "hello"
order.priority = 0
order.card = "visa"
order.delta = -3
order.crc = 4000000000
order.big = 18446744073709551615
order.rush = True
open(os.path.join(out, "order.bin"), "wb").write(order.SerializeToString())

empty = Order()
open(os.path.join(out, "empty.bin"), "wb").write(empty.SerializeToString())

# A message Lina wrote, checked by the Python runtime when given.
if len(sys.argv) > 3:
    data = open(sys.argv[3], "rb").read()
    parsed = Order()
    parsed.ParseFromString(data)
    print(json_format.MessageToJson(parsed, preserving_proto_field_name=True))
