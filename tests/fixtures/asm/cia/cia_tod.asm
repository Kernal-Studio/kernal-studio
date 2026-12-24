// CIA 1 TOD clock, measurements independent of the mains phase: lock onto
// a tenths change, then wait for a time that lands far from a
// change.
#import "common.asm"
BasicUpstart2(start)

.macro SetTod(h, m, s, t) {
    lda #h
    sta $dc0b
    lda #m
    sta $dc0a
    lda #s
    sta $dc09
    lda #t
    sta $dc08
}

// Waits for the next tenths change.
.macro WaitTenth() {
    lda $dc08
!:  cmp $dc08
    beq !-
}

.macro ReadAll(dest) {
    lda $dc0b
    sta dest
    lda $dc0a
    sta dest + 1
    lda $dc09
    sta dest + 2
    lda $dc08
    sta dest + 3
}

// Waits about 540,000 cycles (0.55 s): CIA 2 timer B counting 54
// underflows of timer A (10,000 cycles).
.macro Wait540k() {
    lda #0
    sta $dd0e
    sta $dd0f
    lda #<9999
    sta $dd04
    lda #>9999
    sta $dd05
    lda #53
    sta $dd06
    lda #0
    sta $dd07
    lda $dd0d
    lda #$59
    sta $dd0f
    lda #$11
    sta $dd0e
!:  lda $dd0d
    and #2
    beq !-
    lda #0
    sta $dd0e
}

start:
        Init()
        lda #$80                // TOD at 50 Hz
        sta $dc0e
        // 1. 11:59:59.8 AM → 12:00:00.0 PM.
        SetTod($11, $59, $59, $08)
        WaitTenth()
        WaitTenth()
        ReadAll(results)
        // 2. 12:59:59.9 PM → 01:00:00.0 PM.
        SetTod($92, $59, $59, $09)
        WaitTenth()
        ReadAll(results + 4)
        // 3. Writing the hours stops the clock, the tenths restart it.
        SetTod($01, $00, $00, $05)
        WaitTenth()
        lda #$02
        sta $dc0b
        Wait540k()
        lda $dc0a
        sta results + 8
        lda $dc09
        sta results + 9
        lda $dc08
        sta results + 10
        lda #0
        sta $dc08
        WaitTenth()
        ReadAll(results + 11)
        // 4. Reading the hours latches the reading until the tenths.
        SetTod($03, $00, $00, $00)
        WaitTenth()
        lda $dc0b
        sta results + 16
        Wait540k()
        lda $dc0a
        sta results + 17
        lda $dc09
        sta results + 18
        lda $dc08
        sta results + 19
        // 5. Alarm at 04:00:00.3: ICR flag 2.
        lda #$80
        sta $dc0f
        SetTod($04, $00, $00, $03)
        lda #0
        sta $dc0f
        lda $dc0d
        SetTod($04, $00, $00, $00)
!:      lda $dc0d
        beq !-
        sta results + 20
        lda $dc08
        sta results + 21
        // 6. 50 Hz: 0.55 s after a change, 5 more tenths.
        SetTod($05, $00, $00, $00)
        WaitTenth()
        Wait540k()
        ReadAll(results + 24)
        // 7. Set to 60 Hz on 50 Hz mains: one tenth every 6 pulses,
        //    4 more tenths.
        lda #$00
        sta $dc0e
        SetTod($06, $00, $00, $00)
        WaitTenth()
        Wait540k()
        ReadAll(results + 28)
        Show(32)
