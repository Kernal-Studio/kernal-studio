// Standard (hires) bitmap: bitmap at $2000, colors at $0400.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$3b        // BMM, DEN, RSEL, YSCROLL = 3
        sta $d011
        lda #$08
        sta $d016
        lda #$18        // matrix $0400, bitmap $2000
        sta $d018
        Colors(14, 6, 2, 5, 7)
        FillScreen(0)
        jmp *

*=$2000 "bitmap"
        .fill 8000, mod(i * 13 + floor(i / 320) * 7, 256)
