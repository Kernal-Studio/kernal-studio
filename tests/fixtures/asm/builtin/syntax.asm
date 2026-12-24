// Everything the built-in assembler understands, apart from the list of
// instructions (opcodes.asm). KickAss must give the same bytes.
* = $0801 "BASIC stub"
        .word next, 10
        .byte $9e
        .text "2064"
        .byte 0
next:   .word 0

* = $0810 "Program"
#import "lib/consts.asm"

start:  lda #<message
        sta pointer             // zero page: known above
        lda #>message
        sta pointer + 1
        ldy #0
loop:   lda (pointer),y
        beq done
        sta screen + ROW * 40,y
        iny ; bne loop          /* two instructions */
done:   jmp *

        lda later               // absolute: not known yet
        lda later + 1,x
        ldx (3 + 4) * 2
        lda (3 + 4),x
        lda (3 + 4),y
        lda [3 + 4],y
        jmp (vector)
        LDA: lda LDA            // names may look like instructions
two: names: bne two
        .label later = $12
        lda later

        .const size = end - table   // known at the end only
        lda #size
        lda size
        .const half = 7 / 2
        .byte half * 2, half, -half, 1/3*3

        .align 16
table:  .byte 1, -1, $ff, %101, 'a', 'A', '"', *-table
        .word table, -1, * , end - table
        .fill 5, $ea
        .fill 2, >end
        .fill 0, 1
end:

/* A comment
   over several lines */
message:
        .text "Hello @[]_ 123"
        .encoding "screencode_upper" ; .text "Hello @[]_ 123"
        .encoding "petscii_mixed"    ; .text "Hello @[]_ 123"
        .encoding "petscii_upper"    ; .text "Hello @[]_ 123£"
        .encoding "ascii"            ; .text "a // b /* c */ ; d ~{|}`^"
        .byte 0
* = * + 3
vector: .word start

* = $0900
        .text "after a hole"
* = $08f0 "Placed before the previous block"
        rts
