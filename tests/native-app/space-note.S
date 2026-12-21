/* SPDX-License-Identifier: GPL-3.0-only */
/* Native Notes keeps its bounded draft in the resident app mapping.
   The kernel validates UI snapshots and owns persistence. */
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
    cmpb $6, %al
    je load_draft
    cmpb $3, %al
    jb edit
    cmpb $5, %al
    ja finish
    /* Storage receipts carry no draft, generation, or pointer. */
    cmpw $0, 2(%rsi)
    jne finish
    movb $1, (%rdi)
    movb %al, 1(%rdi)
    jmp finish

load_draft:
    cmpb $0, 2(%rsi)
    jne finish
    movzbl 3(%rsi), %ecx
    cmpl $72, %ecx
    ja finish
    /* Validate the entire fixed input before changing resident bytes. */
    xorl %r8d, %r8d
validate_draft:
    cmpl $72, %r8d
    je install_draft
    movb 4(%rsi,%r8), %al
    cmpl %ecx, %r8d
    jae check_padding
    call supported
    testb %dl, %dl
    jz finish
    jmp next_byte
check_padding:
    testb %al, %al
    jnz finish
next_byte:
    incl %r8d
    jmp validate_draft
install_draft:
    movb %cl, draft_len(%rip)
    movb $1, draft_loaded(%rip)
    leaq 4(%rsi), %rsi
    leaq draft(%rip), %rdi
    movl $72, %ecx
    cld
    rep movsb
    movb $6, %al
    jmp snapshot

edit:
    cmpb $1, draft_loaded(%rip)
    jne finish
    cmpb $0, 3(%rsi)
    jne finish
    leaq draft(%rip), %r8
    movzbl draft_len(%rip), %ecx
    cmpl $72, %ecx
    ja finish
    cmpb $1, %al
    je append
    cmpb $2, %al
    jne finish
    cmpb $0, 2(%rsi)
    jne finish
    testl %ecx, %ecx
    jz unchanged
    decl %ecx
    movb $0, (%r8,%rcx)
    jmp changed
append:
    movb 2(%rsi), %al
    call supported
    testb %dl, %dl
    jz finish
    cmpl $72, %ecx
    je full
    movb %al, (%r8,%rcx)
    incl %ecx
changed:
    movb %cl, draft_len(%rip)
    movb $1, %al
    jmp snapshot
unchanged:
    movb $2, %al
    jmp snapshot
full:
    movb $3, %al
snapshot:
    leaq result(%rip), %rdi
    movb $1, (%rdi)
    movb %al, 1(%rdi)
    movzbl draft_len(%rip), %ecx
    movb %cl, 2(%rdi)
    addq $4, %rdi
    leaq draft(%rip), %rsi
    cld
    rep movsb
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
/* These application bytes are not cleared between dispatches. */
draft_loaded:
    .zero 1
draft_len:
    .zero 1
draft:
    .zero 72
