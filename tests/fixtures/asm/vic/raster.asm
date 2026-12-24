// Cycle-exact color bars in the border. The display is off (DEN = 0): no
// badline, the whole screen is border. On each frame, the `sync` loop
// locks exactly onto the start of a line, then a 63-cycle loop waits for
// line 100, and a 13-cycle loop changes the border color: a diagonal
// pattern, sensitive to the slightest
// offset.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$0b        // DEN = 0
        sta $d011
        jmp frame

.align $100
frame:  lda #0
        sta $d020
        // Synchronization: two reads of $D012 62 cycles apart only give the
        // same value if the first one happens on cycle 1 of the line (Bauer
        // numbering). Each iteration takes 127 cycles: the phase moves by
        // one cycle per iteration.
sync:   lda $d012
        Delay(58)
        cmp $d012
        beq synced
        Delay(56)
        jmp sync
        // Cycle 4 (Bauer) of a line: 63-cycle loop until line 100.
synced: lda $d012
        cmp #100
        beq go
        Delay(52)
        jmp synced
go:     ldy #0
bands:  lda colors,y
        sta $d020
        iny
        bne bands
        lda #0
        sta $d020
        jmp frame

.align $100
colors: .fill 256, mod(i * 7 + floor(i / 5), 16)
