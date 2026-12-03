# K.3v: independently linked native ELF fixture

Build with GNU binutils for x86-64:

    bash scripts/build-native-app-fixture.sh

The generated ELF is built entirely outside the kernel crate. Its own
linker script places executable text at 0x400000 and writable data at
0x401000; the latter has a four-byte initializer and a 32-byte zero-fill
tail. It deliberately has no Linux syscall or dependency. The entry
probes the mapped data with RIP-relative addressing and then waits.
The file is a loader test input, not a bootable image or shipped app.

Run the production ELF preflight and segment materializer on it:

    bash scripts/check-native-app-fixture.sh

CI checks a repeated build is identical, the RX and RW pages are
separate, and the payload and zero-fill bytes materialize correctly.
It attaches the independent ELF to the CI run for later loader work.
Normal Sorveth boot and the previous ring-3 regression are unchanged.
This checkpoint does not map or execute the independently linked ELF
inside Sorveth. The next gate is to install this validated layout into
the dynamic address space, run it at its entry, observe the application
result through a bounded test ABI, and reclaim its mappings.
