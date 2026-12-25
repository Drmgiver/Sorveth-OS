#!/usr/bin/env bash
# Verify native Space note editor on the guarded QEMU fixture.
set -euo pipefail
cd "$(dirname "$0")/.."

for program in cargo qemu-system-x86_64 python3 timeout; do
  command -v "$program" >/dev/null 2>&1 || {
    echo "Missing prerequisite: $program" >&2
    exit 1
  }
done

CODE="${OVMF_CODE:-}"
VARS="${OVMF_VARS:-}"
if [[ -z "$CODE" ]]; then
  for f in /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/edk2-ovmf/x64/OVMF_CODE.fd; do
    [[ -f "$f" ]] && CODE="$f" && break
  done
fi
if [[ -z "$VARS" ]]; then
  for f in /usr/share/OVMF/OVMF_VARS_4M.fd /usr/share/OVMF/OVMF_VARS.fd /usr/share/edk2/ovmf/OVMF_VARS.fd /usr/share/edk2-ovmf/x64/OVMF_VARS.fd; do
    [[ -f "$f" ]] && VARS="$f" && break
  done
fi
if [[ ! -f "$CODE" || ! -f "$VARS" ]]; then
  echo 'OVMF firmware unavailable' >&2
  exit 1
fi

cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-note-editor
TMP="$(mktemp -d)"
QEMU_PID=""
cleanup() {
  result=$?
  trap - EXIT
  if [[ -n "$QEMU_PID" ]]; then
    kill "$QEMU_PID" 2>/dev/null || true
    wait "$QEMU_PID" 2>/dev/null || true
  fi
  if [[ -n "${SORVETH_QEMU_ARTIFACT_DIR:-}" ]]; then
    mkdir -p "$SORVETH_QEMU_ARTIFACT_DIR/note-editor"
    for run in first restart control wrong multi multi-restart revise-first revise-second revisions-restart; do
      [[ -d "$TMP/$run" ]] || continue
      mkdir -p "$SORVETH_QEMU_ARTIFACT_DIR/note-editor/$run"
      find "$TMP/$run" -maxdepth 1 -type f \( -name '*.log' -o -name '*.png' -o -name '*.ppm' \) \
        -exec cp -t "$SORVETH_QEMU_ARTIFACT_DIR/note-editor/$run" {} +
    done
  fi
  if [[ "$result" != 0 ]]; then
    for log in "$TMP"/*/*.log; do [[ ! -f "$log" ]] || tail -30 "$log" >&2; done
  fi
  rm -rf "$TMP"
  exit "$result"
}
trap cleanup EXIT
EFI="$PWD/target/x86_64-unknown-uefi/release/sorveth-boot.efi"
truncate -s 2M "$TMP/data.img"
truncate -s 2M "$TMP/blank.img"
truncate -s 2M "$TMP/wrong.img"
boot() {
  local mode=$1 disk=$2 serial=$3
  local dir="$TMP/$mode"
  mkdir -p "$dir/esp/EFI/BOOT"
  cp "$EFI" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
  cp "$VARS" "$dir/vars.fd"
  timeout --signal=TERM --kill-after=5s 120s qemu-system-x86_64 \
    -machine pc -nodefaults -m 512M -no-reboot -display none -vga std -net none \
    -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
    -drive "if=pflash,format=raw,file=$dir/vars.fd" \
    -drive "if=none,id=esp,format=raw,file=fat:rw:$dir/esp" \
    -device ide-hd,bus=ide.0,unit=0,drive=esp,bootindex=1 \
    -drive "if=none,id=notes,format=raw,file=$disk" \
    -device "ide-hd,bus=ide.1,unit=0,drive=notes,serial=$serial" \
    -serial "file:$dir/serial.log" -monitor none \
    -qmp "unix:$dir/qmp.sock,server=on,wait=off" >"$dir/qemu.log" 2>&1 &
  QEMU_PID=$!
  python3 scripts/test-note-editor.py "$dir" "$mode"
  wait "$QEMU_PID"
  QEMU_PID=""
  cmp "$EFI" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
}
boot first "$TMP/data.img" SVNOTE-VM-DATA-ONLY
python3 - "$TMP/data.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
disk = pathlib.Path(sys.argv[1]).read_bytes()
assert len(disk) == 2 * 1024 * 1024
slot = bytearray(disk[:512])
assert slot[:8] == b"SVNOTE\r\n"
version, length, generation, checksum = struct.unpack_from("<HHII", slot, 8)
assert (version, generation) == (1, 1)
assert slot[20:20 + length] == b"NOTE 27"
assert not any(slot[20 + length:]) and not any(disk[512:])
slot[16:20] = b"\0" * 4
assert zlib.crc32(slot) == checksum
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/saved.sha"
boot restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/saved.sha"
sha256sum "$TMP/blank.img" > "$TMP/blank.sha"
boot control "$TMP/blank.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/blank.sha"
sha256sum "$TMP/wrong.img" > "$TMP/wrong.sha"
boot wrong "$TMP/wrong.img" SVNOTE-WRONG-DEVICE
sha256sum -c "$TMP/wrong.sha"
# Preserve the original single-document acceptance, then test the new
# UI selection on the same committed primary record in a separate run.
cp "$TMP/data.img" "$TMP/multi-before.img"
boot multi "$TMP/data.img" SVNOTE-VM-DATA-ONLY
python3 - "$TMP/multi-before.img" "$TMP/data.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
before, disk = [pathlib.Path(p).read_bytes() for p in sys.argv[1:]]
assert len(disk) == len(before) == 2 * 1024 * 1024
assert disk[:1024] == before[:1024]
assert not any(before[1024:])
slot = bytearray(disk[1024:1536])
assert slot[:8] == b"SVNOT2\r\n"
version, length, generation, checksum = struct.unpack_from("<HHII", slot, 8)
assert (version, generation) == (1, 1)
assert slot[20:20+length] == b"NOTE 2"
assert not any(slot[20+length:]) and not any(disk[1536:])
slot[16:20] = b"\0" * 4
assert zlib.crc32(slot) == checksum
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/multi.sha"
boot multi-restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/multi.sha"
# Both generation-one records are now committed. Revise one document per
# fresh process, verify exact sector contents after each, then read both in a
# final read-only fresh process. Each transition must preserve the other pair,
# the previous committed slot and every byte outside the authorized sector.
cp "$TMP/data.img" "$TMP/revise-first-before.img"
boot revise-first "$TMP/data.img" SVNOTE-VM-DATA-ONLY
python3 scripts/check-note-revision.py first "$TMP/revise-first-before.img" "$TMP/data.img"
cp "$TMP/data.img" "$TMP/revise-second-before.img"
boot revise-second "$TMP/data.img" SVNOTE-VM-DATA-ONLY
python3 scripts/check-note-revision.py second "$TMP/revise-second-before.img" "$TMP/data.img"
sha256sum "$TMP/data.img" > "$TMP/revisions.sha"
boot revisions-restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/revisions.sha"
echo "Native note editor keyboard edit, save, reopen and fresh boot passed"
echo "Native two-document selection and isolated persistence passed"
echo "Native independent second revisions and read-only recovery passed"
