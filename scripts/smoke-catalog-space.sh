#!/usr/bin/env bash
# Verify interactive catalog-backed Space over a separate guarded fixture.
set -euo pipefail
cd "$(dirname "$0")/.."

# Default invocation still runs every route. CI uses independent runners
# for the established suite and copy-only fixture, then an aggregate gate.
if [[ "$#" -gt 1 ]]; then
  echo 'Usage: smoke-catalog-space.sh [--copy-only|--without-copy]' >&2
  exit 2
fi
mode="${1:-all}"
case "$mode" in
  all|--copy-only|--without-copy) ;;
  *) echo "Unknown catalog Space route: $mode" >&2; exit 2 ;;
esac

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

python3 scripts/test-catalog-space.py --test-startup-ready
cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-catalog-space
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
    for mode in first restart wrong nonblank foreign management-first management-restart deletion-first deletion-restart copy-first copy-restart info-corrupt metadata-degraded metadata-blank; do
      [[ -d "$TMP/$mode" ]] || continue
      dest="$SORVETH_QEMU_ARTIFACT_DIR/catalog-space/$mode"
      mkdir -p "$dest"
      find "$TMP/$mode" -maxdepth 1 -type f \( -name '*.log' -o -name '*.png' -o -name '*.ppm' \) -exec cp -t "$dest" {} +
    done
  fi
  if [[ "$result" != 0 ]]; then
    for log in "$TMP"/*/*.log; do [[ ! -f "$log" ]] || tail -40 "$log" >&2; done
  fi
  rm -rf "$TMP"
  exit "$result"
}
trap cleanup EXIT
EFI="$PWD/target/x86_64-unknown-uefi/release/sorveth-boot.efi"
truncate -s 2M "$TMP/data.img"
truncate -s 2M "$TMP/management.img"
truncate -s 2M "$TMP/deletion.img"
truncate -s 2M "$TMP/copy.img"
truncate -s 2M "$TMP/wrong.img"
truncate -s 2M "$TMP/nonblank.img"
truncate -s 2M "$TMP/foreign.img"
boot() {
  local mode=$1 disk=$2 serial=$3 expected=$4
  local dir="$TMP/$mode"
  mkdir -p "$dir/esp/EFI/BOOT"
  cp "$EFI" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
  cp "$VARS" "$dir/vars.fd"
  timeout --signal=TERM --kill-after=5s 180s qemu-system-x86_64 \
    -machine pc -nodefaults -m 512M -no-reboot -display none -vga std -net none \
    -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
    -drive "if=pflash,format=raw,file=$dir/vars.fd" \
    -drive "if=none,id=esp,format=raw,file=fat:rw:$dir/esp" \
    -device ide-hd,bus=ide.0,unit=0,drive=esp,bootindex=1 \
    -drive "if=none,id=notes,format=raw,file=$disk" \
    -device "ide-hd,bus=ide.1,unit=0,drive=notes,serial=$serial" \
    -device isa-debug-exit,iobase=0xf4,iosize=4 \
    -serial "file:$dir/serial.log" -monitor none \
    -qmp "unix:$dir/qmp.sock,server=on,wait=off" >"$dir/qemu.log" 2>&1 &
  QEMU_PID=$!
  if [[ "$expected" == 0 ]]; then
    python3 scripts/test-catalog-space.py "$dir" "$mode"
  fi
  local result=0
  wait "$QEMU_PID" || result=$?
  QEMU_PID=""
  test "$result" = "$expected"
  cmp "$EFI" "$dir/esp/EFI/BOOT/BOOTX64.EFI"
  sed -i 's/\r$//' "$dir/serial.log"
}

if [[ "$mode" != --copy-only ]]; then
boot first "$TMP/data.img" SVSPACE-CATALOG-ONLY 0
# Independent oracle checks two catalogs and every data and unused byte.
python3 - "$TMP/data.img" <<'PYVERIFY'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
def meta(gen,start,body):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-SPACE-01"
    struct.pack_into("<IQI",s,28,4096,gen,4)
    for i,(identity,lba,payload,title) in enumerate([(1,start,body,b"Alpha"),(2,3,b"BETA",b"Beta"),(3,4,b"\x99"*513,b"Archive")]):
        off=48+56*i
        struct.pack_into("<IIII",s,off,identity,lba,len(payload),zlib.crc32(payload))
        s[off+16:off+16+len(title)]=title
    struct.pack_into("<I",s,44,zlib.crc32(s))
    return s
expected[:512]=meta(5,6,b"ALPHAX")
expected[512:1024]=meta(4,2,b"ALPHA")
for lba,body in [(2,b"ALPHA"),(3,b"BETA"),(4,b"\x99"*513),(6,b"ALPHAX")]:
    expected[lba*512:lba*512+len(body)]=body
assert disk==expected,"catalog Space contents, padding or unrelated sectors differ"
print("Exact UI-driven catalog disk and untouched other files verified")
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/saved.sha"
boot restart "$TMP/data.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/saved.sha"
printf 'x' | dd of="$TMP/nonblank.img" bs=1 seek=2097151 conv=notrunc status=none
printf 'SVNOTE\r\n' | dd of="$TMP/foreign.img" bs=1 conv=notrunc status=none
sha256sum "$TMP/wrong.img" "$TMP/nonblank.img" "$TMP/foreign.img" > "$TMP/refused.sha"
boot wrong "$TMP/wrong.img" SVNOTE-CATALOG-ONLY 35
grep -Fx 'SORVETH CATALOG SPACE: refused wrong device' "$TMP/wrong/serial.log"
boot nonblank "$TMP/nonblank.img" SVSPACE-CATALOG-ONLY 37
grep -Fx 'SORVETH CATALOG SPACE: refused invalid or nonblank volume' "$TMP/nonblank/serial.log"
boot foreign "$TMP/foreign.img" SVSPACE-CATALOG-ONLY 37
grep -Fx 'SORVETH CATALOG SPACE: refused invalid or nonblank volume' "$TMP/foreign/serial.log"
sha256sum -c "$TMP/refused.sha"
echo 'Catalog-backed native Space keyboard and pointer, save, discard, reopen and cold boot verified'
# Separate full blank fixture for lifecycle tests; previous M4-B oracle
# remains untouched. Independent byte-for-byte metadata/data witnesses.
boot management-first "$TMP/management.img" SVSPACE-CATALOG-ONLY 0
python3 - "$TMP/management.img" <<'PYMANAGE'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
def meta(gen,title):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-SPACE-01"
    struct.pack_into("<IQI",s,28,4096,gen,5)
    for i,(identity,lba,payload,name) in enumerate([(1,2,b"ALPHA",b"Alpha"),(2,3,b"BETA",b"Beta"),(3,4,b"\x99"*513,b"Archive"),(4,6,b"HELLO",title)]):
        off=48+56*i
        struct.pack_into("<IIII",s,off,identity,lba,len(payload),zlib.crc32(payload))
        s[off+16:off+16+len(name)]=name
    struct.pack_into("<I",s,44,zlib.crc32(s))
    return s
expected[:512]=meta(7,b"PROJECT2")
expected[512:1024]=meta(6,b"PROJECT")
for lba,body in [(2,b"ALPHA"),(3,b"BETA"),(4,b"\x99"*513),(6,b"HELLO")]:
    expected[lba*512:lba*512+len(body)]=body
assert disk==expected,"native lifecycle media mismatch"
print("Exact created and renamed stable ID, metadata generations and all data bytes verified")
PYMANAGE
sha256sum "$TMP/management.img" > "$TMP/management.sha"
boot management-restart "$TMP/management.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/management.sha"
echo 'Native catalog create, rename, cancellation, no-overwrite and persistence verified'

# Deletion has its own blank fixture. Preserve the old complete catalog
# and the old data extent until the alternate catalog is retired; logical
# deletion is not a promise of secure erasure.
boot deletion-first "$TMP/deletion.img" SVSPACE-CATALOG-ONLY 0
python3 - "$TMP/deletion.img" <<'PYDELETE'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
files=[(1,2,b"ALPHA",b"Alpha"),(2,3,b"BETA",b"Beta"),(3,4,b"\x99"*513,b"Archive")]
def meta(gen,removed):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-SPACE-01"
    struct.pack_into("<IQI",s,28,4096,gen,4)
    for i,(identity,lba,payload,name) in enumerate(files):
        if identity==removed: continue
        off=48+56*i
        struct.pack_into("<IIII",s,off,identity,lba,len(payload),zlib.crc32(payload))
        s[off+16:off+16+len(name)]=name
    struct.pack_into("<I",s,44,zlib.crc32(s))
    return s
expected[:512]=meta(5,2)
expected[512:1024]=meta(4,None)
for _,lba,body,_ in files:
    expected[lba*512:lba*512+len(body)]=body
assert disk==expected,"deletion must change only selected catalog entry and revision, not unrelated data"
print("Exact removed stable ID, retained alternate catalog, next ID and all data bytes verified")
PYDELETE
sha256sum "$TMP/deletion.img" > "$TMP/deletion.sha"
boot deletion-restart "$TMP/deletion.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/deletion.sha"
echo 'Native explicit deletion and independent cold boot verified'
fi

if [[ "$mode" != --without-copy ]]; then

# Copy both a small note and a multi-sector binary (not openable by Notes).
# Verify separate extents, source invariance, edit of the copy only, and
# every byte of both catalog generations and otherwise unused storage.
boot copy-first "$TMP/copy.img" SVSPACE-CATALOG-ONLY 0
python3 - "$TMP/copy.img" <<'PYCOPY'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
base=[(1,2,b"ALPHA",b"Alpha"),(2,3,b"BETA",b"Beta"),(3,4,b"\x99"*513,b"Archive"),(4,7,b"ALPHAX",b"BACKUP")]
def meta(gen,files,next_id):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-SPACE-01"
    struct.pack_into("<IQI",s,28,4096,gen,next_id)
    for i,(identity,lba,payload,name) in enumerate(files):
        off=48+56*i
        struct.pack_into("<IIII",s,off,identity,lba,len(payload),zlib.crc32(payload))
        s[off+16:off+16+len(name)]=name
    struct.pack_into("<I",s,44,zlib.crc32(s))
    return s
files=base+[(5,8,b"\x99"*513,b"ARCHIVE2")]
expected[:512]=meta(7,files,6)
expected[512:1024]=meta(6,base,5)
for _,lba,body,_ in files:
    expected[lba*512:lba*512+len(body)]=body
expected[6*512:6*512+5]=b"ALPHA"
assert disk==expected,"copy must preserve independent original extents and exact new catalog"
print("Exact copies, independent edited note, binary payload, old snapshots and all padding verified")
PYCOPY
sha256sum "$TMP/copy.img" > "$TMP/copy.sha"
boot copy-restart "$TMP/copy.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/copy.sha"
echo 'Native file copy, independent edit, binary preservation and cold boot verified'
# Clone only the already oracle-verified test disk. Corrupt a payload byte
# and a different file's zero-padding byte, leaving both metadata slots
# untouched. The info-only guest may neither repair nor mutate anything.
python3 - "$TMP/copy.img" "$TMP/info-corrupt.img" <<'PYINFO'
import pathlib,sys
disk=bytearray(pathlib.Path(sys.argv[1]).read_bytes())
assert disk[4*512]==0x99 and disk[9*512+1]==0
disk[4*512]^=1
disk[9*512+1]=1
pathlib.Path(sys.argv[2]).write_bytes(disk)
PYINFO
sha256sum "$TMP/info-corrupt.img" > "$TMP/info-corrupt.sha"
boot info-corrupt "$TMP/info-corrupt.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/info-corrupt.sha"
sha256sum -c "$TMP/copy.sha"
echo 'Native read-only file inspection distinguishes payload and padding corruption'
# On another disposable copy, damage the current metadata CRC, not payload.
# Recovery must expose the older valid generation but preserve every byte
# (including the unknown extents in the damaged current snapshot).
python3 - "$TMP/copy.img" "$TMP/metadata-degraded.img" <<'PYMETA'
import pathlib,struct,sys
disk=bytearray(pathlib.Path(sys.argv[1]).read_bytes())
assert struct.unpack_from("<Q",disk,32)[0]==7
assert struct.unpack_from("<Q",disk,512+32)[0]==6
disk[44]^=1
pathlib.Path(sys.argv[2]).write_bytes(disk)
PYMETA
sha256sum "$TMP/metadata-degraded.img" > "$TMP/metadata-degraded.sha"
boot metadata-degraded "$TMP/metadata-degraded.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/metadata-degraded.sha"
sha256sum -c "$TMP/copy.sha"
echo 'Degraded metadata fallback permits inspection but refuses all writes'
# A separately erased older metadata slot also blocks writes, while the
# surviving newer generation retains all five identities.
python3 - "$TMP/copy.img" "$TMP/metadata-blank.img" <<'PYBLANK'
import pathlib,struct,sys
disk=bytearray(pathlib.Path(sys.argv[1]).read_bytes())
assert struct.unpack_from("<Q",disk,32)[0]==7
assert struct.unpack_from("<Q",disk,512+32)[0]==6
disk[512:1024]=bytes(512)
pathlib.Path(sys.argv[2]).write_bytes(disk)
PYBLANK
sha256sum "$TMP/metadata-blank.img" > "$TMP/metadata-blank.sha"
boot metadata-blank "$TMP/metadata-blank.img" SVSPACE-CATALOG-ONLY 0
sha256sum -c "$TMP/metadata-blank.sha"
sha256sum -c "$TMP/copy.sha"
echo 'Blank alternate reported without modifying the surviving volume'
fi
