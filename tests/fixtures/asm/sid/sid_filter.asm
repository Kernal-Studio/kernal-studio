// Filter compared with VICE (`vice_audio sid_filter.prg -s 14 [--sid 8580]`,
// decision 0010): white noise (voice 1) heard directly, then through the
// filter. Parts of 20 frames (0.4 s), from the start:
//   0.0 s   direct, 1 s (50 frames)
//   1.0 s   low-pass, resonance 0, cutoff 0, 128, ..., 1920, 2047 (17 parts)
//   7.8 s   low-pass, resonance 4, 8, 12, 15 at cutoffs 384, 1024, 1664
//           (12 parts, resonance outer)
//  12.6 s   band-pass, then high-pass, cutoff 1024, resonance 0
//  13.4 s   band-pass, resonance 0, cutoff 0, 128, ..., 1920, 2047 (17
//           parts): its peak is the cutoff frequency, even where a
//           low-pass hardly shows it (above 10 kHz)
BasicUpstart2(start)

.macro Frames(n) {
        ldx #n
        jsr frames
}

.macro Cutoff(fc) {
        lda #[fc & 7]
        sta $d415
        lda #[fc >> 3]
        sta $d416
}

start:  sei
        lda #$ff
        sta $d400
        sta $d401               // noise clocked every 16 cycles
        lda #$00
        sta $d405
        lda #$f0
        sta $d406
        lda #$81
        sta $d404
        lda #$0f
        sta $d418               // direct, volume 15
        Frames(50)
        lda #$01
        sta $d417               // voice 1 filtered, resonance 0
        lda #$1f
        sta $d418               // low-pass
.for (var k = 0; k <= 16; k++) {
        Cutoff(min(k * 128, 2047))
        Frames(20)
}
.for (var r = 0; r < 4; r++) {
        lda #[(List().add(4, 8, 12, 15).get(r) << 4) | 1]
        sta $d417
.for (var c = 0; c < 3; c++) {
        Cutoff(List().add(384, 1024, 1664).get(c))
        Frames(20)
}
}
        lda #$01
        sta $d417
        Cutoff(1024)
        lda #$2f
        sta $d418               // band-pass
        Frames(20)
        lda #$4f
        sta $d418               // high-pass
        Frames(20)
        lda #$2f
        sta $d418               // band-pass
.for (var k = 0; k <= 16; k++) {
        Cutoff(min(k * 128, 2047))
        Frames(20)
}
        lda #$80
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
