; Test program for 64tass: included files, macros, loops and scopes.
* = $0801
        .word next, 10
        .null $9e, format("%d", start)
next
        .word 0

        .include "lib/macros.asm"

SCREEN = $0400
start   ldx #0
loop    jsr draw.char
        #border 5
        inx
        cpx #DRAWN
        bne loop
done    jmp done

        .include "lib/draw.asm"

        .if NTSC
speed   .byte 60
        .else
speed   .byte 50
        .fi
machine .byte C128 ? 128 : 64
        .for i := 0, i < 3, i += 1
        .byte i
        .next
