// Extended background color mode (ECM) with the character ROM.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$5b        // ECM, DEN, RSEL, YSCROLL = 3
        sta $d011
        lda #$08
        sta $d016
        lda #$14        // screen $0400, character ROM
        sta $d018
        Colors(14, 6, 2, 5, 7)
        FillScreen(3)
        jmp *
