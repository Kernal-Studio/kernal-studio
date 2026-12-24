// NMI arriving while the CPU loops on a taken branch: like the IRQ, the
// NMI is polled before the last cycle of a branch taken without a page
// crossing, so an NMI that arrives on that cycle waits one more
// instruction. The handler reads timer B of CIA 2 (started with the timer A
// that triggers the NMI): the value measures the delay to the handler.
// 1. Branch within its page, latch 4 to 19. 2. Branch crossing a page
// (no early poll), same latches.
#import "common.asm"
BasicUpstart2(start)

.const done = $02
.const back = $03          // where the NMI handler goes on (vector)

.macro Measure(n, loop) {
        lda #0
        sta $dd0e
        sta $dd0f
        lda #<cont
        sta back
        lda #>cont
        sta back + 1
        lda #$ff
        sta $dd06
        sta $dd07
        lda #n
        sta $dd04
        lda #0
        sta $dd05
        lda $dd0d
        lda #$81
        sta $dd0d
        lda #$11
        sta $dd0f
        lda #$19
        sta $dd0e
        ldy #1              // Z = 0: the BNE is taken
        jmp loop
cont:   lda #$7f
        sta $dd0d
        inx
}

start:
        Init()
        lda #$35            // KERNAL banked out: vectors in RAM
        sta $01
        lda #<nmi
        sta $fffa
        lda #>nmi
        sta $fffb
        ldx #0
        .for (var n = 4; n < 20; n++) { Measure(n, same_page) }
        .for (var n = 4; n < 20; n++) { Measure(n, crossing) }
        Show(32)

nmi:    lda $dd06
        sta results,x
        lda $dd0d
        pla                 // drop P and the return address
        pla
        pla
        jmp (back)

        .align $100
same_page:
        bne same_page

        .pc = * + $fc "crossing"
        // The BNE sits on the last two bytes of its page: its target is in
        // the page before the address that follows it.
crossing:
        bne crossing
        .byte 0, 0
