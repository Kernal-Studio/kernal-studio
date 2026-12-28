; Included first.
DRAWN = 5
border  .macro
        lda #\1
        sta $d020
        .endm
