// Sound compared with VICE (`vice_audio sid_tones.prg -s 7`, decision 0010):
// pitch, envelope and volume, without the filter. Each part lasts a whole
// number of frames (50 per second).
BasicUpstart2(start)

.macro Frames(n) {
        ldx #n
        jsr frames
}

start:  sei
        lda #$0f
        sta $d418
        lda #$00
        sta $d405               // attack 2 ms, decay 6 ms
        lda #$f0
        sta $d406               // sustain 15, release 6 ms
        // Pitch: a sawtooth at four frequencies, 0.5 s each.
.for (var i = 0; i < 4; i++) {
        lda #0
        sta $d400
        lda #[$08 << i]
        sta $d401
        lda #$21
        sta $d404
        Frames(25)
}
        lda #$20
        sta $d404
        Frames(25)
        // Triangle and pulse.
        lda #$11
        sta $d404
        Frames(25)
        lda #$00
        sta $d402
        lda #$08
        sta $d403
        lda #$41
        sta $d404
        Frames(25)
        lda #$40
        sta $d404
        Frames(25)
        // Envelope: attack, decay to sustain 8, release, all slow.
        lda #$99
        sta $d405
        lda #$89
        sta $d406
        lda #$21
        sta $d404
        Frames(75)
        lda #$20
        sta $d404
        Frames(75)
        // Volume steps with a held note.
        lda #$00
        sta $d405
        lda #$f0
        sta $d406
        lda #$21
        sta $d404
.for (var v = 15; v >= 0; v = v - 3) {
        lda #v
        sta $d418
        Frames(10)
}
        lda #$20
        sta $d404
        jmp *

// Waits X frames (line 255 reached X times).
frames: lda $d012
        cmp #$ff
        bne frames
!:      lda $d012
        cmp #$ff
        beq !-
        dex
        bne frames
        rts
