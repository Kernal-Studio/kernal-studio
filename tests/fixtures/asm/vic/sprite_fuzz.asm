// Pseudo-random values in $D017 (vertical expansion) written from the same
// cycle of every frame, with the eight sprites active most of the time and no
// badline (DEN off on line 48): the writes land on every cycle the CPU has.
#import "timeline.asm"
BasicUpstart2(start)

*=$3000 "sprites"
        .fill $200, mod(i * 41 + floor(i / 3) * 7, 256)

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillScreen(0)
        lda #$14
        sta $d018
        lda #$08
        sta $d016
        ldx #7
!:      txa
        clc
        adc #$c0
        sta $07f8,x
        lda #1
        sta $d027,x
        dex
        bpl !-
        .for (var n = 0; n < 8; n++) {
            lda #40 + n * 28
            sta $d000 + 2 * n
        }
        lda #0
        sta $d010
        lda #$ff
        sta $d015
        jmp frame
.align $100
frame:  Sync(44)
        Poke($d011, $0b, 46, 20)
        Poke($d011, $1b, 49, 20)
.for (var p = 0; p < 3; p++) {
        .for (var n = 0; n < 8; n++) {
            lda #56 + p * 62 + n * 3
            sta $d001 + 2 * n
        }
        ldy #0
!:      lda table + p * $100,y
        sta $d017
        iny
        bne !-
}
        lda #0
        sta $d017
        jmp frame
.align $100
.var seed = 815
table:
.for (var i = 0; i < $300; i++) {
        .eval seed = mod(seed * 1103 + 12345, 65536)
        .byte floor(seed / 256)
}
