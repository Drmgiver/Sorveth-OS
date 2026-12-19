/* SPDX-License-Identifier: GPL-3.0-only */
/* Native Notes: a bounded event-to-draft client, not a raw disk client.
   The kernel owns window composition and persistence. */
.section .text,"ax",@progbits
.global _start
.type _start,@function
_start:
    incq session_events(%rip)
    leaq mailbox(%rip), %rsi
    leaq result(%rip), %rdi
    cmpb $1, (%rsi)
    jne finish
    movzbl 1(%rsi), %eax
    cmpb $3, %al
    jb edit
    cmpb $5, %al
    ja finish
    /* The trusted UI grants one operation. No filename, disk or payload. */
    cmpw $0, 2(%rsi)
    jne finish
    movb $1, (%rdi)
    movb %al, 1(%rdi)
    jmp finish
edit:
    movzbl 3(%rsi), %ecx
    cmpl $72, %ecx
    ja finish
    /* Validate and copy the incoming text, without reading past its length. */
    xorl %r8d, %r8d
copy:
    cmpl %ecx, %r8d
    jae event
    movb 4(%rsi,%r8), %al
    call supported
    testb %dl, %dl
    jz finish
    movb %al, 4(%rdi,%r8)
    incl %r8d
    jmp copy
event:
    movb $1, (%rdi)
    movb %cl, 2(%rdi)
    cmpb $1, 1(%rsi)
    je append
    cmpb $2, 1(%rsi)
    jne invalid
    cmpb $0, 2(%rsi)
    jne invalid
    testl %ecx, %ecx
    jz unchanged
    decl %ecx
    movb $0, 4(%rdi,%rcx)
    jmp changed
append:
    movb 2(%rsi), %al
    call supported
    testb %dl, %dl
    jz invalid
    cmpl $72, %ecx
    je full
    movb %al, 4(%rdi,%rcx)
    incl %ecx
changed:
    movb %cl, 2(%rdi)
    movb $1, 1(%rdi)
    jmp finish
unchanged:
    movb $2, 1(%rdi)
    jmp finish
full:
    movb $3, 1(%rdi)
    jmp finish
invalid:
    movb $0, 1(%rdi)
    jmp finish

/* AL input, DL result. Only the editor's uppercase ASCII subset. */
supported:
    xorl %edx, %edx
    cmpb $32, %al
    je valid
    cmpb $48, %al
    jb done
    cmpb $57, %al
    jbe valid
    cmpb $65, %al
    jb done
    cmpb $90, %al
    ja done
valid:
    movb $1, %dl
done:
    ret

finish:
    xorl %edx, %edx
    xorl %r8d, %r8d
    xorl %r9d, %r9d
    movl $0x1001, %eax
    int $0x80
    ud2
.size _start, .-_start

.section .data,"aw",@progbits
mailbox:
    .zero 76
.section .bss,"aw",@nobits
.balign 4
result:
    .zero 133

/* Pad the end of result without raising the alignment of the BSS section. */
.zero 7
session_events:
    .zero 8
