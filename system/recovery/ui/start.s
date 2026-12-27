	.globl _start
_start:
	mov x0, sp
	mov x1, #0
	adrp x2, :got:main
	ldr x2, [x2, :got_lo12:main]
	adr x3, none
	mov x29, #0
	mov x30, #0
	b __libc_init
	.section .rodata
	.balign 8
none:	.quad 0, 0, 0
