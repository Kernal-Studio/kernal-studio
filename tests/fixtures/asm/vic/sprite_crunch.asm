// Sprite crunch: clearing the vertical expansion on cycle 15 mixes MC and
// MCBASE; the sprite goes on from another row, or starts again. Here the
// write comes every third line, on cycles 14 to 17. The eight sprites start on
// successive lines: each one is crunched on other rows. DEN is off on line
// 48: there is no badline.
#import "timeline.asm"
BasicUpstart2(start)

*=$3000 "sprites"
        .fill $200, mod(i * 41 + floor(i / 3) * 7, 256)
*=$3fff "idle"
        .byte 0

*=$4000 "program"
start:  sei
        Colors(14, 6, 2, 5, 7)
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
            lda #40 + n * 36
            sta $d000 + 2 * n
        }
        lda #$c0        // sprites 6 and 7 beyond X = 255
        sta $d010
        lda #(40 + 6 * 36) & $ff
        sta $d00c
        jmp frame
.align $100
frame:  Sync(40)
        Poke($d011, $0b, 42, 20)
        Poke($d011, $1b, 49, 20)
.const Y = 60
        .for (var n = 0; n < 8; n++) {
            Poke($d001 + 2 * n, Y + n, 51, 1 + 6 * (n + 1))
        }
        Poke($d017, $ff, 52, 20)
        Poke($d015, $ff, 52, 30)
        // Stops of the CPU, from cycle 55 to the next line once sprite 3 is on.
        .for (var l = Y; l < Y + 60; l++) {
            Busy(l, 55, 60 + 2 * min(l - Y, 7))
        }
        .var cycles = List().add(15, 15, 14, 16, 15, 17, 15, 15)
        .for (var i = 0; i < cycles.size(); i++) {
            Poke($d017, $00, Y + 9 + 3 * i, cycles.get(i))
            Poke($d017, $ff, Y + 9 + 3 * i, 40)
        }
        WaitLine(240)
        lda #0
        sta $d015
        jmp frame
