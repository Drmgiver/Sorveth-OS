/* SPDX-License-Identifier: GPL-3.0-only */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(_start)
PHDRS
{
  text PT_LOAD FLAGS(5);
  data PT_LOAD FLAGS(6);
}
SECTIONS
{
  . = 0x0;
  .text : { *(.text) } :text
  . = ALIGN(0x1000);
  .data : { *(.data) } :data
  .bss (NOLOAD) : { *(.bss) } :data
  /DISCARD/ : { *(.note*) *(.comment) *(.dynamic) *(.dynsym) *(.dynstr) *(.hash) *(.gnu.hash) }
}
