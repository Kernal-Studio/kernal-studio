// Register changes in the middle of the frame, on lines without a badline:
// background, character set, bitmap mode, invalid mode (ECM + bitmap), border.
// The writes land at the start of the line, outside the visible area.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$08
        sta $d016
        FillScreen(0)
frame:  lda #$1b
        sta $d011
        lda #$14
        sta $d018
        lda #6
        sta $d021
        lda #14
        sta $d020
        ldx #2
        WaitLine(92)
        stx $d021       // red background from line 92
        ldx #$16
        WaitLine(124)
        stx $d018       // lowercase from line 124
        ldx #$3b
        WaitLine(156)
        stx $d011       // bitmap (ROM seen as a bitmap) from line 156
        ldx #$7b
        WaitLine(196)
        stx $d011       // invalid mode: black
        ldx #0
        WaitLine(228)
        stx $d020       // black border
        WaitLine(255)
        jmp frame
