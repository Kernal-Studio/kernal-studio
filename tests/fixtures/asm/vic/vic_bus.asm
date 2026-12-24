// Byte left on the bus by the VIC-II, read by the CPU at $DE00 (I/O 1
// without a cartridge) and in the high nibble of color RAM. Program for
// trace comparison with VICE (`vice_trace vic_bus`): every read is
// compared, whatever cycle it lands on. An 18-cycle loop reads $DE00 and
// color RAM; a 16-cycle loop (coprime with 63) reads $DE00 on every
// cycle of the lines. Screen
// on, eight sprites at different heights, then in ECM mode (idle
// accesses at $39FF instead of $3FFF).
BasicUpstart2(start)

start:  sei
        // Memory read by the VIC (bank 0): each area has its own values.
        ldx #0
fill:   txa
        sta $0400,x             // video matrix
        sta $0500,x
        sta $0600,x
        sta $0700,x
        eor #$5a
        sta $3f00,x             // refresh ($3F00 + REF), $3FFF
        eor #$33
        sta $3900,x             // idle in ECM ($39FF)
        txa
        asl
        adc #1
        sta $2000,x             // sprite data
        sta $2100,x
        txa
        lsr
        sta $d800,x             // color RAM
        sta $d900,x
        sta $da00,x
        sta $db00,x
        inx
        bne fill
        // Pointers ($07F8): sprite n at $2000 + n * 64. Staggered heights.
        ldx #7
spr:    txa
        clc
        adc #$80
        sta $07f8,x
        txa
        asl
        tay
        txa
        asl
        asl
        asl
        asl
        asl
        adc #40
        sta $d001,y             // Y = 40 + 32 * n
        lda #100
        sta $d000,y
        dex
        bpl spr
        lda #$ff
        sta $d015
        lda #$1b
        sta $d011

pass:   ldy #0
loop:   lda $de00               // 4
        sta $c000,y             // 5
        lda $d800,y             // 4 (4 bits + bus)
        iny                     // 2
        bne loop                // 3: 18 cycles per iteration (7 phases per line)
        // 16 cycles per iteration: every phase.
loop2:  lda $de00               // 4
        sta $c100,y             // 5
        nop                     // 2
        iny                     // 2
        bne loop2               // 3
        // Next pass: ECM toggled.
        lda $d011
        eor #$40
        sta $d011
        jmp pass
