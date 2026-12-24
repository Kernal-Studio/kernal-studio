// Datasette motor: loaded from a tape whose program is followed by regular
// pulses (one every 1024 cycles), with PLAY still down. The program runs the
// motor until 512 pulses have come (the tape is then in the regular
// pulses). Then, four times, `k` cycles after a pulse (k = 0, 256, 512,
// 768): it stops the motor, waits until a quarter of a second passes
// without a pulse, starts the motor again and waits for the first pulse.
// For each stop it stores 13 bytes: time of the stop, time of the last
// pulse after it, number of pulses after it, time of the start, time of the
// first pulse after it. Times: CIA 2 timer B (counting timer A underflows)
// and timer A, read as TB low, TA high, TA low. Last, the times of a pulse
// and of the 256th after it.
#import "../cia/common.asm"
BasicUpstart2(start)

.const out = $fb            // (zero page pointer) next result byte
.const count = $02
.const until = $03

// Stores the time at `out`, then moves `out` on by `step` bytes.
.macro Stamp(step) {
        lda $dd06
        ldy #0
        sta (out),y
        lda $dd05
        iny
        sta (out),y
        lda $dd04
        iny
        sta (out),y
        .if (step != 0) {
            lda out
            clc
            adc #step
            sta out
        }
}

.macro WaitPulse() {
!:      lda $dc0d
        and #$10
        beq !-
}

.macro StopAndStart(k) {
        lda $dc0d
        WaitPulse()
        Delay(k)
        Stamp(3)
        lda $01             // motor off
        ora #$20
        sta $01
        lda #0
        sta count
        lda $dc0d
wait:   lda $dd06
        sec
        sbc #4
        sta until
!:      lda $dc0d
        and #$10
        bne pulse
        lda $dd06
        cmp until
        bne !-
        jmp stopped
pulse:  Stamp(0)            // last pulse so far
        inc count
        jmp wait
stopped:
        lda out
        clc
        adc #3
        sta out
        lda count
        ldy #0
        sta (out),y
        inc out
        Stamp(3)
        lda $01             // motor on
        and #$df
        sta $01
        lda $dc0d
        WaitPulse()
        Stamp(3)
        // Back to full speed.
        ldx #32
!:      WaitPulse()
        dex
        bne !-
}

start:
        Init()
        lda #<results
        sta out
        lda #>results
        sta out + 1
        lda #$ff
        sta $dd04
        sta $dd05
        sta $dd06
        sta $dd07
        lda #$11            // timer A: continuous, from $FFFF
        sta $dd0e
        lda #$51            // timer B: counts timer A underflows
        sta $dd0f
        // Motor on until 512 pulses have come: past the end of the
        // program's blocks and the half second of silence after them.
        lda $01
        and #$df
        sta $01
        lda $dc0d
        ldy #2
        ldx #0
!:      lda $dc0d
        and #$10
        beq !-
        dex
        bne !-
        dey
        bne !-
        StopAndStart(0)
        StopAndStart(256)
        StopAndStart(512)
        StopAndStart(768)
        // Time of 256 pulses, at full speed.
        lda $dc0d
        WaitPulse()
        Stamp(3)
        ldx #0
!:      WaitPulse()
        dex
        bne !-
        Stamp(3)
        Show(58)
