"""The `binary-formats` oracle: Lina's Avro, Protobuf, Excel, multipart,
binary and flat file codecs against encoders and decoders written here from
the public format specifications, with Python's standard library only
(zlib for deflate, zipfile and xml.etree for workbooks, the codecs module
for EBCDIC). Each format is checked both ways: the oracle encodes random
values and checks what Lina reads, and Lina writes random values that the
oracle decodes and checks (docs/spec/formats.md, 5.7 and 5.10 to 5.16).
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from harness import oracle  # noqa: E402

import avro_kinds  # noqa: E402
import excel_kinds  # noqa: E402
import flatfile_kinds  # noqa: E402
import multipart_kinds  # noqa: E402
import protobuf_kinds  # noqa: E402

SECTIONS = (avro_kinds.avro_kinds, protobuf_kinds.protobuf_kinds, excel_kinds.excel_kinds, multipart_kinds.multipart_kinds,
            flatfile_kinds.flatfile_kinds)


def main():
    for section in SECTIONS:
        oracle.log(f"binary-formats: {section.__name__}")
        section()


main()
