// Multicolor bitmap: bitmap at $2000, colors at $0400 and in color RAM.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$3b
        sta $d011
        lda #$18        // multicolor, 40 columns
        sta $d016
        lda #$18
        sta $d018
        Colors(14, 11, 2, 5, 7)
        FillScreen(5)
        jmp *

*=$2000 "bitmap"
        .fill 8000, mod(i * 29 + floor(i / 8) * 3, 256)
