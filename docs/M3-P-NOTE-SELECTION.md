# M3-P: native bounded note selection

In the experimental Studio Notes editor, N opens document 1 and F5 opens
document 2 when the prior document is closed. The title inside the window
shows LOCAL NOTE 1 or LOCAL NOTE 2. A different-document selection while a
note is open refuses the switch and preserves the current draft; save or
discard changes, close, then select the other note. Independent document
selection remains within a single active Notes window and process.

The trusted desktop chooses a fixed DocumentId when it creates the linked
process session. Exact payload-free client receipts mint a consumed-once
storage permit containing the session's identity and requested operation.
The disk service resolves only that identity's reserved pair; save checks
both the document's identity and its exact committed revision (including
content, not merely generation). Draft load also refuses a different
document identity. The client never chooses a sector, ID or generation.

The new guest acceptance preserves the original single-document regression,
then opens the existing first note, refuses a cross-document switch while
clean and dirty, restores the draft, opens a blank second note, edits and
saves it, verifies the first remains unchanged, and reopens both in a fresh
QEMU process. Exact title/text pixels, callback counts, raw disk bytes and
checksums verify separation, with no write on reopen. This is bounded
fixture storage, not a production filesystem, stable native ABI, or
general multi-window storage service. Do not run the fixture on hardware.
