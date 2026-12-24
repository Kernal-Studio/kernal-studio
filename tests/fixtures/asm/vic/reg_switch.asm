// Registers written in the middle of a line: on each line, one of the
// character set and video matrix pointers ($D018), CSEL and XSCROLL
// ($D016), RSEL ($D011), the sprite registers (X, X MSB, enable,
// priority, multicolor, X expansion) and the sprite colors, with a
// pseudo-random value, on a pseudo-random cycle from 16 to 56. Eight
// sprites expanded vertically, spread over the display; text rows on every
// line. The sprites' DMA delays the CPU, so the writes drift: they land on
// every cycle. Character sets, sprites and idle bytes are pseudo-random
// RAM.
#import "timeline.asm"
BasicUpstart2(start)

.var seed = 2718
// Lehmer generator (products stay exact in a double), high bits.
.function next(n) {
    .eval seed = mod(seed * 16807, 2147483647)
    .return mod(floor(seed / 8388608), n)
}

*=$2000 "graphics"
.for (var i = $2000; i < $4000; i++) {
    .byte next(256)
}


*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillMatrix(3)
        ldx #7
!:      txa
        clc
        adc #$80
        sta $07f8,x
        dex
        bpl !-
        jmp frame
.align $100
frame:  lda #$1a
        sta $d018
        lda #$ff
        sta $d015
        sta $d017
        lda #0
        sta $d010
        sta $d01b
        sta $d01c
        sta $d01d
.for (var n = 0; n < 8; n++) {
        lda #24 + n * 40
        sta $d000 + 2 * n
        lda #44 + n * 26
        sta $d001 + 2 * n
        lda #n + 1
        sta $d027 + n
}
        lda #9
        sta $d025
        lda #11
        sta $d026
        Sync(40)
        Poke($d016, $08, 42, 20)
        Poke($d011, $1b, 43, 20)
.for (var l = 51; l <= 250; l++) {
        .var badline = mod(l, 8) == 3
        .var cycle = 16 + next(41)
        // Right after the line's start, no wait of 1 cycle.
        .if (cycle == 17) .eval cycle = 16
        .var kind = next(10)
        .if (badline) {
            Busy(l, 12, 55)
        } else .if (kind == 0) {
            // Video matrix at $0400, character set at $2000 to $3800.
            Poke($d018, $18 + 2 * next(4), l, cycle)
        } else .if (kind == 1) {
            // CSEL, MCM and XSCROLL.
            Poke($d016, next(2) * $08 | next(2) * $10 | next(8), l, cycle)
        } else .if (kind == 2) {
            // RSEL.
            Poke($d011, $13 | next(2) * $08, l, cycle)
        } else .if (kind == 3) {
            Poke($d000 + 2 * next(8), next(256), l, cycle)
        } else .if (kind == 4) {
            Poke($d010, next(256), l, cycle)
        } else .if (kind == 5) {
            Poke($d015, next(256), l, cycle)
        } else .if (kind == 6) {
            Poke($d01b, next(256), l, cycle)
        } else .if (kind == 7) {
            Poke($d01c, next(256), l, cycle)
        } else .if (kind == 8) {
            Poke($d01d, next(256), l, cycle)
        } else {
            Poke($d025 + next(10), next(16), l, cycle)
        }
}
        jmp frame
