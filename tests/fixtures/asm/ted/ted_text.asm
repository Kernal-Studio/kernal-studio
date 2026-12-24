// Text mode: every character code (reverse ones included) in many
// attributes (luminance and hue; no flashing), character ROM.
#import "common.asm"

start:  sei
        Colors($32, $71, $00, $00, $00)
        FillSteps(CHARS, 1)
        FillSteps(ATTRS, 7)
        // No flashing: clear bit 7 of every attribute.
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
        jmp *
