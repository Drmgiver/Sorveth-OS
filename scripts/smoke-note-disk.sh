#!/usr/bin/env bash
# Verify the isolated native note disk probe across fresh guest processes.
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

cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-note-disk
TMP="$(mktemp -d)"
cleanup() {
  result=$?
  trap - EXIT
  if [[ -n "${SORVETH_QEMU_ARTIFACT_DIR:-}" ]]; then
    mkdir -p "$SORVETH_QEMU_ARTIFACT_DIR"
    cp "$TMP"/note-*.log "$SORVETH_QEMU_ARTIFACT_DIR/" || true
  fi
  if [[ "$result" != 0 ]]; then
    cat "$TMP"/note-*.log >&2 || true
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
  local name=$1 disk=$2 serial=$3 expected=$4
  # ide-hd requires a writable block node. The writable boot volume is
  # disposable and recreated per process; no boot state carries into the
  # next test. Never apply a global snapshot to the persistent data disk.
  local esp="$TMP/esp-$name"
  mkdir -p "$esp/EFI/BOOT"
  cp "$EFI" "$esp/EFI/BOOT/BOOTX64.EFI"
  cp "$VARS" "$TMP/vars-$name.fd"
  local result=0
  timeout --signal=TERM --kill-after=5s 90s qemu-system-x86_64 \
    -machine pc -nodefaults -m 512M -no-reboot -display none -vga std -net none \
    -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
    -drive "if=pflash,format=raw,file=$TMP/vars-$name.fd" \
    -drive "if=none,id=esp,format=raw,file=fat:rw:$esp" \
    -device ide-hd,bus=ide.0,unit=0,drive=esp,bootindex=1 \
    -drive "if=none,id=notes,format=raw,file=$disk" \
    -device "ide-hd,bus=ide.1,unit=0,drive=notes,serial=$serial" \
    -device isa-debug-exit,iobase=0xf4,iosize=4 \
    -serial "file:$TMP/note-$name.log" -monitor none \
    >"$TMP/note-$name-qemu.log" 2>&1 || result=$?
  test "$result" = "$expected"
  cmp "$EFI" "$esp/EFI/BOOT/BOOTX64.EFI"
  sed -i "s/\r$//" "$TMP/note-$name.log"
}
boot first "$TMP/data.img" SVNOTE-VM-DATA-ONLY 33
grep -Fx 'SORVETH NOTE DISK: blank' "$TMP/note-first.log"
grep -Fx 'SORVETH NOTE DISK: write flushed and reread' "$TMP/note-first.log"
grep -Fx 'SORVETH NOTE DISK: second pair write flushed' "$TMP/note-first.log"
grep -Fx 'SORVETH NOTE DISK: document pairs isolated' "$TMP/note-first.log"
python3 - "$TMP/data.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
disk = pathlib.Path(sys.argv[1]).read_bytes()
assert len(disk) == 2 * 1024 * 1024
def check(index, magic, generation, text):
    slot = bytearray(disk[index * 512:(index + 1) * 512])
    assert slot[:8] == magic
    version, length, actual_generation, checksum = struct.unpack_from("<HHII", slot, 8)
    assert (version, actual_generation) == (1, generation)
    assert slot[20:20 + length] == text
    assert not any(slot[20 + length:])
    slot[16:20] = b"\0" * 4
    assert zlib.crc32(slot) == checksum
check(0, b"SVNOTE\r\n", 1, b"Sorveth native disk probe")
assert not any(disk[512:1024])
check(2, b"SVNOT2\r\n", 1, b"Second independent note")
check(3, b"SVNOT2\r\n", 2, b"Second revised note")
assert not any(disk[2048:])
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/saved.sha"
boot restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY 33
grep -Fx 'SORVETH NOTE DISK: previous record recovered' "$TMP/note-restart.log"
! grep -q 'NOTE DISK: blank' "$TMP/note-restart.log"
grep -Fx 'SORVETH NOTE DISK: second pair recovered' "$TMP/note-restart.log"
grep -Fx 'SORVETH NOTE DISK: document pairs isolated' "$TMP/note-restart.log"
! grep -q 'NOTE DISK: second pair write flushed' "$TMP/note-restart.log"
sha256sum -c "$TMP/saved.sha"
boot control "$TMP/blank.img" SVNOTE-VM-DATA-ONLY 33
grep -Fx 'SORVETH NOTE DISK: blank' "$TMP/note-control.log"
! grep -q 'NOTE DISK: previous record recovered' "$TMP/note-control.log"
grep -Fx 'SORVETH NOTE DISK: second pair write flushed' "$TMP/note-control.log"
grep -Fx 'SORVETH NOTE DISK: document pairs isolated' "$TMP/note-control.log"
cmp "$TMP/data.img" "$TMP/blank.img"
sha256sum "$TMP/wrong.img" > "$TMP/wrong.sha"
boot wrong "$TMP/wrong.img" SVNOTE-WRONG-DEVICE 35
grep -Fx 'SORVETH NOTE DISK: refused wrong device' "$TMP/note-wrong.log"
sha256sum -c "$TMP/wrong.sha"
# A valid primary-format record copied to secondary storage must not be
# accepted or overwritten. Keep the primary pair intact during this control.
cp "$TMP/data.img" "$TMP/foreign.img"
python3 - "$TMP/foreign.img" <<'PYFOREIGN'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
with path.open("r+b") as disk:
    primary = disk.read(1024)
    disk.seek(1024)
    disk.write(primary)
PYFOREIGN
sha256sum "$TMP/foreign.img" > "$TMP/foreign.sha"
boot foreign "$TMP/foreign.img" SVNOTE-VM-DATA-ONLY 37
grep -Fx 'SORVETH NOTE DISK: previous record recovered' "$TMP/note-foreign.log"
grep -Fx 'SORVETH NOTE DISK: record failure' "$TMP/note-foreign.log"
! grep -q 'NOTE DISK: second pair write flushed' "$TMP/note-foreign.log"
sha256sum -c "$TMP/foreign.sha"
