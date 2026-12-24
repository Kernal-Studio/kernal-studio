// Pseudo-random YSCROLL values written every 13 cycles from the same cycle of
// every frame: badlines started, cancelled and started again anywhere, in the
// idle and display states.
#import "timeline.asm"
BasicUpstart2(start)

*=$3fff "idle"
        .byte %10110001

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillMatrix(3)
        lda #$14
        sta $d018
        lda #$08
        sta $d016
        jmp frame
.align $100
frame:  Sync(44)
        ldy #0
.for (var p = 0; p < 2; p++) {
!:      lda table + p * $100,y
        sta $d011
        iny
        bne !-
}
        lda #$1b
        sta $d011
        jmp frame
.align $100
.var seed = 4711
table:
.for (var i = 0; i < $200; i++) {
        .eval seed = mod(seed * 1103 + 12345, 65536)
        .byte $18 | mod(floor(seed / 256), 8)
}
