# M3-Z: privileged, file-scoped catalog requests

M3-Y's exact CI run 53124997157 passed the multi-sector catalog gate.
The first guest wrote and independently verified the entire 2 MiB fixture;
a separate boot recovered the exact names and contents without changing its
digest. Wrong serial, dirty tail and foreign header were refused unchanged.
The downloaded diagnostic archive 18395274059 (SHA-256
d9e2d7595c502a7b9e433ab9ea6cf7b25d49dd3813e0f9c8f35a3f6e5145480f)
also recorded these distinct guest outcomes.

This increment puts the privileged transaction executor behind a
kernel-selected, session-local file service. The supervisor alone selects a
volume, provisions a new file, grants a specific existing identity and lists
inventory. A bounded table of 16 capabilities then resolves each request to
that identity. READ permits inspection and verified data read, WRITE permits
content replacement, and MANAGE permits metadata rename and removal. M4-C
separates rename from WRITE; a content grant cannot rename, and a metadata
grant cannot replace file contents. Every grant requires READ;
no other rights or arbitrary raw sector/path/device selection are accepted.
The request is limited to 64 KiB, with explicit rejection rather than
truncation. The catalog format and on-disk limit are unchanged.

The service issues a kernel-held snapshot of the exact selected descriptor
and catalog generation, bound to its in-memory session epoch and grant.
Any intervening mutation makes a snapshot stale (even if it concerns a
different file). Revocation invalidates its numeric handle; a different
grant, different session or revoked grant cannot use the witness. Deletion
never reuses an identity and other handles for that removed file cannot
resolve. Authority rejection does not read or modify the medium; every
failed read scrubs the entire output. Unknown catalog change/fallback
or uncertain publication quarantines the service until a privileged
reopen and new grant, never automatically retries a write.

The QEMU catalog probe now performs its same positive operations through
the service, checks read-only write/rename/delete refusal, cross-grant
read refusal with zeroed output, wrong and revoked handles, stale
replacement/rename/read refusal and exact identity/name/length. The
independent full-disk oracle remains byte-for-byte unchanged, and the
same scope checks run on a separately booted, unchanged disk. Legacy
note fixture tests remain required. Host tests also exercise actual
removal, grant exhaustion, zeroing after partial device read, oversized
request refusal, publication uncertainty and unexpected fallback.

This is an in-kernel service with a privileged caller, not an app-callable
filesystem syscall or full userspace security boundary. The numeric
capability space is selected by trusted code, and snapshots are intentionally
not an exposed wire format. The next increment must route an actual native
app's authorized events through a kernel-selected service session; no raw
disk access or client-minted grant. General installation, concurrency,
hardware validation, stable disk ABI and old note data migration remain
outside this gate.
