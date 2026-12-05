# K.3v: independently linked native ELF fixture

Build with GNU binutils for x86-64:

    bash scripts/build-native-app-fixture.sh

The generated ELF is built entirely outside the kernel crate. Its own
linker script emits a relocation-free ET_DYN with executable text at
load bias + 0 and writable data at load bias + 0x2000; the latter has a
four-byte initializer and a 32-byte zero-fill tail. It deliberately has no Linux syscall or dependency. The entry
reads mapped data with RIP-relative addressing, round-trips a value
through the user stack, stores it in zero-fill memory, and exits through
a fixture-only interrupt.
The file is a loader test input, not a bootable image or shipped app.

Run the production ELF preflight and segment materializer on it:

    bash scripts/check-native-app-fixture.sh

CI checks a repeated build is identical, the RX and RW pages are
separate, and the payload and zero-fill bytes materialize correctly.
It attaches the independent ELF to the CI run for later loader work.
Normal Sorveth boot does not include the fixture. In the QEMU regression,
the loader materializes the image at the dynamic slot bias. The scheduler
audits the RX code, RW/NX stack at bias + 0x1000, and RW/NX image data with
distinct owned frames. It enters the ELF's validated entry point in CPL3
and accepts completion only from the armed post-trap instruction address.
The supervisor checks the stack write and the data result, then verifies
exact frame-ledger balance and retirement of the task and root. The fixed
broker and fault regressions run afterward unchanged.

This is not a general ELF launcher or a public app ABI. The layout and
completion trap are intentionally restricted to this QEMU fixture.
