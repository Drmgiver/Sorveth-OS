# M4-G — Native read-only storage capacity

F10 STORAGE opens a trusted modal in Studio with no active note. It
reports used file entries (of eight), data sectors (excluding both
metadata sectors), live allocated sectors, sectors reserved exclusively
by the previous valid catalog, free sectors, largest contiguous free run,
and valid metadata slot count. All counts are in 512-byte sectors.
It does not promise a future write will fit or that file checksums are
valid. Use File Info for bounded payload checks.

The pure planner sorts at most sixteen validated extent ranges and
counts gaps in their union, so overlapping current and previous extents
are never counted twice. Empty files consume a directory entry but no
data sectors. Neither retained previous extents nor metadata are presented
as available data. The previous snapshot remains reserved until another
successful publication retires it. The largest run distinguishes total
free space from a contiguous allocation constraint.

The existing exclusive volume reads both metadata sectors and compares
their exact bytes on a second reading, checks the expected current
catalog, and the service rechecks its own observation. It reads no
payload or raw extent into the UI, creates no grant, performs no disk
write or flush and cannot repair anything. Invalid/changed/refused
storage gives an explicit status instead of fabricated capacity.
The modal contains counts only; Escape closes it, and management and
workspace input cannot act behind the modal. Active notes (including
dirty notes) block entry. F10 remains the fourth legacy row shortcut
while browsing. This does not introduce an app or filesystem ABI.

Host tests cover union, fragmentation, zero-length files, prior-only
reservation, allocator acceptance versus capacity, metadata-only I/O,
each failed read, stale expected catalog, degraded metadata slot,
unchanged entire disk, minimum-size rendering and pointer isolation.
The native copy fixture is extended to check the initial, retained
previous-extent, fragmented final, rebooted, and payload-damaged
capacity views. It verifies distinct modal suppression, active-note
refusal and the existing whole-disk witness; native execution remains
pending on this new source.
