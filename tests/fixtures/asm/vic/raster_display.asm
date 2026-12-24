// Cycle-exact background and border changes with the display on: badlines
// and a sprite's DMA steal cycles from the CPU during the bars.
// Synchronization happens on lines without a badline (248 to 311 and 0 to
// 47); each iteration takes 64 cycles, the phase moves by one cycle per
// iteration. Two reads of $D012 50 cycles apart give the same value if the
// first one happens on cycles 1 to 13 (Bauer): first wait until they
// differ, then until they are equal, which happens on cycle 1.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$1b
        sta $d011
        lda #$08
        sta $d016
        lda #$14
        sta $d018
        ldx #0
        lda #$20
!:      sta $0400,x
        sta $0500,x
        sta $0600,x
        sta $06e8,x
        inx
        bne !-
        ldx #39
!:      txa
        sta $0400 + 12 * 40,x
        lda #1
        sta $d800 + 12 * 40,x
        dex
        bpl !-
        lda #1          // one expanded multicolor sprite, lines 121 to 162
        sta $d015
        sta $d01c
        sta $d017
        sta $d01d
        lda #90
        sta $d000
        lda #120
        sta $d001
        lda #$c0
        sta $07f8
        jmp frame

.align $100
frame:  lda #6
        sta $d021
        lda #14
        sta $d020
        WaitLine(250)
p1:     lda $d012
        Delay(46)
        cmp $d012
        bne t2
        Delay(5)
        jmp p1
t2:     Delay(7)
p2:     lda $d012
        Delay(46)
        cmp $d012
        beq synced
        Delay(5)
        jmp p2
synced: lda $d012
        cmp #100
        beq go
        Delay(52)
        jmp synced
go:     ldy #0
bands:  lda colors,y
        sta $d021
        ldx colors2,y
        stx $d020
        iny
        bne bands
        jmp frame

.align $100
colors:  .fill 256, mod(i * 5 + floor(i / 3), 16)
colors2: .fill 256, mod(i * 3 + floor(i / 7) + 8, 16)

*=$3000 "sprite"
        .fill 63, mod(i * 41 + 7, 256)
