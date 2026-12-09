/* SPDX-License-Identifier: GPL-3.0-only */
/* Study Board: an independently linked Sorveth event-to-frame app. */
.section .text,"ax",@progbits
.global _start
.type _start,@function
_start:
    /* A fixed, versioned mailbox: previous selection and one action.
       View state comes back with the frame, not from a retained root. */
    xorl %r10d, %r10d
    cmpb $1, mailbox(%rip)
    jne selected
    cmpb $1, mailbox+2(%rip)
    jne selected
    movzbl mailbox+1(%rip), %r10d
    incl %r10d
    cmpl $4, %r10d
    jbe selected
    movl $1, %r10d
selected:
    movb %r10b, surface+132(%rip)
    /* Write version, width, height and stride, then compute a bar chart
       from this client's four local study tallies. No screen mapping. */
    leaq surface(%rip), %rdi
    movl $0x10081001, (%rdi)
    addq $4, %rdi
    leaq tallies(%rip), %rsi
    xorl %ecx, %ecx
row:
    xorl %edx, %edx
column:
    movl %edx, %r8d
    shrl $2, %r8d
    movzbl (%rsi,%r8), %r9d
    addl %ecx, %r9d
    xorl %eax, %eax
    cmpl $8, %r9d
    jb store
    testl $1, %edx
    jnz store
    leal 1(%r8), %eax
    cmpl %r10d, %eax
    jne normal_color
    movl $3, %eax
    jmp store
normal_color:
    /* Keep the original bar colors when there is no selection;
       for selected views use violet only for the highlighted bar. */
    andl $3, %eax
    jnz existing_color
    incl %eax
existing_color:
    testl %r10d, %r10d
    jz store
    cmpl $3, %eax
    jne store
    movl $1, %eax
store:
    movb %al, (%rdi)
    incq %rdi
    incl %edx
    cmpl $16, %edx
    jb column
    incl %ecx
    cmpl $8, %ecx
    jb row
    xorl %edx, %edx
    xorl %r8d, %r8d
    xorl %r9d, %r9d
    movl $0x1001, %eax
    int $0x80
    ud2
.size _start, .-_start

.section .data,"aw",@progbits
mailbox:
    .long 0
tallies:
    .byte 2, 6, 4, 7

.section .bss,"aw",@nobits
.balign 4
surface:
    .zero 133
