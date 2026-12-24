// Shared helpers for the VIC-II test programs.
// Each program sets up a still picture, or one identical on every frame,
// to be compared pixel by pixel with a VICE capture.

// Waits exactly `cycles` cycles (at least 2), without touching the registers.
.macro Delay(cycles) {
    .var n = cycles
    .if (mod(n, 2) == 1) {
        bit $ea
        .eval n = n - 3
    }
    .for (var i = 0; i < n / 2; i++) {
        nop
    }
}

// Waits until the raster line (low 8 bits) equals `line`.
.macro WaitLine(line) {
    lda #line
!:  cmp $d012
    bne !-
}

// Waits for a whole frame.
.macro WaitFrame() {
    WaitLine(0)
    WaitLine(255)
}

// Fills the screen ($0400) with codes 0 to 255 and color RAM with
// `offset` + position.
.macro FillScreen(offset) {
    ldx #0
!:  txa
    sta $0400,x
    sta $0500,x
    sta $0600,x
    sta $06e8,x
    clc
    adc #offset
    sta $d800,x
    sta $d900,x
    sta $da00,x
    sta $dae8,x
    inx
    bne !-
}

// Border and background colors.
.macro Colors(border, bg0, bg1, bg2, bg3) {
    lda #border
    sta $d020
    lda #bg0
    sta $d021
    lda #bg1
    sta $d022
    lda #bg2
    sta $d023
    lda #bg3
    sta $d024
}
