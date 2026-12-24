// Cycle-exact CIA 1 timers: counter and ICR values read 4 to 30 cycles
// after the write that starts the timer (one measurement per run).
#import "common.asm"
BasicUpstart2(start)

.const SAMPLES = 27   // offsets 4 to 30

// Stops timer A, loads the latch `latch`, then writes `cra` and reads
// `addr` k cycles after the `cra` write, for k = 4 … 30.
.macro SeriesA(latch, cra, addr, dest) {
    .for (var k = 4; k < 4 + SAMPLES; k++) {
        lda #0
        sta $dc0e
        lda #<latch
        sta $dc04
        lda #>latch
        sta $dc05
        lda #$10          // force load, stopped
        sta $dc0e
        lda $dc0d         // clear ICR
        lda #cra
        sta $dc0e
        ReadAt(k, addr, dest + k - 4)
    }
}

start:
        Init()
        lda #$81          // timer A IRQ enabled (CPU masked): bit 7 of the ICR
        sta $dc0d
        // 1. Continuous, latch 6: start, underflows, reloads.
        SeriesA(6, $01, $dc04, results)
        // 2. One-shot, latch 6: stops after the underflow.
        SeriesA(6, $09, $dc04, results + 32)
        // 3. ICR read in continuous mode, latch 6.
        SeriesA(6, $01, $dc0d, results + 64)
        // 4. CRA read back in one-shot mode: when the start bit drops.
        SeriesA(6, $09, $dc0e, results + 96)
        // 5. Timer B counting the underflows of A (latch A 2, B 3).
        .for (var k = 4; k < 4 + SAMPLES; k++) {
            lda #0
            sta $dc0e
            sta $dc0f
            lda #2
            sta $dc04
            lda #3
            sta $dc06
            lda #0
            sta $dc05
            sta $dc07
            lda #$10
            sta $dc0e
            lda #$51          // B: force load, start, counts A
            sta $dc0f
            lda #$01
            sta $dc0e
            ReadAt(k, $dc06, results + 128 + k - 4)
        }
        // 6. Force load while running: latch $20, then CRA = $11 after a
        //    while, counter read 4 to 30 cycles later.
        .for (var k = 4; k < 4 + SAMPLES; k++) {
            lda #0
            sta $dc0e
            lda #$20
            sta $dc04
            lda #0
            sta $dc05
            lda #$11
            sta $dc0e
            lda #$08
            sta $dc04         // new latch 8
            lda #$11
            sta $dc0e
            ReadAt(k, $dc04, results + 160 + k - 4)
        }
        Show(192)
