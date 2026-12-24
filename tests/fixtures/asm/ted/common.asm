// Common code of the TED test programs (Plus/4, C16): a BASIC line
// `10 SYS4112` at $1001, the program from $1010, and helpers.

* = $1001 "BASIC"
        .word basic_end, 10
        .byte $9e
        .text "4112"
        .byte 0
basic_end:
        .word 0

* = $1010 "Program"

// TED registers.
.label TED_CTRL1 = $ff06      // ECM, BMM, DEN, RSEL, YSCROLL
.label TED_CTRL2 = $ff07      // 256 characters, MCM, CSEL, XSCROLL
.label TED_BITMAP = $ff12     // bitmap base (bits 5-3), ROM characters (bit 2)
.label TED_CHARSET = $ff13    // character base (bits 7-2)
.label TED_MATRIX = $ff14     // attributes and characters base (bits 7-3)
.label TED_BACK = $ff15       // backgrounds 0-3: $ff15-$ff18
.label TED_BORDER = $ff19

// Attributes at $0800, characters at $0C00 (the KERNAL's choice).
.label ATTRS = $0800
.label CHARS = $0c00

// Fills the 1000 bytes from `base` with the low byte of `index * step`.
.macro FillSteps(base, step) {
        ldx #0
        lda #0
loop:   sta base,x
        clc
        adc #step
        sta base + $100,x
        clc
        adc #step
        sta base + $200,x
        clc
        adc #step
        sta base + $2e8,x
        clc
        adc #step
        inx
        bne loop
}

// Fills the 1000 bytes from `base` with `value`.
.macro Fill(base, value) {
        ldx #0
        lda #value
loop:   sta base,x
        sta base + $100,x
        sta base + $200,x
        sta base + $2e8,x
        inx
        bne loop
}

// Border and four backgrounds (TED colours: luminance × 16 + hue).
.macro Colors(border, b0, b1, b2, b3) {
        lda #border
        sta TED_BORDER
        lda #b0
        sta TED_BACK
        lda #b1
        sta TED_BACK + 1
        lda #b2
        sta TED_BACK + 2
        lda #b3
        sta TED_BACK + 3
}
