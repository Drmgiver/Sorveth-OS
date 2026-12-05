/* SPDX-License-Identifier: GPL-3.0-only */
/* Test-only Sorveth completion trap, not a production or Linux ABI. */
.section .text,"ax",@progbits
.global _start
.type _start,@function
_start:
    movl fixture_input(%rip), %eax
    addl $1, %eax
    pushq %rax
    popq %rdx
    movl %edx, fixture_output(%rip)
    xorl %edx, %edx
    xorl %r8d, %r8d
    xorl %r9d, %r9d
    movl $0x1001, %eax
    int $0x80
    ud2
.size _start, .-_start

.section .data,"aw",@progbits
.balign 4
fixture_input:
    .long 0x534f5256

.section .bss,"aw",@nobits
.balign 4
fixture_output:
    .zero 32
