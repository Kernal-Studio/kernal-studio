// FLD (flexible line distance): YSCROLL runs ahead of the raster line, which
// pushes the badlines down. The lines in between are in the idle state
// ($3FFF, or $39FF in ECM), here in every graphics mode.
#import "timeline.asm"
BasicUpstart2(start)

*=$39ff "idle in ECM"
        .byte %11000101
*=$3fff "idle"
        .byte %10110001

.var modes11 = List().add($18, $58, $38, $18, $38, $78, $58)
.var modes16 = List().add($08, $08, $08, $18, $18, $08, $18)

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillMatrix(3)
        lda #$14
        sta $d018
        jmp frame
.align $100
frame:  Sync(40)
        Poke($d016, $08, 42, 20)
        Poke($d011, $1b, 43, 20)
.var row = 51
.for (var m = 0; m < 7; m++) {
        // One row of text (badline on its first line), then 18 idle lines.
        Busy(row, 12, 55)
        .for (var l = row + 2; l < row + 26; l++) {
            .var mode = $18
            .var mode2 = $08
            .if (l >= row + 9 && l < row + 24) {
                .eval mode = modes11.get(m)
                .eval mode2 = modes16.get(m)
            }
            // Never the current line, nor the next one.
            .var y = l == row + 25 ? mod(row + 26, 8) : mod(l + 7, 8)
            Poke($d011, mode | y, l, 8)
            Poke($d016, mode2, l, 60)
        }
        .eval row = row + 26
}
        jmp frame
