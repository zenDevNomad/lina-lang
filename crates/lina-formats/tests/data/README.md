# Format fixtures from other implementations

The files here were written by independent implementations of the formats,
so that Lina's readers are tested against data it did not produce itself.
Each directory has the `generate.py` that wrote them; run it with a Python
that has the named package:

| Directory | Written by | Command |
| --- | --- | --- |
| `excel` | openpyxl | `python generate.py excel` |
| `avro` | fastavro (with cramjam for snappy) | `python generate.py avro` |
| `protobuf` | grpcio-tools (`protoc`) and protobuf, from `shop.proto` | `python generate.py <dir with shop.proto> protobuf` |

Each script also takes the path of a file Lina wrote as an optional last
argument and prints what the other implementation reads from it.

The protobuf descriptor set includes Google's well-known types
(`google/protobuf/*.proto`, BSD-3-Clause), as `protoc --include_imports`
writes them.
