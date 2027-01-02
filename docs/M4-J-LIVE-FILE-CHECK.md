# M4-J: explicit live file integrity scan

Open Storage (F10) with no active note and press V to check the selected
catalog's live files. The scan checks sector padding and file checksums,
reporting separate counts for matching checksums, damaged payloads and
files larger than the 64 KiB per-file service limit. At most eight files
are inspected; there is no payload export, grant creation, write, flush
or repair. The same checked metadata pair must survive the entire scan,
and it must agree with the displayed allocation information and selected
catalog. An I/O error or changed metadata suppresses the summary rather
than reporting an incomplete scan as healthy. Escape closes the modal.

The scan works on surviving read-only metadata, without claiming anything
about files missing from the surviving snapshot. It does not verify
historical-only extents, unused sectors, authenticity or disk health.
Checksum matching is not proof that no data was lost. The mutation refusal
policy is unchanged. F10 itself still reads only metadata.

The native acceptance route checks healthy, corrupted, degraded and
erased-alternate fixtures and preserves independent whole-disk checks.
Host tests exercise padding, CRC, oversized entries, read failure,
stale metadata and unchanged disk. Native verification is pending.
