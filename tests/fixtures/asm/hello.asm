// Test program: writes a message on screen line 10,
// turns the border black, then loops.
#import "lib/consts.asm"

BasicUpstart2(start)

start:
        ldx #0
!loop:  lda message,x
        beq !done+
        sta $0400 + 10 * 40,x
        lda #COLOR
        sta $d800 + 10 * 40,x
        inx
        bne !loop-
!done:  lda #0
        sta $d020
        #import "lib/wait.asm"

.encoding "screencode_upper"
message: .text "HELLO FROM KICKASS"
        .byte 0
