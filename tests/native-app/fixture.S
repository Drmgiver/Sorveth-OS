/* SPDX-License-Identifier: GPL-3.0-only */
/* This loader fixture is not a runnable Linux program or a kernel probe. */
.section .text,"ax",@progbits
.global _start
.type _start,@function
_start:
    movl fixture_input(%rip), %eax
    addl $1, %eax
    movl %eax, fixture_output(%rip)
1:
    pause
    jmp 1b
.size _start, .-_start

.section .data,"aw",@progbits
.balign 4
fixture_input:
    .long 0x534f5256

.section .bss,"aw",@nobits
.balign 4
fixture_output:
    .zero 32
