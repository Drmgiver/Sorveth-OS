#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-target/native-app/fixture.elf}"
source="${2:-tests/native-app/fixture.S}"
mkdir -p -- "$(dirname -- "$out")"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
as --64 -o "$work/fixture.o" "$source"
ld -shared -m elf_x86_64 --build-id=none -z max-page-size=4096 \
  -T tests/native-app/fixture.ld -o "$work/fixture.elf" "$work/fixture.o"
# NoteSession uses fixed mailbox offsets; the segment sizes alone do not
# detect a linker-induced shift of symbols within the data segment.
if [[ "${source##*/}" == space-note.S ]]; then
  nm --format=posix --radix=x "$work/fixture.elf" | awk '
    $1 == "mailbox" || $1 == "result" || $1 == "session_events" ||
        $1 == "draft_loaded" || $1 == "draft_len" || $1 == "draft" {
      address = tolower($3)
      sub(/^0+/, "", address)
      seen[$1]++
      actual[$1] = address
    }
    END {
      expected["mailbox"] = "2000"
      expected["result"] = "204c"
      expected["session_events"] = "20d8"
      expected["draft_loaded"] = "20e0"
      expected["draft_len"] = "20e1"
      expected["draft"] = "20e2"
      for (symbol in expected) {
        if (seen[symbol] != 1 || actual[symbol] != expected[symbol]) {
          printf "Notes ELF layout: %s expected 0x%s, got %s\n", \
            symbol, expected[symbol], (seen[symbol] ? "0x" actual[symbol] : "missing") > "/dev/stderr"
          bad = 1
        }
      }
      exit bad
    }'
fi
install -m 0644 "$work/fixture.elf" "$out"
