// Envelope rate period changed while the rate counter runs, for trace
// comparison with VICE (`vice_trace sid_env_write`, PAL and NTSC).
// Voice 3 is in release at rate 0 (period 9); the release rate is then set
// to 3 (period 95) on 18 consecutive cycles, one per trial, so the write
// falls on every phase of the counter, twice. A fixed time later, GATE
// starts an attack at rate 2 (period 63): the cycle of its first step shows
// whether the counter went back to 0 after the write. ENV3 is read 32 times
// per trial (18-cycle loop) and kept at $C000 + 32 × trial.
BasicUpstart2(start)

.const trials = 18

start:  sei
        lda #$0b                // screen off: no badlines
        sta $d011
        lda #$7f                // no CIA interrupts
        sta $dc0d
        lda #$00
        sta trial
        lda #<$c000
        sta $fb
        lda #>$c000
        sta $fc

loop:   // Release at rate 0 until the level is 0 again.
        lda #$00
        sta $d414
        lda #$20
        sta $d412
        lda #$24                // A=2, D=4
        sta $d413
zero:   lda $d41c
        bne zero
        ldx #0
wait:   dex
        bne wait
        // Delay of 23 - trial cycles: jump into the slide.
        lda #<slide
        clc
        adc trial
        sta jump + 1
jump:   jmp slide
back:   lda #$83                // S=8, R=3: period 95 in release
        sta $d414
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        nop
        lda #$21                // GATE: attack at rate 2
        sta $d412
        ldy #0
sample: lda $d41c
        sta ($fb),y
        iny
        cpy #32
        bne sample
        lda $fb
        clc
        adc #32
        sta $fb
        bcc !+
        inc $fc
!:      inc trial
        lda trial
        cmp #trials
        bne loop
        jmp *

trial:  .byte 0

// cmp #$c9 (2 cycles) from any byte: entered at offset n, the slide takes
// 23 - n cycles (the last pair is cmp $ea, or cmp #$c5 then nop).
        .align $100
slide:  .fill 20, $c9
        .byte $c5, $ea
        jmp back
