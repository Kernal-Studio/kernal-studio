// Writes a message on screen line 10, then loops. Started by RUN.
* = $0801
        .word next, 10
        .byte $9e
        .text "2064"
        .byte 0
next:   .word 0

* = $0810
start:  ldx #0
loop:   lda message,x
        beq done
        sta $0400 + 10 * 40,x
        inx
        bne loop
done:   jmp done

        .encoding "screencode_upper"
message:
        .text "HELLO"
        .byte 0
