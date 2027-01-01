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
    for run in first restart control wrong multi multi-restart revise-first revise-second revisions-restart names-write names-restart names-wrong names-invalid names-foreign named-restart named-invalid named-foreign rename-first rename-second rename-restart rename-invalid rename-foreign browse-saved browse-invalid browse-foreign browse-empty browse-wrong create-cancel create-save create-restart create-wrong create-orphan expand-save expand-restart; do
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
# The authoritative name probe uses the exact M3-Q disk, with no stale
# firmware state, and can only write the separate fixed metadata pair.
cp "$EFI" "$TMP/editor.efi"
cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-note-names
cp "$EFI" "$TMP/names.efi"
EFI="$TMP/editor.efi"
boot_names() {
  local mode=$1 disk=$2 serial=$3 expected=$4
  local dir="$TMP/$mode"
  mkdir -p "$dir/esp/EFI/BOOT"
  cp "$TMP/names.efi" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
  cp "$VARS" "$dir/vars.fd"
  local result=0
  timeout --signal=TERM --kill-after=5s 90s qemu-system-x86_64 \
    -machine pc -nodefaults -m 512M -no-reboot -display none -vga std -net none \
    -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
    -drive "if=pflash,format=raw,file=$dir/vars.fd" \
    -drive "if=none,id=esp,format=raw,file=fat:rw:$dir/esp" \
    -device ide-hd,bus=ide.0,unit=0,drive=esp,bootindex=1 \
    -drive "if=none,id=notes,format=raw,file=$disk" \
    -device "ide-hd,bus=ide.1,unit=0,drive=notes,serial=$serial" \
    -device isa-debug-exit,iobase=0xf4,iosize=4 \
    -serial "file:$dir/serial.log" -monitor none >"$dir/qemu.log" 2>&1 || result=$?
  test "$result" = "$expected"
  cmp "$TMP/names.efi" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
  sed -i 's/\r$//' "$dir/serial.log"
}
cp "$TMP/data.img" "$TMP/name-before.img"
boot_names names-write "$TMP/data.img" SVNOTE-VM-DATA-ONLY 33
grep -Fx 'SORVETH NAME DISK: legacy fallback names' "$TMP/names-write/serial.log"
grep -Fx 'SORVETH NAME DISK: rename flushed and reread' "$TMP/names-write/serial.log"
grep -Fx 'SORVETH NAME DISK: rebuilt labels preserve stable ids and exact revisions' "$TMP/names-write/serial.log"
python3 - "$TMP/name-before.img" "$TMP/data.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
before, after = (pathlib.Path(p).read_bytes() for p in sys.argv[1:])
assert len(before) == len(after) == 2 * 1024 * 1024
assert not any(before[2048:])
expected = bytearray(before)
slot = bytearray(512)
slot[:8] = b"SVNAM1\r\n"
name = b"DATA NOTES"
struct.pack_into("<HHI", slot, 8, 1, len(name), 1)
slot[20:20+len(name)] = name
struct.pack_into("<I", slot, 16, zlib.crc32(slot))
expected[2048:2560] = slot
assert after == expected
print("Name-only update verified: exact metadata sector, both note pairs and untouched bytes")
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/named.sha"
boot_names names-restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY 33
grep -Fx 'SORVETH NAME DISK: recovered authoritative name' "$TMP/names-restart/serial.log"
grep -Fx 'SORVETH NAME DISK: rebuilt labels preserve stable ids and exact revisions' "$TMP/names-restart/serial.log"
! grep -q 'rename flushed' "$TMP/names-restart/serial.log"
sha256sum -c "$TMP/named.sha"
boot named-restart "$TMP/data.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/named.sha"
boot_names names-wrong "$TMP/data.img" SVNOTE-WRONG-DEVICE 35
grep -Fx 'SORVETH NAME DISK: refused wrong device' "$TMP/names-wrong/serial.log"
sha256sum -c "$TMP/named.sha"
# A damaged name must not hide a body. On a disposable copy, damage
# the First name's checksum; the UI must recover both note bodies.
cp "$TMP/data.img" "$TMP/invalid-name.img"
python3 - "$TMP/invalid-name.img" <<'PYINVALID'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
with p.open("r+b") as f:
    f.seek(2048)
    slot = bytearray(f.read(512))
    # A damaged checksum remains incompatible with any authoritative name.
    slot[20] ^= 1
    f.seek(2048)
    f.write(slot)
PYINVALID
sha256sum "$TMP/invalid-name.img" > "$TMP/invalid-name.sha"
boot_names names-invalid "$TMP/invalid-name.img" SVNOTE-VM-DATA-ONLY 37
grep -Fx 'SORVETH NAME DISK: rejected metadata or note state' "$TMP/names-invalid/serial.log"
sha256sum -c "$TMP/invalid-name.sha"
boot named-invalid "$TMP/invalid-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/invalid-name.sha"
# Valid First name metadata in Second's pair is foreign, not Second's
# name; do not overwrite it or let it rebind the selected identity.
cp "$TMP/data.img" "$TMP/foreign-name.img"
python3 - "$TMP/foreign-name.img" <<'PYFOREIGN'
import pathlib, sys
with pathlib.Path(sys.argv[1]).open("r+b") as f:
    f.seek(2048)
    slot = f.read(512)
    f.seek(3072)
    f.write(slot)
PYFOREIGN
sha256sum "$TMP/foreign-name.img" > "$TMP/foreign-name.sha"
boot_names names-foreign "$TMP/foreign-name.img" SVNOTE-VM-DATA-ONLY 37
grep -Fx 'SORVETH NAME DISK: rejected metadata or note state' "$TMP/names-foreign/serial.log"
sha256sum -c "$TMP/foreign-name.sha"
boot named-foreign "$TMP/foreign-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/foreign-name.sha"
echo "Authoritative name metadata, legacy fallback and isolated readback passed"

# Native trusted rename (separate from the privileged format probe).
# The old named disk is kept intact for existing regression controls.
cp "$TMP/data.img" "$TMP/rename-native.img"
cp "$TMP/rename-native.img" "$TMP/rename-first-before.img"
boot rename-first "$TMP/rename-native.img" SVNOTE-VM-DATA-ONLY
python3 scripts/check-note-name.py first "$TMP/rename-first-before.img" "$TMP/rename-native.img"
cp "$TMP/rename-native.img" "$TMP/rename-second-before.img"
boot rename-second "$TMP/rename-native.img" SVNOTE-VM-DATA-ONLY
python3 scripts/check-note-name.py second "$TMP/rename-second-before.img" "$TMP/rename-native.img"
sha256sum "$TMP/rename-native.img" > "$TMP/rename-native.sha"
boot rename-restart "$TMP/rename-native.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/rename-native.sha"
boot rename-invalid "$TMP/invalid-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/invalid-name.sha"
boot rename-foreign "$TMP/foreign-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/foreign-name.sha"
echo "Trusted native rename, dismissal, identity and read-only recovery passed"


# Read-only native selection by stable identity and committed labels.
boot browse-saved "$TMP/rename-native.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/rename-native.sha"
boot browse-invalid "$TMP/invalid-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/invalid-name.sha"
boot browse-foreign "$TMP/foreign-name.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/foreign-name.sha"
boot browse-empty "$TMP/blank.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/blank.sha"
boot browse-wrong "$TMP/rename-native.img" SVNOTE-WRONG-DEVICE
sha256sum -c "$TMP/rename-native.sha"
echo "Native saved-note browser selection, fallback and read-only guards passed"

# Explicit new-note selection is separate from F7 saved selection.
cp "$TMP/blank.img" "$TMP/create-native.img"
sha256sum "$TMP/create-native.img" > "$TMP/create-native-blank.sha"
boot create-cancel "$TMP/create-native.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/create-native-blank.sha"
boot create-wrong "$TMP/create-native.img" SVNOTE-WRONG-DEVICE
sha256sum -c "$TMP/create-native-blank.sha"
# Orphaned name metadata cannot advertise an empty body as creatable.
python3 - "$TMP/blank.img" "$TMP/rename-native.img" "$TMP/create-orphan.img" <<'PYVERIFY'
import pathlib, sys
blank, named = [pathlib.Path(p).read_bytes() for p in sys.argv[1:3]]
assert not any(blank) and any(named[2048:3072])
pathlib.Path(sys.argv[3]).write_bytes(blank[:2048] + named[2048:3072] + blank[3072:])
PYVERIFY
sha256sum "$TMP/create-orphan.img" > "$TMP/create-orphan.sha"
boot create-orphan "$TMP/create-orphan.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/create-orphan.sha"
boot create-save "$TMP/create-native.img" SVNOTE-VM-DATA-ONLY
python3 - "$TMP/create-native.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
disk = pathlib.Path(sys.argv[1]).read_bytes()
assert len(disk) == 2 * 1024 * 1024
assert not any(disk[:1024]) and not any(disk[1536:])
slot = bytearray(disk[1024:1536])
assert slot[:8] == b"SVNOT2\r\n"
version, length, generation, checksum = struct.unpack_from("<HHII", slot, 8)
assert (version, generation, length) == (1, 1, 6)
assert slot[20:26] == b"NOTE 2" and not any(slot[26:])
slot[16:20] = b"\0" * 4
assert zlib.crc32(slot) == checksum
PYVERIFY
sha256sum "$TMP/create-native.img" > "$TMP/create-native.sha"
boot create-restart "$TMP/create-native.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/create-native.sha"
echo "Native explicit new-note selection, protected existing records and fresh boot passed"

# Additional identities occupy formerly unused, disjoint sectors, without
# changing legacy content or authoritative metadata. Verify the entire image.
cp "$TMP/rename-native.img" "$TMP/expanded.img"
boot expand-save "$TMP/expanded.img" SVNOTE-VM-DATA-ONLY
python3 - "$TMP/rename-native.img" "$TMP/expanded.img" <<'PYVERIFY'
import pathlib, struct, sys, zlib
before, after = [pathlib.Path(p).read_bytes() for p in sys.argv[1:3]]
assert len(before)==len(after)==2*1024*1024 and not any(before[4096:])
expected=bytearray(before)
for index,magic,payload in [(8,b"SVNOT3\r\n",b"NOTE 3"),(10,b"SVNOT4\r\n",b"NOTE 4"),
                            (12,b"SVNAM3\r\n",b"THIRD NOTE"),(14,b"SVNAM4\r\n",b"FOURTH NOTE")]:
    record=bytearray(512)
    record[:8]=magic
    struct.pack_into("<HHII",record,8,1,len(payload),1,0)
    record[20:20+len(payload)]=payload
    struct.pack_into("<I",record,16,zlib.crc32(record))
    expected[index*512:(index+1)*512]=record
assert after==expected
PYVERIFY
sha256sum "$TMP/expanded.img" > "$TMP/expanded.sha"
boot expand-restart "$TMP/expanded.img" SVNOTE-VM-DATA-ONLY
sha256sum -c "$TMP/expanded.sha"
echo "Four native note identities, isolated data and names, fresh boot verified"
