// The 128 TED colours: rows 0-15 are the hues, groups of five columns the
// luminances 0-7 (reverse spaces); the border and background are colour 0.
#import "common.asm"

start:  sei
        Colors($00, $00, $00, $00, $00)
        Fill(CHARS, $a0)
        Fill(ATTRS, $00)
        // Row r, column c: attribute (c / 5) × 16 + r.
        lda #<ATTRS
        sta $d0
        lda #>ATTRS
        sta $d1
        ldx #0                  // row = hue
row:    ldy #0                  // column
col:    tya
        // A = column / 5 (0-7), by subtraction.
        sty $d2
        ldy #0
div:    cmp #5
        bcc divided
        sbc #5
        iny
        bne div
divided:
        tya
        asl
        asl
        asl
        asl
        stx $d3
        ora $d3
        ldy $d2
        sta ($d0),y
        iny
        cpy #40
        bne col
        lda $d0
        clc
        adc #40
        sta $d0
        bcc next
        inc $d1
next:   inx
        cpx #16
        bne row
        jmp *
