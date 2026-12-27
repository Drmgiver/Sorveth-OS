#!/usr/bin/env python3
"""Independent expected whole-disk oracle for native rename."""
from pathlib import Path
import sys
from importlib.util import spec_from_file_location, module_from_spec

spec = spec_from_file_location("revision", Path(__file__).with_name("check-note-revision.py"))
revision = module_from_spec(spec)
spec.loader.exec_module(revision)
SECTOR = revision.SECTOR
record = revision.record

def expected_transition(identity):
    _, bodies = revision.expected_transition("second")
    before = bytearray(bodies)
    before[4*SECTOR:5*SECTOR] = record(b"SVNAM1\r\n", 1, b"DATA NOTES")
    if identity == "second":
        before[5*SECTOR:6*SECTOR] = record(b"SVNAM1\r\n", 2, b"ACTIVE NOTES")
    after = bytearray(before)
    if identity == "first":
        after[5*SECTOR:6*SECTOR] = record(b"SVNAM1\r\n", 2, b"ACTIVE NOTES")
    elif identity == "second":
        after[6*SECTOR:7*SECTOR] = record(b"SVNAM2\r\n", 1, b"LOCAL DATA")
    else:
        raise ValueError(identity)
    return bytes(before), bytes(after)

def verify(identity, before, after):
    expected_before, expected_after = expected_transition(identity)
    assert before == expected_before, "unexpected pre-rename disk"
    assert after == expected_after, "unexpected post-rename disk"

if __name__ == "__main__":
    identity, before, after = sys.argv[1:]
    verify(identity, Path(before).read_bytes(), Path(after).read_bytes())
    print(f"Exact {identity} native rename sector; both body pairs and all other bytes unchanged")
