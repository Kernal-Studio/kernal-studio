// Loudness through the filter compared with VICE (`vice_audio
// sid_saturation.prg -s 4`, decision 0010): one, two then three voices
// playing the same 200 Hz square wave in phase, heard directly, then
// through a low-pass filter open at the top (cutoff 2047). On the 6581 the
// filter saturates: three voices are not three times as loud. Parts of 20
// frames (0.4 s): direct 1, 2, 3 voices, filtered 1, 2, 3 voices, then
// filtered 3 voices at cutoff 1024 and 512.
BasicUpstart2(start)

.macro Frames(n) {
        ldx #n
        jsr frames
}

// Voices 1 to `n` play, in phase; the others are silent.
.macro Voices(n) {
.for (var v = 0; v < 3; v++) {
        lda #$08
        sta $d404 + v * 7       // TEST: phase 0
}
.for (var v = 0; v < 3; v++) {
        lda #[v < n ? $41 : $40]
        sta $d404 + v * 7
}
}

.macro Cutoff(fc) {
        lda #[fc & 7]
        sta $d415
        lda #[fc >> 3]
        sta $d416
}

start:  sei
.for (var v = 0; v < 3; v++) {
        lda #$4e
        sta $d400 + v * 7
        lda #$0d
        sta $d401 + v * 7       // 200 Hz
        lda #$00
        sta $d402 + v * 7
        lda #$08
        sta $d403 + v * 7       // square
        lda #$00
        sta $d405 + v * 7
        lda #$f0
        sta $d406 + v * 7
}
        lda #$0f
        sta $d418
.for (var n = 1; n <= 3; n++) {
        Voices(n)
        Frames(20)
}
        Cutoff(2047)
        lda #$07
        sta $d417               // the three voices filtered
        lda #$1f
        sta $d418
.for (var n = 1; n <= 3; n++) {
        Voices(n)
        Frames(20)
}
        Cutoff(1024)
        Frames(20)
        Cutoff(512)
        Frames(20)
        Voices(0)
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
