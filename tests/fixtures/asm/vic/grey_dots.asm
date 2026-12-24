// Grey dots of the later VIC-IIs (8565, 8562): on each line, one color
// register ($D020-$D02E) is written on a pseudo-random cycle, with a
// pseudo-random value. On an 8565 the last pixel drawn with that register
// before the write turns light grey; a pixel drawn with another register
// does not. Text rows (multicolor from line 95) from line 51 to 138, then
// the idle state, with eight sprites (four multicolor, two expanded) over
// lines 150 to 191 and the side borders.
#import "timeline.asm"
BasicUpstart2(start)

.var seed = 1847
// Lehmer generator (products stay exact in a double), high bits.
.function next(n) {
    .eval seed = mod(seed * 16807, 2147483647)
    .return mod(floor(seed / 8388608), n)
}

.const IDLE = 139
.const SPRITE_TOP = 150
.const SPRITE_BOTTOM = 191

*=$3fc0 "sprite"
.for (var i = 0; i < 64; i++) {
        .byte next(256)
}

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
        FillMatrix(3)
        ldx #7
!:      lda #$ff
        sta $07f8,x
        txa
        asl
        tay
        lda xs,x
        sta $d000,y
        lda #SPRITE_TOP
        sta $d001,y
        txa
        clc
        adc #8
        sta $d027,x
        dex
        bpl !-
        lda #$81
        sta $d010
        lda #$0f
        sta $d01c
        lda #$30
        sta $d01d
        lda #$a0
        sta $d01b
        lda #$09
        sta $d025
        lda #$0a
        sta $d026
        lda #$ff
        sta $d015
        jmp frame
xs:     .byte 10, 40, 90, 130, 170, 220, 255, 20

.align $100
frame:  Sync(40)
        Poke($d016, $08, 42, 20)
        Poke($d011, $1b, 43, 20)
.for (var l = 51; l <= 250; l++) {
        // YSCROLL: 3 for the text rows, then never this line nor the next.
        .var y = l < IDLE - 1 ? 3 : mod(l + 7, 8)
        .var badline = l < IDLE - 1 && mod(l, 8) == 3
        // Half of the writes on the border and background colors, which
        // most pixels use.
        .var reg = next(2) == 0 ? $d020 + next(2) : $d020 + next(15)
        .var value = next(256)
        .var cycle = 16 + next(37)
        .if (l == 95) {
            Poke($d016, $18, l, 4)
        }
        .if (l == IDLE - 2) {
            Poke($d011, $18 | y, l, 10)
        }
        .if (badline) {
            Busy(l, 12, 55)
        } else {
            Poke(reg, value, l, cycle)
        }
        // Sprite DMA: the CPU stops from cycle 55 to cycle 10 of the next
        // line (approximately: the writes only need to spread over the line).
        .if (l >= SPRITE_TOP - 1 && l <= SPRITE_BOTTOM) {
            Busy(l, 55, 74)
        }
}
        jmp frame
