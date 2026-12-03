#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-only
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-target/native-app/fixture.elf}"
bash scripts/build-native-app-fixture.sh "$out"
work="$(mktemp -d)"
trap 'rm -rf -- "$work"' EXIT
bash scripts/build-native-app-fixture.sh "$work/rebuilt.elf"
cmp "$out" "$work/rebuilt.elf"
rustfmt --edition 2021 --check --config skip_children=true tests/native-app/preflight.rs
rustc --edition 2021 --test tests/native-app/preflight.rs -o "$work/preflight"
SORVETH_APP_FIXTURE="$out" "$work/preflight"
