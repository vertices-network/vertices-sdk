/* QEMU virt only. Fail the link if code or globals reach the painted stack. */
ENTRY(_start)
MEMORY { ram (rwx) : ORIGIN = 0x80000000, LENGTH = 512K }
PHDRS { code PT_LOAD FLAGS(5); data PT_LOAD FLAGS(6); }
SECTIONS {
  .text : { KEEP(*(.entry)) *(.text*) } > ram :code
  .rodata : { *(.rodata* .srodata*) } > ram
  .data : { *(.data* .sdata*) } > ram :data
  .bss (NOLOAD) : { *(.bss* .sbss* COMMON) } > ram
  .stack (NOLOAD) : ALIGN(16) {
    bottom = .;
    . += DEFINED(compare) ? 128K : 64K;
    top = .;
  } > ram
}
