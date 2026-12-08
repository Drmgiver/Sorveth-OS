#!/usr/bin/env bash
# Boot the experimental native Space scene and drive its QEMU keyboard and pointer.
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

cargo build -p sorveth-boot --release --target x86_64-unknown-uefi --features qemu-space
TMP="$(mktemp -d)"
QEMU_PID=""
ARTIFACT_DIR="${SORVETH_QEMU_ARTIFACT_DIR:-}"
cleanup() {
  result=$?
  trap - EXIT
  if [[ -n "$QEMU_PID" ]]; then
    kill "$QEMU_PID" 2>/dev/null || true
    wait "$QEMU_PID" 2>/dev/null || true
  fi
  if [[ -n "$ARTIFACT_DIR" ]]; then
    mkdir -p "$ARTIFACT_DIR"
    find "$TMP" -maxdepth 1 -type f \( -name 'space-*.log' -o -name 'space-*.ppm' -o -name 'space-*.png' \) \
      -exec cp -t "$ARTIFACT_DIR" {} +
  fi
  if [[ "$result" != 0 ]]; then
    for log in "$TMP/space-qemu.log" "$TMP/space-serial.log"; do
      [[ ! -f "$log" ]] || tail -40 "$log" >&2
    done
  fi
  rm -rf "$TMP"
  exit "$result"
}
trap cleanup EXIT

mkdir -p "$TMP/esp/EFI/BOOT"
cp target/x86_64-unknown-uefi/release/sorveth-boot.efi "$TMP/esp/EFI/BOOT/BOOTX64.EFI"
cp "$VARS" "$TMP/OVMF_VARS.fd"
if [[ -n "$ARTIFACT_DIR" ]]; then
  mkdir -p "$ARTIFACT_DIR"
  cp "$TMP/esp/EFI/BOOT/BOOTX64.EFI" "$ARTIFACT_DIR/sorveth-space-bootx64.efi"
fi

timeout --signal=TERM --kill-after=5s 90s qemu-system-x86_64 \
  -machine q35 -m 512M -no-reboot -display none -vga std \
  -drive "if=pflash,format=raw,readonly=on,file=$CODE" \
  -drive "if=pflash,format=raw,file=$TMP/OVMF_VARS.fd" \
  -drive "if=ide,format=raw,file=fat:rw:$TMP/esp" \
  -serial "file:$TMP/space-serial.log" -monitor none -net none \
  -qmp "unix:$TMP/qmp.sock,server=on,wait=off" >"$TMP/space-qemu.log" 2>&1 &
QEMU_PID=$!

python3 scripts/test-space.py "$TMP"
