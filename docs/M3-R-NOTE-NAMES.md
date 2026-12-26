# M3-R: authoritative note names

The existing 2 MiB disposable fixture preserves its two stable IDs, four
content sectors and generation/CRC wire format. Authoritative names use
separate explicitly mapped pairs (First sectors 4–5, Second 6–7), identity
magic SVNAM1/SVNAM2, version 1, generation, CRC and zero padding. Up to 18
uppercase ASCII letters/digits/spaces are accepted for the current native
glyph set; leading/trailing spaces and empty labels are refused. Names are
labels, not paths or keys. Opening a record still selects its stable ID.
The listing is derived afresh from authoritative name metadata, never the
sole copy of the name. A legacy blank pair yields LOCAL NOTE 1/2 without
writing; invalid metadata yields a distinct invalid state and fallback
without suppressing the previously validated note body. Never overwrite
incompatible name metadata. Alternate copies preserve the committed name.

The ordinary guarded editor consumes the chosen identity's name on
Open/Reload under its existing single-use permit. Note content saves do
not alter metadata. The native title displays the recovered name; existing
N/F5 selections remain identity-based. There is no application rename ABI
yet. A separate privileged disposable QEMU feature, qemu-note-names, only
renames the first already committed M3-Q document to DATA NOTES. It flushes
and rereads, rebuilds labels, checks both exact saved body revisions and
the other metadata pair, and on restart reads without writing. The smoke
harness verifies the exact whole-image change, cold boot, actual editor
title and body pixels, wrong-device refusal and damaged/foreign-name fallback.

No arbitrary sector access, general filesystem, untrusted client rename
authority, or hardware support is established. A trusted native naming
interaction and browse/selection view are future work; the derived
listing can be recreated independently of the authoritative label.
