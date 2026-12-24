// Shared helpers for the CIA test programs (CIA level 2).
// Each program takes measurements with the screen off (no badline, exact
// timing), stores them in `results`, then prints them in hexadecimal, 8 per
// line, to be compared with VICE (text read back from the capture).

.const results = $c000

// Waits exactly `cycles` cycles (0 or at least 2), without touching the
// registers.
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

// Reads `addr` exactly `k` cycles (k >= 4) after the write of the previous
// instruction (an absolute `sta` write), and stores the value in `dest`.
// k = 5: indexed read crossing a page (X = $FF, dummy read one page lower,
// harmless here).
.macro ReadAt(k, addr, dest) {
    .if (k == 4) {
        lda addr
    } else .if (k == 5) {
        lda addr - $ff,x
    } else {
        Delay(k - 4)
        lda addr
    }
    sta dest
}

// Setup: interrupts off, timers stopped, screen off (no more badlines from
// the next frame on), X = $FF for ReadAt.
.macro Init() {
    sei
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda #0
    sta $dc0e
    sta $dc0f
    sta $dd0e
    sta $dd0f
    lda $dc0d
    lda $dd0d
    ldx #0
    lda #0
!:  sta results,x
    inx
    bne !-
    lda #$0b
    sta $d011
!:  lda $d011
    bpl !-
!:  lda $d011
    bmi !-
    ldx #$ff
}

// Prints `count` bytes of `results`: 8 per line, in hexadecimal, then
// loops forever. Fixed background and border, screen back on.
.macro Show(count) {
    lda #6
    sta $d021
    lda #14
    sta $d020
    ldx #0
    lda #32
!:  sta $0400,x
    sta $0500,x
    sta $0600,x
    sta $06e8,x
    inx
    bne !-
    ldx #0
    lda #1
!:  sta $d800,x
    sta $d900,x
    sta $da00,x
    sta $dae8,x
    inx
    bne !-
    // Y: result index, ptr ($fb): position on screen.
    lda #<$0400
    sta $fb
    lda #>$0400
    sta $fc
    ldy #0
next:
    tya
    pha
    lda results,y
    pha
    lsr
    lsr
    lsr
    lsr
    tax
    lda hex,x
    ldy #0
    sta ($fb),y
    pla
    and #$0f
    tax
    lda hex,x
    iny
    sta ($fb),y
    // Next position: +3, or the next line after 8 values.
    pla
    tay
    iny
    tya
    and #7
    beq newline
    lda #3
    bne advance
newline:
    lda #40 - 7 * 3
advance:
    clc
    adc $fb
    sta $fb
    bcc !+
    inc $fc
!:  cpy #count
    bne next
    lda #$1b
    sta $d011
    jmp *
hex:
    .encoding "screencode_upper"
    .text "0123456789ABCDEF"
}
