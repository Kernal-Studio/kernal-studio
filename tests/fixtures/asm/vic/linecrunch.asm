// Line crunch: a badline cancelled before cycle 14 does not reset RC; the row
// is then over after one line and VCBASE advances by 40. The cancelling write
// moves by one cycle per band, then comes after the badline (cycles 56 to
// 60), around the decision to leave the display state.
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
.var cancel = List().add(6, 7, 8, 9, 10, 11, 12, 56, 57, 58, 59, 60)
frame:  Sync(40)
        Poke($d011, $18 | mod(50, 8), 42, 20)
.for (var b = 0; b < cancel.size(); b++) {
        .var l = 53 + b * 16
        .var k = cancel.get(b)
        // Badline armed on the line before.
        Poke($d011, $18 | mod(l, 8), l - 1, 30)
        .if (k < 20) {
            Poke($d011, $18 | mod(l - 1, 8), l, k)
            .if (k == 12) {
                Busy(l, 13, 14)
            }
            // Three more crunched lines in a row.
            .for (var j = 1; j < 4; j++) {
                Poke($d011, $18 | mod(l + j, 8), l + j - 1, 40)
                Poke($d011, $18 | mod(l + j - 1, 8), l + j, 11)
            }
            // Then a normal row.
            Poke($d011, $18 | mod(l + 4, 8), l + 3, 40)
            Busy(l + 4, 12, 55)
            Poke($d011, $18 | mod(l + 2, 8), l + 5, 40)
            Poke($d011, $18 | mod(l + 9, 8), l + 10, 4)
        } else {
            // Badline, then cancelled around cycle 58 of the row's last line.
            Busy(l, 12, 55)
            Poke($d011, $18 | mod(l + 7, 8), l + 1, 20)
            Busy(l + 7, 12, 55)
            Until(l + 7, 10 - (60 - k) )
            lda #$18 | mod(l + 6, 8)
            sta $d011
            .eval now = now + 6 + 43
            Poke($d011, $18 | mod(l + 6, 8), l + 9, 20)
        }
}
        jmp frame
