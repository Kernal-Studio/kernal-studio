// Light pen latch, triggered from CIA 1: PB4 is an output, and taking it low
// pulls the LP line of the VIC-II down. Each frame, PB4 goes low on one cycle
// of a line, then $D013, $D014 and $D019 are stored at `results`: a sweep of
// the 63 cycles of line 100 and some of line 300. Then: a second edge in the
// same frame (ignored), and the line held low across the start of a frame.
// The display is off: no badline steals a cycle.
#import "timeline.asm"
BasicUpstart2(start)

.const results = $c000

.macro Store(index) {
        lda $d013
        sta results + index * 3
        lda $d014
        sta results + index * 3 + 1
        lda $d019
        sta results + index * 3 + 2
        .eval now = now + 24
}

.macro Release() {
        lda #$ff
        sta $dc01
        sta $d019
        .eval now = now + 10
}

start:  sei
        lda #$7f
        sta $dc0d
        sta $dd0d
        lda $dc0d
        lda $dd0d
        lda #0
        sta $d01a
        sta $d015
        lda #$0b
        sta $d011
        lda #$ff
        sta $dc01
        sta $d019
        lda #$10
        sta $dc03
        ldx #0
        lda #$55
!:      sta results,x
        sta results + $100,x
        inx
        bne !-

.var index = 0
// Every cycle of line 100.
.for (var c = 1; c <= 63; c++) {
        Sync(98)
        Poke($dc01, $ef, 100, c)
        Store(index)
        Release()
        .eval index = index + 1
}
// From cycle 1 of line 255 to cycle 1 of line 299: `Sync` only sees the low
// 8 bits of $D012. 63 cycles a turn; the loop never crosses a page.
.macro DownTo299() {
        Sync(254)
        jmp start
        .align 16
start:  ldy #44
turn:   ldx #11
!:      dex
        bne !-
        nop
        dey
        bne turn
    .eval now = now + 3 + 2 + 44 * 63 - 1
}

// Some cycles of line 300 (above 255: $D014 holds the low 8 bits).
.for (var c = 1; c <= 63; c = c + 7) {
        DownTo299()
        Poke($dc01, $ef, 300, c)
        Store(index)
        Release()
        .eval index = index + 1
}
// A second edge in the same frame: the latch keeps the first one.
        Sync(99)
        Poke($dc01, $ef, 100, 20)
        Poke($dc01, $ff, 100, 40)
        Poke($dc01, $ef, 102, 30)
        Store(index)
        Release()
.eval index = index + 1
// Held low across the start of the next frame.
        DownTo299()
        Poke($dc01, $ef, 300, 10)
        Store(index)
.eval index = index + 1
        lda #$ff
        sta $d019
        Sync(49)
        Store(index)
        Release()
.eval index = index + 1
// Released at line 0: is the latch armed again on the same frame?
        DownTo299()
        Poke($dc01, $ef, 300, 10)
        Sync(4)
        Poke($dc01, $ff, 5, 10)
        Poke($dc01, $ef, 20, 30)
        Store(index)
        Release()
.eval index = index + 1
done:   lda #1
        sta results + $1ff
        jmp *
