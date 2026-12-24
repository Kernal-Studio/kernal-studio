// Multicolour bitmap at $2000: backgrounds 0 and 1, then the characters and
// attributes give the other two colours of each cell.
#import "common.asm"

.label BITMAP = $2000

start:  sei
        Colors($27, $61, $3a, $00, $00)
        FillSteps(CHARS, 13)
        FillSteps(ATTRS, 9)
        // Bitmap: byte n = n × 37 (low byte), 8000 bytes.
        lda #<BITMAP
        sta $d0
        lda #>BITMAP
        sta $d1
        ldy #0
        lda #0
        ldx #32
page:   sta ($d0),y
        clc
        adc #37
        iny
        bne page
        inc $d1
        dex
        bne page
        lda TED_BITMAP
        and #$c3
        ora #$08                // bitmap at $2000, from RAM
        sta TED_BITMAP
        lda TED_CTRL1
        ora #$20
        sta TED_CTRL1
        lda TED_CTRL2
        ora #$10                // multicolour
        sta TED_CTRL2
        jmp *
