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


### M3-T: trusted saved-note browser

In Studio, F7 opens a modal read-only listing of the two fixed document identities.
F1 selects the first saved note and F5 the second; Escape closes the browser.
Labels come from the committed name records only, with a distinguishable legacy
or invalid-name fallback. Empty or unreadable bodies cannot be selected.
The browser holds no app storage authority and makes no metadata writes.
Selection reuses the existing document-scoped Open path, validates the body
again and refuses a different document while an editor is open. A dirty draft
is neither committed nor discarded by browsing or cancellation. Labels may
repeat without changing identity; no arbitrary paths or enumeration of other
devices are allowed. The fixture remains bounded to two identities, not a
general filesystem. The new QEMU checks exercise actual F7 selection, both
body labels, dirty-modal isolation, empty slots, damaged/foreign metadata and
wrong-device refusal, with full-disk hashes before and after.

### M3-U: pointer input for saved-note browsing

The trusted browser now supports clicking a saved row or its cancel footer,
alongside the existing F1/F5/Escape controls. A click requires a matching
press and release within one modal row. Dragging across rows cancels the
gesture; a press outside the modal cannot activate a row on release.
Pointer events remain isolated from underlying windows and produce the same
trusted selection/cancellation actions as keyboard input. Unsaved, missing
and refused entries do not grant document access, and the existing
open-session and unsaved-draft guards still apply. The guest test uses
real relative PS/2 pointer events and checks actual named note contents,
cancelled drags, outside presses, refusal and unchanged whole-disk hashes.

### M3-V: explicit new-note intent

F8 opens a separate trusted New Note picker in Studio, with the same
keyboard and matched pointer gestures as F7. A saved row cannot create
a new draft; only a blank content pair and blank name pair qualify.
Unreadable, foreign, damaged or orphaned metadata is refused. The
selection carries the fixed document identity, not a name or sector.
The existing scoped Open is revalidated for generation zero and no
name revision before loading a draft. Creating is not itself a write:
the existing explicit Save is still required. An already-open note
blocks creation, preserving a dirty draft. A new document becomes
visible through F7 after saving. The independent guest checks exercise
cancel, keyboard/pointer selection, dirty-draft refusal, saved-row and
wrong-device refusal, orphaned metadata, one exact first-generation
write and separate reboot, with full-disk verification. Capacity
remains two fixed identities; no general-purpose filesystem yet.

### M3-W: four distinct persistent note identities

The bounded fixture now recognizes four document identities and expands both
trusted pickers to four rows. F1/F5/F9/F10 select the respective identity,
or use a matched mouse press/release. F7 still opens committed documents;
F8 only opens genuinely blank body/name pairs. A full picker cannot replace
existing notes, including those with empty saved bodies. All storage requests
retain the same scoped single-use permit and validation of the exact identity.

The original first two content pairs at sectors 0–3 and name pairs at sectors
4–7 remain byte-compatible. Third/fourth content pairs use sectors 8–11;
their name pairs use 12–15. All 16 reserved sectors are disjoint, with unique
magic for each body and metadata identity. No operation accepts arbitrary
client LBAs. The host tests reject every foreign identity combination.
The independent guest acceptance adds both documents to an existing fixture,
checks names and distinct contents, rejects occupied slots, verifies every
byte against exact CRC-bearing records, then reopens all four after a fresh
boot with no disk changes. This remains a bounded QEMU fixture, not a
general filesystem.
