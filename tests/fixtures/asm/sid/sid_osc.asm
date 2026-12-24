// Digital part of the SID, for trace comparison with VICE
// (`vice_trace sid_osc`): every read of OSC3 ($D41B) and ENV3 ($D41C) is
// compared. Voice 3 waveforms, hard sync and ring modulation by voice 2,
// envelopes (attack, decay, sustain, release) and the ADSR "bug".
// Combined waveforms are in sid_combined.asm.
BasicUpstart2(start)

// Reads OSC3 and ENV3 256 times (18-cycle loop).
.macro Sample() {
        ldy #0
!:      lda $d41b
        sta $c000,y
        lda $d41c
        iny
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

start:  sei
        lda #$0b                // screen off: no badlines
        sta $d011
        // Waveforms, with a TEST pulse between each one.
        Voice3($1234, $0800, $08)
        Voice3($1234, $0800, $20)       // sawtooth
        Sample()
        Voice3($0f0f, $0800, $10)       // triangle
        Sample()
        Voice3($0777, $0600, $40)       // pulse
        Sample()
        Voice3($2345, $0800, $80)       // noise
        Sample()
        Sample()
        // Sync and ring: voice 2 as the source.
        lda #$08                        // TEST: accumulator at 0
        sta $d40b
        lda #$00
        sta $d407
        lda #$31
        sta $d408
        lda #$20
        sta $d40b
        Voice3($0a00, $0800, $22)       // synced sawtooth
        Sample()
        Voice3($0a00, $0800, $14)       // ring-modulated triangle
        Sample()
        lda #$08                        // voice 2 frozen at 0 (bit 23 at 0)
        sta $d40b
        lda #$00
        sta $d408
        lda #$20
        sta $d40b
        Voice3($0a00, $0800, $14)       // ring with the source at 0
        Sample()
        // Voices 2 and 3 at the same frequency, started together.
        lda #$08
        sta $d40b
        sta $d412
        lda #$00
        sta $d407
        sta $d40e
        lda #$40
        sta $d408
        sta $d40f
        lda #$20
        ldx #$14
        sta $d40b
        stx $d412
        Sample()
        // Voice 3 envelopes (waveform irrelevant).
        lda #$24                        // A=2, D=4
        sta $d413
        lda #$83                        // S=8, R=3
        sta $d414
        Voice3($1000, $0800, $21)       // GATE
        ldx #40
env1:   Sample()
        dex
        bne env1
        lda #$20                        // GATE at 0: release
        sta $d412
        ldx #60
env2:   Sample()
        dex
        bne env2
        // ADSR "bug": slow then fast rate.
        lda #$f0
        sta $d413
        lda #$21
        sta $d412
        Sample()
        lda #$00
        sta $d413
        ldx #12
env3:   Sample()
        dex
        bne env3
        jmp *
