// Fine scrolling: XSCROLL = 5, YSCROLL = 6, 38 columns and 24 rows.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$16        // DEN, 24 rows, YSCROLL = 6
        sta $d011
        lda #$05        // 38 columns, XSCROLL = 5
        sta $d016
        lda #$14
        sta $d018
        Colors(14, 6, 2, 5, 7)
        FillScreen(1)
        jmp *
