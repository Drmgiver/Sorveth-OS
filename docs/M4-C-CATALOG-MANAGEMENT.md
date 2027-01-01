# M4-C: named file creation and metadata rename in Space

M4-B interactive Space passed exact native VM run 53166004516. The
existing eight-row file browser, native note session and persistence
test remain required. Now Studio offers F8 New Note and F6 Rename
File when the note window is closed; F7 remains the open-file browser.
F6 shows the same real inventory, but selecting a row opens a trusted
rename modal with that exact name and stable identity. F8 opens a
trusted new-name modal. Both show typed text, confirm with Enter, and
cancel with Escape; unrelated workspace and app input is swallowed.
The first naming keyboard accepts uppercase ASCII letters, digits and
interior spaces, up to 32 bytes. Empty and edge-space names are refused.
Existing names remain case preserving. The catalog rejects exact
duplicates; no existing file can be replaced by creating a new name.

Each modal is bound to the complete observed catalog and selected
descriptor, not a row number or an untrusted application request.
Confirmation rechecks that snapshot and rejects stale selections.
Create publishes an empty file with a fresh monotonic identity, then
opens the actual native CPL3 Notes client via the ordinary selected
READ|WRITE content grant. If the client cannot open afterward the
created file still exists. Metadata rename grants READ|MANAGE only to
the chosen identity, changes the name without moving or rewriting
content, and revokes the temporary grant on both success and failure.
WRITE alone no longer permits rename. MANAGE alone cannot replace
content. Same-name confirmation performs no publication. If a draft
is open, create and rename refuse instead of discarding or changing the
file beneath that live client. Names and metadata authority never enter
the app mailbox.

Dedicated host tests cover invalid/duplicate/full/stale intents,
same-name no-op, unchanged content, transient-grant retirement over
40 failed duplicate requests, modal bounds and pointer suppression.
The new independent VM lifecycle run uses its own blank guarded
2 MiB fixture, first rejects/cancels names, creates PROJECT as ID 4,
opens and saves HELLO, refuses duplicate create, renames to PROJECT2,
checks unchanged-name no-op, then reopens the same ID. A live dirty
draft refuses F6 and reloads intact data. A fresh VM checks exact
retained name and contents and refuses a duplicate rename. Full-media
oracle expects generations 7/6, exact three seed files and their sectors,
PROJECT2/PROJECT metadata over the same HELLO extent, no extra sectors,
and identical disk hash after restart. No delete UI or generic filesystem,
physical hardware, install/recovery support yet. The new lifecycle
QEMU gate is staged, not claimed verified until actual CI completes.

Verified on exact head 3bae12c93e605cbe0a2170d7e5ca0943e9d23061,
CI 53179792519: all three jobs succeeded. The diagnostic archive was
independently downloaded and its SHA-256 matched
f12445b9360122d022b4936f67793629bd27fd99b0c31f304ceb21b641c89bad.
Actual guest frames for New Note, Rename and the renamed HELLO document
after an independent restart replayed against their exact glyph witnesses,
and serial logs confirmed the complete create/rename lifecycle.
