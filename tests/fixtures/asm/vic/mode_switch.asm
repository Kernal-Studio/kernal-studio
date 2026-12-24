// Graphics mode changed in the middle of a line: on each line, a mode (ECM,
// BMM, MCM) and an XSCROLL are set on cycle 4 and 10, then $D011 (ECM, BMM)
// or $D016 (MCM) is written on a pseudo-random cycle from 16 to 54. Text
// rows (display state) from line 51 to 138, idle state from line 139 on.
// Character set, bitmap and idle bytes are pseudo-random RAM.
#import "timeline.asm"
BasicUpstart2(start)

.var seed = 4711
// Lehmer generator (products stay exact in a double), high bits.
.function next(n) {
    .eval seed = mod(seed * 16807, 2147483647)
    .return mod(floor(seed / 8388608), n)
}

// Bitmap ($2000) and character set ($2800), and the idle bytes.
*=$2000 "graphics"
.for (var i = $2000; i < $4000; i++) {
    .if (i == $39ff) {
        .byte %11000101     // idle byte in ECM
    } else .if (i == $3fff) {
        .byte %10110001     // idle byte
    } else {
        .byte next(256)
    }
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
        // YSCROLL: 3 for the text rows, then never this line nor the next.
        .var y = l < IDLE - 1 ? 3 : mod(l + 7, 8)
        .var badline = l < IDLE - 1 && mod(l, 8) == 3
        .var ecm = next(2)
        .var bmm = next(2)
        .var mcm = next(2)
        .var xscroll = next(8)
        .var reg = next(2)
        .var cycle = 16 + next(39)
        // Right after the write on cycle 10, no wait of 1 cycle.
        .if (cycle == 17) .eval cycle = 16
        Poke($d016, $08 | mcm * $10 | xscroll, l, 4)
        Poke($d011, $18 | ecm * $40 | bmm * $20 | y, l, 10)
        .if (badline) {
            Busy(l, 12, 55)
        } else .if (reg == 0) {
            // Another ECM / BMM pair.
            .var mode = ecm * 2 + bmm
            .eval mode = mod(mode + 1 + next(3), 4)
            Poke($d011, $18 | floor(mode / 2) * $40 | mod(mode, 2) * $20 | y, l, cycle)
        } else {
            Poke($d016, $08 | (1 - mcm) * $10 | xscroll, l, cycle)
        }
}
        jmp frame
