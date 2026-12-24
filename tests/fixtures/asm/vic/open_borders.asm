// Open borders: RSEL cleared on line 249 (the bottom border never starts) and
// CSEL cleared around cycle 56 (the right and left borders never start). The
// write moves by one cycle per band. A sprite shows in the side border.
#import "timeline.asm"
BasicUpstart2(start)

*=$3000 "sprite"
        .fill 63, mod(i * 41 + 7, 256)
*=$3fff "idle"
        .byte %10110001

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillScreen(3)
        lda #$14
        sta $d018
        ldx #$c0
        stx $07fd
        lda #84
        sta $d00a
        lda #110
        sta $d00b
        lda #$20
        sta $d010
        sta $d015
        jmp frame
.align $100
frame:  Sync(40)
        Poke($d011, $1b, 42, 20)
        Poke($d016, $08, 43, 20)
.for (var l = 51; l < 248; l++) {
        .var bad = mod(l, 8) == 3
        .var sprite = l >= 111 && l < 132
        .if (bad) {
            // With the sprite, two stops: 48 cycles in all.
            .if (sprite) {
                Busy(l, 2, 50)
            } else {
                Busy(l, 12, 55)
            }
        } else {
            .if (sprite) {
                Busy(l, 2, 7)
            }
            // Bands of 8 lines: cycles 53 to 57.
            .var k = 53 + mod(floor((l - 51) / 8), 5)
            Poke($d016, $00, l, k)
            .if (sprite || mod(l, 4) < 3 || mod(l + 1, 8) == 3) {
                Poke($d016, $08, l, k + 6)
            } else {
                // Once in the next line: the left border opens too.
                Poke($d016, $08, l + 1, 24)
            }
        }
}
        Poke($d011, $13, 249, 20)
        jmp frame
