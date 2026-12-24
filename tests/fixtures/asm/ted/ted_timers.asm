// TED timers (decision 0022): timers 1, 2 and 3 are started with known
// values, then read back many times at known cycle distances. A trace
// against xplus4 (`vice_trace ted_timers --plus4`) compares every value read,
// so the rate at which the timers count and their reload show up there.

#import "common.asm"

        sei
        // Timer 1 reloads from its latch, timers 2 and 3 run on from $FFFF.
        lda #$34
        sta $ff00
        lda #$12
        sta $ff01
        lda #$ff
        sta $ff02
        sta $ff03
        sta $ff04
        sta $ff05
        ldx #0
loop:
        lda $ff00
        sta $2000,x
        lda $ff01
        sta $2100,x
        lda $ff02
        sta $2200,x
        nop
        lda $ff04
        sta $2300,x
        inx
        bne loop
        // Writing the high byte of timer 2 makes it start again.
        lda #$00
        sta $ff03
        lda $ff02
        sta $2400
        lda $ff03
        sta $2401
done:
        inc $2402
        jmp done
