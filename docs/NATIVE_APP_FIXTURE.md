# K.3v: independently linked native ELF fixture

Build with GNU binutils for x86-64:

    bash scripts/build-native-app-fixture.sh

The generated ELF is built entirely outside the kernel crate. Its own
linker script emits a relocation-free ET_DYN with executable text at
load bias + 0 and writable data at load bias + 0x1000; the latter has a four-byte initializer and a 32-byte zero-fill
tail. It deliberately has no Linux syscall or dependency. The entry
probes the mapped data with RIP-relative addressing and then waits.
The file is a loader test input, not a bootable image or shipped app.

Run the production ELF preflight and segment materializer on it:

    bash scripts/check-native-app-fixture.sh

CI checks a repeated build is identical, the RX and RW pages are
separate, and the payload and zero-fill bytes materialize correctly.
It attaches the independent ELF to the CI run for later loader work.
Normal Sorveth boot does not include the fixture. In the QEMU regression,
a test-only build embeds the independently generated file. K.3w validates
its plan at the real dynamic slot's load bias, maps one RX code frame and
one RW/NX data frame, compares their contents, audits the page tables,
and retires the mappings and root with exact frame-ledger balance.
The existing ring-3 regression then runs unchanged.

This checkpoint does not execute the fixture. The bounded mapping proof
uses the existing second leaf for the data segment, so that process has
no stack and is never scheduled. The next gate is a distinct stack leaf,
guest entry at the validated address, an observable result, and teardown.
