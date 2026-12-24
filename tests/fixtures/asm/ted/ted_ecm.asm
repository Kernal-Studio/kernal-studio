// Extended colour mode: bits 7-6 of the code choose one of four
// backgrounds, character ROM.
#import "common.asm"

start:  sei
        Colors($46, $12, $34, $56, $7d)
        FillSteps(CHARS, 11)
        FillSteps(ATTRS, 3)
        ldx #0
clear:  lda ATTRS,x
        and #$7f
        sta ATTRS,x
        lda ATTRS + $100,x
        and #$7f
        sta ATTRS + $100,x
        lda ATTRS + $200,x
        and #$7f
        sta ATTRS + $200,x
        lda ATTRS + $2e8,x
        and #$7f
        sta ATTRS + $2e8,x
        inx
        bne clear
        lda TED_CTRL1
        ora #$40
        sta TED_CTRL1
        jmp *
