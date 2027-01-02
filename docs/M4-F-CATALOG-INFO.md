# M4-F — Native read-only File Details and integrity check

The preceding exact source 503f73e76187a767c5e810282954a3f694dd6f0c
passed all five CI jobs on its first attempt (run 53247928747).
The copy artifact records two distinct copies, independent edited
BACKUP, original Alpha unchanged, binary Archive/ARCHIVE2 identities
and exact lengths across an independent cold boot. Its unchanged
whole-disk digest and existing exact sector oracle passed; the
extended flush budget was not needed on that particular run.

The Studio rail now offers F9 FILE INFO while no note is open.
Selection in the native browser displays the exact selected name,
stable ID and bytes, including files Notes cannot interpret.
The supervisor checks that the browser's complete catalog and selected
identity still match, then for files up to 64 KiB temporarily grants
only READ to that identity. A bounded sector-stream validates the
stored CRC and zero padding with exact catalog rechecks. A zero-byte
file is valid; a file above the service limit is reported unchecked.
No raw sectors, file data, extents, or grant appear in the details
modal or the CPL3 client; the temporary grant is retired on both
success and failure. Neither reads nor opening the dialog publish,
repair, format, flush, rename, or overwrite storage. The display is
a point-in-time result, not a cryptographic authenticity claim.

CHECKSUM OK means stored CRC and expected padding matched; DATA CHECK
FAILED distinguishes damage from CHECK FAILED (I/O or other refusal),
and changed metadata/recovery state aborts opening the modal rather
than offering stale details. The details modal consumes management
and workspace actions until Escape; active note drafts block entry.
The original Notes, create, rename, delete and copy paths are intact.

Host coverage checks stale identity, exhausted/retired grants,
cross-grant denial before I/O, empty files, data and padding
corruption, unrelated intact files, I/O failure and exact unchanged
sectors. The copy guest suite now witnesses the live info rows,
original and copied binary properties and independently saved note
size before/after reboot, including blocked modal actions. A separate
boot uses a disposable clone of the exact oracle-verified copy disk
with one altered payload byte and another file's altered padding.
It must show both data failures and an unaffected note's successful
check, with no app session or mutation and the entire damaged disk
digest unchanged. This guest route passed on the exact source 6d06cbf0bb8672c3a4ddee96b95ce0e517c2f722
(run 53259926295, all five jobs passed). The verified copy artifact
18450636226 independently replayed nine live file-info PPM frames,
including both altered files' failures and the unaffected note.
This is not a filesystem-wide scan, data recovery, or hardware test.
