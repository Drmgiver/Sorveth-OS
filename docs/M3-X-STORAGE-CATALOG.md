# M3-X: reusable extent catalog (host prototype)

M3-W proved four native note identities across independent guest boots. Their
sector pairs are fixed; adding more identities is not a scalable storage model.
This increment introduces a separate, heap-free metadata planner in
`sorveth-note::catalog`. The existing guest and legacy note disk are unchanged.
There is no general filesystem, app file API, or automatic migration yet.

## Dedicated experimental volume layout

Two 512-byte metadata sectors (0 and 1) contain independent catalog generations.
The remaining sectors form a contiguous-extent pool. An explicit caller-provided
nonzero 128-bit volume ID and exact sector capacity are included in each catalog.
Each active catalog contains up to eight entries with monotonic, nonzero file
IDs, UTF-8 names (up to 32 bytes, no separators or controls), starting LBA,
byte length and CRC-32. Empty files have no extent. File bodies are arbitrary
bytes, not restricted to UTF-8 or to one sector. The size limit is the smaller of
the volume capacity and the 32-bit length field. Fragmentation and full catalogs
are reported rather than silently truncating or overwriting data.

The header uses little-endian integers: magic at 0, format version at 8,
reserved zero at 10, volume ID at 12, sector count at 28, generation at 32,
next ID at 40, CRC at 44 (zeroed for CRC computation). Entries start at 48
with stride 56: ID, start, length, data CRC (four bytes each), name (32 bytes),
eight reserved zero bytes. Remaining bytes must be zero. The parser rejects
duplicate identities/names, overlapping extents, invalid lengths/ranges,
noncanonical names, foreign volumes and malformed records even with a valid CRC.
Matching-generation contradictory snapshots are refused. A damaged compatible
snapshot can be read around; a foreign header is refused conservatively.

## Transaction ordering

The privileged caller must bind an explicitly dedicated blank volume before
initialization; two blank catalog sectors are not proof of a blank disk.
Never format or mount an existing note fixture as this format. For normal
operations, read both metadata sectors, validate geometry, and serialize writers.
The pure planner allocates contiguous space without intersecting extents from
either intact metadata snapshot. It emits a data extent and a *single* alternate
metadata sector. The caller must write zero-padded data sectors, flush and
verify length/CRC readback, then publish and flush the alternate metadata
sector and reread both catalogs. Do not publish if data verification fails.
The old active snapshot survives interrupted writes. Removal retires an extent
only after no intact snapshot references it. Rename and delete are metadata-only.
The planner rejects exhausted counters and has no raw disk or capability access.

CRC detects accidental corruption, not malicious writes or authorization.
Same-name matching is exact UTF-8 bytes, not Unicode normalization. This is
a bounded prototype, not a stable disk format. No driver claims, hardware
recovery claims, or migration promises follow from these host tests.

## Validation and next step

Host tests simulate multi-sector writes, independent catalog reads, stable
identity on rename, deletion/empty file, data witness, interruption before
publishing and torn metadata, reclaim after fallback retirement, foreign,
conflicting, malformed checksummed records, capacity and exhaustion.
Next: bind a separate disposable VM volume, enforce scoped authorization and
transaction ordering in a privileged storage service, add byte-level disk
oracles and fresh-boot recovery before using it in the Notes app.

## M3-Y: serialized transaction executor and native fixture gate

`catalog_io::Volume` binds an exclusively borrowed, already authorized block
device. It constructs private plans from the current metadata, scans the entire
device before explicit initialization, writes zero-padded data, flushes and
compares each actual readback sector, rereads unchanged old catalog sectors, then
publishes and flushes exactly the alternate catalog. It checks both catalog
sectors byte-for-byte after publication. A failure after attempted publication
is explicitly uncertain; reopen instead of assuming that the old revision won.
File reads are identity-scoped, verify CRC/length and padding, and scrub the
destination on failure. Host tests inject an I/O failure at every operation
boundary and check that the old or fully verified new revision remains.

A separate feature-only QEMU probe binds a 2 MiB secondary IDE device with
serial SVCAT-VM-DATA-ONLY, not the existing note serial. The same bounded
controller checks and explicit sector limit apply. It exercises a new catalog,
two variable-sized files, copy-on-write replacement and metadata-only rename,
then checks readback. The guest smoke script independently reconstructs the entire
raw image with Python CRCs, boots a new VM, checks exact names and bytes again,
and requires the disk SHA to stay unchanged. Wrong serial, dirty tail despite
blank metadata, and legacy foreign header must be refused without modifying
their disks. This native gate is not yet a general file API or integration into
the Notes UI, and must pass CI before being called guest-verified.
