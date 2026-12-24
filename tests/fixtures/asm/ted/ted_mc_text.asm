// Multicolour text: attributes with bit 3 set are multicolour, the others
// hires; 128 characters, so codes 128-255 would be reverse in hires text
// (none are in multicolour mode); character ROM.
#import "common.asm"

start:  sei
        Colors($15, $00, $36, $5c, $00)
        FillSteps(CHARS, 3)
        FillSteps(ATTRS, 5)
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
        lda TED_CTRL2
        ora #$10                // multicolour
        sta TED_CTRL2
        jmp *
