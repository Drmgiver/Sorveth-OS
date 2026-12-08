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
install -m 0644 "$work/fixture.elf" "$out"
