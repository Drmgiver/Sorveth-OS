#!/usr/bin/env python3
"""Independent exact disk oracle for the two bounded editor revision tests."""
import pathlib
import struct
import sys
import zlib

SIZE = 2 * 1024 * 1024
SECTOR = 512

def record(magic, generation, text):
    raw = bytearray(SECTOR)
    raw[:8] = magic
    struct.pack_into("<HHI", raw, 8, 1, len(text), generation)
    raw[20:20 + len(text)] = text
    struct.pack_into("<I", raw, 16, zlib.crc32(raw))
    return bytes(raw)

def expected_transition(document):
    first = b"SVNOTE\r\n"
    second = b"SVNOT2\r\n"
    before = bytearray(SIZE)
    before[:SECTOR] = record(first, 1, b"NOTE 27")
    before[2*SECTOR:3*SECTOR] = record(second, 1, b"NOTE 2")
    if document == "first":
        after = bytearray(before)
        after[SECTOR:2*SECTOR] = record(first, 2, b"NOTE 27A")
    elif document == "second":
        before[SECTOR:2*SECTOR] = record(first, 2, b"NOTE 27A")
        after = bytearray(before)
        after[3*SECTOR:4*SECTOR] = record(second, 2, b"NOTE 2D")
    else:
        raise ValueError("unknown document")
    return bytes(before), bytes(after)

def verify(document, before, after):
    expected_before, expected_after = expected_transition(document)
    if len(before) != SIZE or len(after) != SIZE:
        raise AssertionError("unexpected disk size")
    if before != expected_before:
        raise AssertionError("unexpected pre-save storage")
    if after != expected_after:
        differing = next(i for i, (a, b) in enumerate(zip(after, expected_after)) if a != b)
        raise AssertionError(f"unexpected post-save byte at sector {differing // SECTOR}, offset {differing % SECTOR}")

if __name__ == "__main__":
    document, before, after = sys.argv[1:]
    verify(document, pathlib.Path(before).read_bytes(), pathlib.Path(after).read_bytes())
    print(f"Exact {document} generation-two sector and all untouched bytes verified")
