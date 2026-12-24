// Serial port of the CIA in output mode, with nothing on the user port:
// timer A (latch 4, continuous) clocks the bits out, CNT toggles on each
// underflow. Measured on CIA 1:
// 1. ICR read k cycles after a byte is written to the SDR (k = 64 to 95):
//    when the "byte sent" flag (bit 3) rises.
// 2. Two bytes written back to back: ICR cleared 100 cycles later, then
//    read k cycles after that (k = 32 to 63): the second byte's flag.
// 3. Timer B counting CNT rising edges (CRB $31, from $FF): its low byte k
//    cycles after the byte is written (k = 4 to 88, every 12).
// 4. Timer B counting timer A underflows while CNT is high (CRB $71), read
//    200 cycles after the write; the SDR read back; the ICR.
// 5. As 1 with timer A latches 7, 10 and 4, the SDR written a few
//    cycles later.
#import "common.asm"
BasicUpstart2(start)

// Timers stopped, timer A latch `latch`, timer B latch $FF, ICR cleared.
// First, timer A runs long enough for any byte still going out to finish.
.macro Prepare() { PrepareWith(4) }
.macro Sweep(latch, pre, from, dest) {
        .for (var k = from; k < from + 8; k++) {
            PrepareWith(latch)
            lda #$51
            sta $dc0e
            .if (pre > 0) { Delay(pre + 1) }
            lda #$a5
            sta $dc0c
            ReadAt(k, $dc0d, dest + k - from)
        }
}
.macro PrepareWith(latch) {
        lda #$51
        sta $dc0e
        ldy #80                 // about 400 cycles
!:      dey
        bne !-
        lda #0
        sta $dc0e
        sta $dc0f
        lda #latch
        sta $dc04
        lda #0
        sta $dc05
        lda #$ff
        sta $dc06
        lda #0
        sta $dc07
        lda $dc0d
}

start:
        Init()
        // 1.
        .for (var k = 64; k < 96; k++) {
            Prepare()
            lda #$51            // timer A running, serial port output
            sta $dc0e
            lda #$a5
            sta $dc0c
            ReadAt(k, $dc0d, results + k - 64)
        }
        // 2.
        .for (var k = 32; k < 64; k++) {
            Prepare()
            lda #$51
            sta $dc0e
            lda #$a5
            sta $dc0c
            lda #$3c
            sta $dc0c
            Delay(100 - 4)
            lda $dc0d
            ReadAt(k, $dc0d, results + 32 + k - 32)
        }
        // 3.
        .for (var k = 4; k < 95; k += 12) {
            Prepare()
            lda #$31            // timer B counts CNT rising edges
            sta $dc0f
            lda #$51
            sta $dc0e
            lda #$a5
            sta $dc0c
            ReadAt(k, $dc06, results + 64 + (k - 4) / 12)
        }
        // 4.
        Prepare()
        lda #$71                // timer B: timer A underflows while CNT is high
        sta $dc0f
        lda #$51
        sta $dc0e
        lda #$a5
        sta $dc0c
        Delay(200)
        lda $dc06
        sta results + 72
        lda $dc0c
        sta results + 73
        lda $dc0d
        sta results + 74
        // 5. As 1 with other latches and a delay of `pre` cycles between
        // the start of timer A and the write to the SDR: 32 values of k
        // from `from` each.
        Sweep(7, 0, 117, results + 75)
        Sweep(7, 3, 121, results + 83)
        Sweep(10, 0, 165, results + 91)
        Sweep(10, 5, 165, results + 99)
        Sweep(4, 2, 73, results + 107)
        Show(115)
