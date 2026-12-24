// XSCROLL changed in the middle of a line: on each line, a mode (hires or
// multicolor text, hires or multicolor bitmap) and an XSCROLL are set on
// cycle 4, then $D016 is written on a pseudo-random cycle from 12 to 56
// with another XSCROLL (and the same MCM). Text rows (display state) from
// line 51 to 138, idle state from line 139 on. Character set, bitmap and
// idle bytes are pseudo-random RAM.
#import "timeline.asm"
BasicUpstart2(start)

.var seed = 8191
// Lehmer generator (products stay exact in a double), high bits.
.function next(n) {
    .eval seed = mod(seed * 16807, 2147483647)
    .return mod(floor(seed / 8388608), n)
}

*=$2000 "graphics"
.for (var i = $2000; i < $4000; i++) {
    .byte next(256)
}

.const IDLE = 139

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillMatrix(3)
        lda #$1a
        sta $d018
        jmp frame
.align $100
frame:  Sync(40)
        Poke($d016, $08, 42, 20)
        Poke($d011, $1b, 43, 20)
.for (var l = 51; l <= 250; l++) {
        .var y = l < IDLE - 1 ? 3 : mod(l + 7, 8)
        .var badline = l < IDLE - 1 && mod(l, 8) == 3
        .var bmm = next(2)
        .var mcm = next(2)
        .var xscroll = next(8)
        .var other = mod(xscroll + 1 + next(7), 8)
        .var cycle = 12 + next(45)
        Poke($d016, $08 | mcm * $10 | xscroll, l, 4)
        Poke($d011, $18 | bmm * $20 | y, l, 10)
        .if (badline) {
            Busy(l, 12, 55)
        } else {
            // Right after the write on cycle 10, no wait of 1 cycle.
            .if (cycle <= 17) .eval cycle = 16
            Poke($d016, $08 | mcm * $10 | other, l, cycle)
        }
}
        jmp frame
