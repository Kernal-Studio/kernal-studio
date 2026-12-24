// FLI: a badline on every line of a multicolor bitmap, with another video
// matrix each time. The badline starts on a different cycle in each band:
// after cycle 11, the first columns are read while the CPU still has the bus
// ($FF, color from the instruction being fetched). The instruction that
// follows the write changes too.
#import "timeline.asm"
BasicUpstart2(start)

*=$4000 "matrices"
        .fill $2000, mod(i * 7 + floor(i / 40) * 3 + floor(i / 1024) * 29, 256)
*=$6000 "bitmap"
        .fill $2000, mod(i * 37 + floor(i / 8) * 11, 256)

*=$8000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillScreen(3)
        lda $dd00
        and #$fc
        ora #$02        // bank 1
        sta $dd00
        lda #$18
        sta $d016
        jmp frame
.align $100
frame:  Sync(40)
        Poke($d011, $38, 42, 20)
        Poke($d018, $08, 50, 40)
.for (var l = 51; l < 243; l++) {
        .var k = 10 + floor((l - 51) / 24)
        Poke($d011, $38 | mod(l, 8), l, k)
        .var length = 0
        .if (mod(l, 3) == 0) {
            bit $ea
            .eval length = 3
        }
        .if (mod(l, 3) == 1) {
            inx
            .eval length = 2
        }
        // The CPU stops right after the write, and resumes on cycle 55.
        .eval now = now + length + 55 - max(k + 1, 12)
        lda #(mod(l + 1, 8) << 4) | $08
        sta $d018
        .eval now = now + 6
}
        jmp frame
