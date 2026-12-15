# M3-H: first guarded Space note editor

Experimental `qemu-note-editor` feature builds the existing native Space
desktop and the separate test-only 2 MiB PIIX3 IDE data fixture. The original
`qemu-note-disk` fixed-record regression and normal `qemu-space` path are
unchanged. There is no general block device or filesystem API, no storage
outside sectors 0 and 1, and no supported hardware outside the named QEMU
fixture. The editor is a bounded privileged scene experiment, not yet a
separately isolated native user application.

In Studio, **N** opens the local note (blank if both slots are zero; recovered
otherwise). Type uppercase letters, digits and spaces, Backspace to delete;
maximum 72 ASCII bytes. **F2** explicitly saves through the guarded storage
service, flushes and verifies the exact reread record; the status distinguishes
saved, unsaved, refused and full. **F3** discards the draft and reloads storage.
**Esc** closes only if no unsaved edits. Tab changes focus and F4 switches
Spaces while editing. B opens the Study Board when not editing. The complete
font covers every supported input byte. Unsupported saved text and damaged or
wrong disks are refused instead of being interpreted as a blank note.

Host model tests exercise both keyboard scan sets, capacity, generation, and
dirty close. The new QEMU harness runs real keyboard events and checks each
visible glyph (independent host oracle), dirty-close refusal, save marker,
closed/reopened note, and exact raw disk record/CRC. It exits QEMU gracefully
after the guest flush and close, boots a fresh guest with fresh boot media and
firmware variables but the same note disk, and verifies the exact visible text.
A fresh blank disk and wrong-serial device are separate negative controls;
their bytes must remain unchanged. This is a disposable VM round trip, not a
complete desktop shutdown service, installation, arbitrary disk support,
Unicode editor, or hardware acceptance.
