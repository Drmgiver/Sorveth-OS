#!/usr/bin/env bash
# Verify isolated native Notes client on dedicated catalog across fresh boots.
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

cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-catalog-note-client
TMP="$(mktemp -d)"
cleanup() {
  result=$?
  trap - EXIT
  if [[ -n "${SORVETH_QEMU_ARTIFACT_DIR:-}" ]]; then
    mkdir -p "$SORVETH_QEMU_ARTIFACT_DIR"
    cp "$TMP"/catalog-client-*.log "$SORVETH_QEMU_ARTIFACT_DIR/" || true
  fi
  if [[ "$result" != 0 ]]; then
    cat "$TMP"/catalog-client-*.log >&2 || true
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
    -serial "file:$TMP/catalog-client-$name.log" -monitor none \
    >"$TMP/catalog-client-$name-qemu.log" 2>&1 || result=$?
  test "$result" = "$expected"
  cmp "$EFI" "$esp/EFI/BOOT/BOOTX64.EFI"
  sed -i "s/\r$//" "$TMP/catalog-client-$name.log"
}
# Separate desktop-client fixture: wrong serials and unknown media cannot mount.
boot first "$TMP/data.img" SVNOTE-CATALOG-ONLY 33
grep -Fx 'SORVETH CATALOG CLIENT: saved native edit, dirty close refused, reload restored' "$TMP/catalog-client-first.log"
grep -Fx 'SORVETH CATALOG CLIENT: native read-only save refused and draft preserved' "$TMP/catalog-client-first.log"
grep -Fx 'SORVETH CATALOG CLIENT: unsupported file refused intact' "$TMP/catalog-client-first.log"
grep -Fx 'SORVETH CATALOG CLIENT: distinct grants and native roots reclaimed' "$TMP/catalog-client-first.log"
# Open, Save, Reload are actual exact callbacks of the separately linked ELF.
for intent in open save reload; do
  grep -Fx "SORVETH NOTE SERVICE: $intent authorized" "$TMP/catalog-client-first.log"
done
test "$(grep -Fc 'SORVETH NOTE SERVICE: save authorized' "$TMP/catalog-client-first.log")" = 2
test "$(grep -Fc 'SORVETH NOTE SESSION: created' "$TMP/catalog-client-first.log")" = 4
test "$(grep -Fc 'SORVETH NOTE SESSION: retired' "$TMP/catalog-client-first.log")" = 4
python3 - "$TMP/data.img" <<'PYVERIFY'
import pathlib,struct,sys,zlib
disk=pathlib.Path(sys.argv[1]).read_bytes()
expected=bytearray(2*1024*1024)
def meta(gen,start,body):
    s=bytearray(512);s[:8]=b"SVCAT1\r\n"
    struct.pack_into("<H",s,8,1);s[12:28]=b"SORVETH-NOTE-V01"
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
assert disk==expected,"catalog, native edit, padding or unrelated sectors differ"
print("Exact catalog-client disk and untouched read-only and unsupported files verified")
PYVERIFY
sha256sum "$TMP/data.img" > "$TMP/saved.sha"
boot restart "$TMP/data.img" SVNOTE-CATALOG-ONLY 33
grep -Fx 'SORVETH CATALOG CLIENT: fresh boot recovered named file contents without save' "$TMP/catalog-client-restart.log"
grep -Fx 'SORVETH CATALOG CLIENT: native read-only save refused and draft preserved' "$TMP/catalog-client-restart.log"
grep -Fx 'SORVETH CATALOG CLIENT: unsupported file refused intact' "$TMP/catalog-client-restart.log"
test "$(grep -Fc 'SORVETH NOTE SERVICE: save authorized' "$TMP/catalog-client-restart.log")" = 1
test "$(grep -Fc 'SORVETH NOTE SESSION: created' "$TMP/catalog-client-restart.log")" = 4
test "$(grep -Fc 'SORVETH NOTE SESSION: retired' "$TMP/catalog-client-restart.log")" = 4
sha256sum -c "$TMP/saved.sha"
printf 'x' | dd of="$TMP/nonblank.img" bs=1 seek=2097151 conv=notrunc status=none
printf 'SVNOTE\r\n' | dd of="$TMP/foreign.img" bs=1 conv=notrunc status=none
sha256sum "$TMP/wrong.img" "$TMP/nonblank.img" "$TMP/foreign.img" > "$TMP/refused.sha"
boot wrong "$TMP/wrong.img" SVCAT-VM-DATA-ONLY 35
grep -Fx 'SORVETH CATALOG CLIENT: refused wrong device' "$TMP/catalog-client-wrong.log"
boot legacy "$TMP/wrong.img" SVNOTE-VM-DATA-ONLY 35
grep -Fx 'SORVETH CATALOG CLIENT: refused wrong device' "$TMP/catalog-client-legacy.log"
boot nonblank "$TMP/nonblank.img" SVNOTE-CATALOG-ONLY 37
grep -Fx 'SORVETH CATALOG CLIENT: refused invalid or nonblank volume' "$TMP/catalog-client-nonblank.log"
boot foreign "$TMP/foreign.img" SVNOTE-CATALOG-ONLY 37
grep -Fx 'SORVETH CATALOG CLIENT: refused invalid or nonblank volume' "$TMP/catalog-client-foreign.log"
sha256sum -c "$TMP/refused.sha"
echo 'Native catalog client persistence, scoped permissions and untouched refusal disks verified'
