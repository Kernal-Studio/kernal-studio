// 6551 ACIA of the Plus/4 at $FD00-$FD03 (decision 0022): its registers are
// read after the reset, after writes to the control and command registers,
// after a programmed reset (a write to the status register) and after a
// byte is sent with nothing connected. A trace against xplus4
// (`vice_trace ted_acia --plus4`) compares every value read.

#import "common.asm"

.label DATA = $fd00
.label STATUS = $fd01
.label COMMAND = $fd02
.label CONTROL = $fd03

        sei
        ldx #0
        jsr read_all
        // 300 baud, 8 bits, 1 stop bit; DTR on, no interrupt.
        lda #$16
        sta CONTROL
        lda #$0b
        sta COMMAND
        jsr read_all
        // Programmed reset: the command register loses its low bits.
        lda #$ff
        sta COMMAND
        sta STATUS
        jsr read_all
        // A byte sent, then the status read while it goes out.
        lda #$0b
        sta COMMAND
        lda #$41
        sta DATA
        jsr read_all
        ldy #0
wait:   lda STATUS
        sta $2100,y
        iny
        bne wait
        jsr read_all
        // How long until the byte has gone (bit 4 set again), in loops of
        // 16 cycles, at most 65535.
        lda #0
        sta $2300
        sta $2301
gone:   lda STATUS
        and #$10
        bne went
        inc $2300
        bne gone
        inc $2301
        bne gone
went:   jsr read_all
        // $FD04-$FD0F show the four registers again.
        ldy #0
mirror: lda $fd00,y
        sta $2200,y
        iny
        cpy #16
        bne mirror
done:
        inc $2400
        jmp done

read_all:
        lda DATA
        sta $2000,x
        lda STATUS
        sta $2001,x
        lda COMMAND
        sta $2002,x
        lda CONTROL
        sta $2003,x
        txa
        clc
        adc #4
        tax
        rts
