# M3-G: native note disk fixture

The test-only `qemu-note-disk` feature exercises two slots on a separate
2 MiB QEMU IDE data disk after boot services exit. It never enters the normal
Space or monitor and is not a general device driver. The PC/PIIX3 legacy
secondary master must identify with the exact fixture serial, 4096 logical
512-byte sectors, LBA and flush support. Writes are restricted to two slots;
wrong identity is rejected before any data command. Device polling is bounded.

The smoke test starts four independent QEMU processes with fresh firmware
variables. It requires blank → guest record write and flush/reread, exact
recovery on the same disk without another write, blank on a distinct disk,
and rejection of a wrong-identity disk without changing it. Each EFI medium
is a separate disposable writable boot volume staged fresh for its process.
Its executable is compared to the build after exit. Only the intended data
image crosses a reboot; the firmware code stays read-only. Probe completion
uses QEMU's test exit device after the flush, not an implemented OS shutdown
feature.

This tests a privileged fixed record, not user input, a storage capability,
a native document editor, or a production filesystem. Do not use this build
on real hardware. The desktop must gain a narrowly scoped app-facing storage
service and a real UI create/save/close/reopen/fresh boot acceptance test.
Normal builds and the existing Space regression do not use this path.

QEMU reference: IDE IDENTIFY and flush support are described in
https://github.com/qemu/qemu/blob/master/hw/ide/core.c ; PIIX device setup in
https://github.com/qemu/qemu/blob/master/hw/ide/piix.c .

M3-O extends this probe to a second isolated two-slot pair; the original
pair's format and sector assignments remain unchanged. See
[M3-O: bounded document pairs](M3-O-NOTE-PAIRS.md) for the extended fixture.

## ATA wait failures

Every guarded ATA wait identifies the operation (identify, sector
selection, read, write or flush), whether it expected DRQ or idle,
and the last sampled alternate-status byte in a serial failure line.
The previous probe success/failure markers and the finite polling bound
are unchanged. The failure log does not read another status register or
retry a possibly completed write. These details distinguish where a
transient fixture failure occurred; they are not additional successful
storage evidence. A host test exhaustively compares all 256 status bytes
for both expected phases with the existing readiness/error predicate.
