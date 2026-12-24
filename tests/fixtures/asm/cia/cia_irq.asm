// Cycle-exact CIA interrupts: the handler reads timer B, started together
// with the timer A that triggers the interrupt; the value read measures
// the delay between the underflow and the entry into the handler (CPU
// included).
#import "common.asm"
BasicUpstart2(start)

.const done = $02

// One measurement: timer B of the CIA at `base` running continuously from
// $FFFF, timer A one-shot (latch `n`) that interrupts; meanwhile, 20 NOPs
// (`bits` = 0) or 14 BIT $EA (`bits` = 1).
.macro Measure(base, n, bits) {
        lda #0
        sta base + $e
        sta base + $f
        sta done
        lda #$ff
        sta base + 6
        sta base + 7
        lda #n
        sta base + 4
        lda #0
        sta base + 5
        lda base + $d
        lda #$81
        sta base + $d
        lda #$11
        sta base + $f
        lda #$19
        sta base + $e
        cli
        .if (bits == 0) { NopSled() } else { BitSled() }
!:      lda done
        beq !-
        sei
        inx
}

.macro NopSled() {
    .for (var i = 0; i < 20; i++) { nop }
}
.macro BitSled() {
    .for (var i = 0; i < 14; i++) { bit $ea }
}

start:
        Init()
        lda #$35                // KERNAL banked out: vectors in RAM
        sta $01
        lda #<irq
        sta $fffe
        lda #>irq
        sta $ffff
        lda #<nmi
        sta $fffa
        lda #>nmi
        sta $fffb
        ldx #0
        // 1 and 2. CIA 1 IRQ, latch 4 to 19, waiting with NOP then with BIT.
        .for (var n = 4; n < 20; n++) { Measure($dc00, n, 0) }
        .for (var n = 4; n < 20; n++) { Measure($dc00, n, 1) }
        // 3. CIA 2 NMI.
        .for (var n = 4; n < 20; n++) { Measure($dd00, n, 0) }
        lda #$7f
        sta $dd0d
        // 4. Mask written while the flag is already set.
        .for (var d = 0; d < 8; d++) {
            lda #0
            sta $dc0e
            sta $dc0f
            sta done
            lda #$ff
            sta $dc06
            sta $dc07
            lda #4
            sta $dc04
            lda #0
            sta $dc05
            lda #$7f
            sta $dc0d
            lda $dc0d
            lda #$11
            sta $dc0f
            lda #$19
            sta $dc0e
            cli
            Delay(20 + d)       // flag set, interrupt masked
            lda #$81
            sta $dc0d
            NopSled()
!:          lda done
            beq !-
            sei
            inx
        }
        // 5. ICR read around the underflow (latch 6, one-shot, IRQ
        //    enabled but CPU masked), then read again 10 cycles later.
        .for (var k = 6; k < 14; k++) {
            lda #0
            sta $dc0e
            lda #6
            sta $dc04
            lda #0
            sta $dc05
            lda #$10
            sta $dc0e
            lda #$81
            sta $dc0d
            lda $dc0d
            lda #$09
            sta $dc0e
            ReadAt(k, $dc0d, results + 64 + 2 * (k - 6))
            Delay(6)
            lda $dc0d
            sta results + 64 + 2 * (k - 6) + 1
        }
        Show(80)

irq:    pha
        lda $dc06
        sta results,x
        lda $dc0d
        inc done
        pla
        rti

nmi:    pha
        lda $dd06
        sta results,x
        lda $dd0d
        inc done
        pla
        rti
