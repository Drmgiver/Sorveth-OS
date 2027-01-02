# M4-H — Read-only metadata recovery

If one metadata sector is unreadable, the intact catalog can still be
inspected. It may be an older generation: files and extents described
only by the damaged sector must not be reclaimed. The pure transaction
planner refuses create, replace, duplicate, rename and remove before
performing any write or flush. The single pristine genesis catalog
(slot zero, generation one, empty directory, next ID one, blank
alternate) remains writable for normal first initialization. An erased
alternate indistinguishable from this initial state cannot be detected;
this is not protection against arbitrary disk tampering.

Storage shows the valid slot count and RECOVERY READ ONLY, with free,
largest-run and previous-only values UNKNOWN rather than implying that
unreferenced sectors are safe to allocate. The surviving catalog's file
and live-sector counts remain visible and verified reads remain possible.
No automatic repair, formatting, rollback or application capability
is granted. Uncertain publication and foreign/conflicting media remain
subject to their existing refusal checks. Save refusal preserves the
dirty draft until the user explicitly reloads.

Host tests cover both damaged slots, an erased alternate beyond genesis,
reads of surviving payloads and no writes across all mutation routes.
The native acceptance fixture clones the already verified copy disk,
damages generation seven's CRC and verifies generation six's four file
identities, read-only capacity, file info, refusal of all five mutation
routes and refusal to close a dirty draft until explicit reload.
The entire damaged disk and original disk hash must remain unchanged.
Native execution is pending on this revision.
