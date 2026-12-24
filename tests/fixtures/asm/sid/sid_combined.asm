// Combined waveforms of voice 3 beyond the measured tables (decision 0010),
// for trace comparison with VICE (`vice_trace sid_combined`, also with
// `--sid 8580`): every read of OSC3 ($D41B) is compared. Ring modulation and
// sync with combined waveforms, the pulse width, noise combined with other
// waveforms (it damages the noise register), and the noise register while
// TEST is held for a long time.
BasicUpstart2(start)

// Reads OSC3 256 times (18-cycle loop).
.macro Sample() {
        ldy #0
!:      lda $d41b
        sta $c000,y
        lda $d41c
        iny
        bne !-
}

// `count` times `Sample`.
.macro Samples(count) {
        ldx #count
!:      Sample()
        dex
        bne !-
}

// Voice 3: frequency, pulse width, control.
.macro Voice3(freq, pw, ctrl) {
        lda #<freq
        sta $d40e
        lda #>freq
        sta $d40f
        lda #<pw
        sta $d410
        lda #>pw
        sta $d411
        lda #ctrl
        sta $d412
}

// Voice 2 (source of the sync and ring of voice 3) restarted at `freq`.
.macro Voice2(freq) {
        lda #$08
        sta $d40b
        lda #<freq
        sta $d407
        lda #>freq
        sta $d408
        lda #$20
        sta $d40b
}

start:  sei
        lda #$0b                // screen off: no badlines
        sta $d011
        // Pulse width with combined waveforms.
        Voice3($0000, $0000, $08)
        Voice3($0777, $0800, $50)
        Sample()
        Voice3($0777, $0400, $60)
        Sample()
        Voice3($0555, $0c00, $70)
        Sample()
        Voice3($0999, $0000, $30)
        Sample()
        // Ring modulation with combined waveforms; voice 2 runs.
        Voice2($3100)
        Voice3($0a00, $0000, $14)
        Sample()
        Voice3($0a00, $0000, $34)
        Sample()
        Voice3($0a00, $0000, $20)
        Sample()
        Voice3($0a00, $0000, $54)
        Sample()
        Voice3($0a00, $0000, $74)
        Sample()
        Voice2($0000)                   // source frozen at 0
        Voice3($0a00, $0000, $54)
        Sample()
        // Sync with combined waveforms.
        Voice2($0b00)
        Voice3($0700, $0400, $32)
        Sample()
        Voice3($0700, $0400, $62)
        Sample()
        // Noise, then noise with other waveforms, then noise alone again:
        // what is left of the noise register.
        Voice3($2345, $0800, $80)
        Sample()
        lda #$90
        sta $d412
        Sample()
        lda #$80
        sta $d412
        Sample()
        lda #$c0
        sta $d412
        Sample()
        lda #$80
        sta $d412
        Sample()
        lda #$a0
        sta $d412
        Sample()
        lda #$80
        sta $d412
        Sample()
        lda #$f0
        sta $d412
        Sample()
        lda #$80
        sta $d412
        Sample()
        // A fresh noise register, then TEST held for about 1.2 s: OSC3
        // shows the register while it fills.
        Voice3($2345, $0800, $88)
        Voice3($2345, $0800, $80)
        Samples(4)
        lda #$88
        sta $d412
        Samples(255)
        lda #$80
        sta $d412
        Samples(2)
        // TEST held a shorter time.
        lda #$88
        sta $d412
        Samples(8)
        lda #$80
        sta $d412
        Samples(2)
        lda #1
        sta $c1ff
        jmp *
