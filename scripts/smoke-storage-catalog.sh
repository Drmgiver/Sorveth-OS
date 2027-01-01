#!/usr/bin/env bash
# Verify isolated catalog transactions across fresh native guest boots.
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

cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-storage-catalog
TMP="$(mktemp -d)"
cleanup() {
  result=$?
  trap - EXIT
  if [[ -n "${SORVETH_QEMU_ARTIFACT_DIR:-}" ]]; then
    mkdir -p "$SORVETH_QEMU_ARTIFACT_DIR"
    cp "$TMP"/catalog-*.log "$SORVETH_QEMU_ARTIFACT_DIR/" || true
  fi
  if [[ "$result" != 0 ]]; then
    cat "$TMP"/catalog-*.log >&2 || true
  fi
  rm -rf "$TMP"
  exit "$result"
}
trap cleanup EXIT
EFI="$PWD/target/x86_64-unknown-uefi/release/sorveth-boot.efi"
truncate -s 2M "$TMP/data.img"
truncate -s 2M "$TMP/nonblank.img"
truncate -s 2M "$TMP/foreign.img"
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
  timeout --signal=TERM --kill-after=5s 180s qemu-system-x86_64 \
    -machine pc -nodefaults -m 512M -no-reboot -display none -vga std -net none \
    -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
    -drive "if=pflash,format=raw,file=$TMP/vars-$name.fd" \
    -drive "if=none,id=esp,format=raw,file=fat:rw:$esp" \
    -device ide-hd,bus=ide.0,unit=0,drive=esp,bootindex=1 \
    -drive "if=none,id=notes,format=raw,file=$disk" \
    -device "ide-hd,bus=ide.1,unit=0,drive=notes,serial=$serial" \
    -device isa-debug-exit,iobase=0xf4,iosize=4 \
    -serial "file:$TMP/catalog-$name.log" -monitor none \
    >"$TMP/catalog-$name-qemu.log" 2>&1 || result=$?
  test "$result" = "$expected"
  cmp "$EFI" "$esp/EFI/BOOT/BOOTX64.EFI"
  sed -i "s/\r$//" "$TMP/catalog-$name.log"
}
# No existing note identity is valid for this separate feature.
boot first "$TMP/data.img" SVCAT-VM-DATA-ONLY 33
grep -Fx 'SORVETH CATALOG: file scope, read-only and revoked grants enforced' "$TMP/catalog-first.log"
grep -Fx 'SORVETH CATALOG: stale revision requests refused' "$TMP/catalog-first.log"
grep -Fx 'SORVETH CATALOG: multi-sector transactions flushed and reread' "$TMP/catalog-first.log"
grep -Fx 'SORVETH CATALOG: exact contents and identities verified' "$TMP/catalog-first.log"
python3 - "$TMP/data.img" <<'PYVERIFY'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
def meta(gen,name):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-CAT-V001"
    struct.pack_into("<IQI",s,28,4096,gen,3)
    for i,(identity,start,body,title) in enumerate([(1,7,b"q"*1800,name),(2,5,b"\x92"*513,b"Reference")]):
        off=48+56*i
        struct.pack_into("<IIII",s,off,identity,start,len(body),zlib.crc32(body))
        s[off+16:off+16+len(title)]=title
    struct.pack_into("<I",s,44,zlib.crc32(s))
    return s
expected[:512]=meta(5,b"Revised research")
expected[512:1024]=meta(4,b"Research")
for start,body in [(2,b"5"*1407),(5,b"\x92"*513),(7,b"q"*1800)]:
    expected[start*512:start*512+len(body)]=body
assert disk==expected,"catalog, file bytes, padding or unrelated sectors differ"
print("Exact 2 MiB catalog disk and independent CRC oracle verified")
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/saved.sha"
boot restart "$TMP/data.img" SVCAT-VM-DATA-ONLY 33
grep -Fx 'SORVETH CATALOG: existing catalog recovered' "$TMP/catalog-restart.log"
grep -Fx 'SORVETH CATALOG: file scope, read-only and revoked grants enforced' "$TMP/catalog-restart.log"
grep -Fx 'SORVETH CATALOG: exact contents and identities verified' "$TMP/catalog-restart.log"
sha256sum -c "$TMP/saved.sha"
printf 'x' | dd of="$TMP/nonblank.img" bs=1 seek=2097151 conv=notrunc status=none
printf 'SVNOTE\r\n' | dd of="$TMP/foreign.img" bs=1 conv=notrunc status=none
sha256sum "$TMP/wrong.img" "$TMP/nonblank.img" "$TMP/foreign.img" > "$TMP/refused.sha"
boot wrong "$TMP/wrong.img" SVNOTE-VM-DATA-ONLY 35
grep -Fx 'SORVETH CATALOG: refused wrong device' "$TMP/catalog-wrong.log"
boot nonblank "$TMP/nonblank.img" SVCAT-VM-DATA-ONLY 37
grep -Fx 'SORVETH CATALOG: refused invalid or nonblank volume' "$TMP/catalog-nonblank.log"
boot foreign "$TMP/foreign.img" SVCAT-VM-DATA-ONLY 37
grep -Fx 'SORVETH CATALOG: refused invalid or nonblank volume' "$TMP/catalog-foreign.log"
sha256sum -c "$TMP/refused.sha"
echo 'Native catalog multi-sector persistence and untouched refusal disks verified'
