// Multicolor text: character set at $2000, colors with and without bit 3.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$1b        // DEN, RSEL, YSCROLL = 3
        sta $d011
        lda #$18        // multicolor, 40 columns
        sta $d016
        lda #$18        // screen $0400, characters $2000
        sta $d018
        Colors(14, 6, 2, 5, 0)
        FillScreen(0)
        jmp *

*=$2000 "characters"
        .fill 2048, mod(i * 37 + floor(i / 8) * 11, 256)
