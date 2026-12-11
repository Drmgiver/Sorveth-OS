# M3-F: first persistent native note, record layer

This is an experimental record for one small native document, not the Vault
filesystem, a stable app ABI, or a claim that Space can save a note yet.
The dependency-free record layer has no access to device registers or firmware.

Two 512-byte slots contain independent revisions. All multibyte integers are
little endian. A zero-filled pair is the only new-document state.

| Offset | Size | Value |
| ---: | ---: | --- |
| 0 | 8 | ASCII SVNOTE, carriage return, line feed |
| 8 | 2 | Format version (1) |
| 10 | 2 | UTF-8 text length in bytes (0 to 492) |
| 12 | 4 | Nonzero monotonically increasing generation |
| 16 | 4 | CRC-32/ISO-HDLC of the full slot, with these four bytes zero |
| 20 | length | Exact UTF-8 text |
| Remaining | Variable | Zero padding |

Read selects the greatest intact generation. Differing equal generations fail
closed. A supported intact revision may be read alongside unrelated bytes, but
save will not overwrite an unrecognized record. CRC detects accidental damage;
it is not authentication. Text is exact and exportable without special services.

A save plan writes only the slot that does not hold the newest intact revision.
An eventual device owner must serialize writers, bind the two slots to a
dedicated authorized data disk, validate bounds, and report success only after
flush completes. It must not select a disk by contents or position alone, fall
back to a boot disk, or expose raw disk writes to the app. This layout does not
guarantee survival of disk failure or loss of both sectors.

## Guest acceptance still required

Mount the dedicated disposable disk separately from the boot medium. Enter
unique text from the native guest UI, save, and reopen in the same boot. Stop
cleanly and start a new QEMU process with fresh firmware variables and only the
same data image carried over. Reopen the exact text. Repeat with a different
blank data image and require an empty note. Keep the existing Space test
independent. Do not pre-seed the document or resume a VM snapshot.
