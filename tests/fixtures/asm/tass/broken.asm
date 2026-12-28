; Errors, one of them in an included file; without PAL, only a warning.
* = $c000
        .cwarn true, "be careful"
        .if PAL
        lda #300
        .include "lib/broken.asm"
C64 = 1
        .fi
        rts
