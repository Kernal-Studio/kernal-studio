// VSP (DMA delay): a badline that starts in the middle of an idle line. VC
// then counts fewer than 40 characters and the rest of the screen shifts.
// Each band of 10 lines starts its badline one cycle later than the previous
// one, from cycle `FIRST`.
#import "timeline.asm"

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
frame:  Sync(40)
        Poke($d011, $18 | mod(50, 8), 42, 20)
        Poke($d011, $18 | mod(50, 8), 49, 5)
.for (var b = 0; b < 19; b++) {
        .var l = 52 + b * 10
        .var k = FIRST + b
        .if (b == 0) {
            Poke($d011, $18 | mod(l - 3, 8), 50, 62)
        }
        Poke($d011, $18 | mod(l, 8), l, k)
        .if (k < 54) {
            Busy(l, max(k + 1, 12), 55)
        }
        Poke($d011, $18 | mod(l + 1, 8), l + 2, 20)
        Poke($d011, $18 | mod(l + 7, 8), l + 8, 20)
}
        jmp frame
