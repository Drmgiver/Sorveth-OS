# M3-K: one native Notes address space per open window

Notes retains the same isolated code, stack, and writable data mappings between
edits, explicit storage requests, and Space switches. Each synchronous callback
still starts at the audited ELF entry on a scheduler-selected root and returns
to the kernel. This is not a preemptive app or a saved register continuation.

Each callback resets only the input/output mailboxes. An aligned private
counter beyond the result is incremented by the native ELF; the kernel checks
the sequence, stable root identity and unchanged frame ledger after every
callback. A clean close, clean replacement by Study Board, or failed open
retires the root, rejects the stale identity and verifies all frames reclaimed.
A dirty close retains the live session. A fresh reopen starts at sequence 1.

The VM test checks the event sequence across edits, saving, two Space switches,
reload, dirty close refusal, and clean close/reopen. It retains the fresh boot,
blank and wrong-disk checks. No raw storage authority was added.

## Clean state follows the checked saved revision

The kernel retains the last confirmed saved bytes separately from the last
validated app draft. Exact byte and length equality determines dirty state;
the app cannot assert that a draft has been saved. Reversing an edit back to
the committed revision clears the dirty-close guard, including a new empty
document restored to empty. F2 on an already persisted unchanged note reports
NO CHANGES without issuing a storage permit or advancing its generation.
Explicit F2 on a never-saved empty note still creates its first revision. A
failed save does not replace the committed baseline.

The guest gate now checks the actual UNSAVED and NO CHANGES status pixels,
restoration without another reload, unchanged F2 with no second save receipt,
clean close/reopen, and a blank control that edits and returns to empty without
writing. The existing exact disk generation, checksum, fresh-boot and wrong
device controls remain required.
