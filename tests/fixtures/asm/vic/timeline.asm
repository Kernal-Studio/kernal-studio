// Cycle-exact timeline for the demo effect programs. `now` is the position of
// the next instruction, in cycles since the start of line 0; `Sync` sets it,
// every macro below keeps it up to date. Cycles are in Bauer's numbering
// (1 to 63).
#import "common.asm"

.var now = 0
// Windows where the CPU is stopped: line -> first cycle, cycle it resumes at.
.var busyFirst = Hashtable()
.var busyResume = Hashtable()

// Exact wait, like `Delay`, also accepting 0.
.macro Pad(cycles) {
    .if (cycles == 1 || cycles < 0) {
        .error "timeline: cannot wait " + cycles + " cycles"
    }
    .if (cycles > 0) {
        Delay(cycles)
    }
}

// Locks onto the raster beam and leaves on cycle 1 of line `line` + 1. To be
// called below the display; sprites must be off from line 252 to `line`.
// See raster_display.asm for the method.
.macro Sync(line) {
        WaitLine(252)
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
        cmp #line
        beq go
        Delay(52)
        jmp synced
go:
    .eval now = (line + 1) * 63
}

// The CPU is stopped on `line`, from cycle `first`, and resumes at `resume`.
.macro Busy(line, first, resume) {
    .eval busyFirst.put(line, first)
    .eval busyResume.put(line, resume)
}

// Waits until cycle `cycle` of `line`, stops of the CPU deducted.
.macro Until(line, cycle) {
    .var target = line * 63 + cycle - 1
    .var stolen = 0
    .for (var l = floor(now / 63); l <= line; l++) {
        .if (busyFirst.containsKey(l)) {
            .var first = l * 63 + busyFirst.get(l) - 1
            .if (now <= first && first < target) {
                .eval stolen = stolen + busyResume.get(l) - busyFirst.get(l)
            }
        }
    }
    Pad(target - now - stolen)
    .eval now = target
}

// Writes `value` to `addr`; the write happens on cycle `cycle` of `line`.
.macro Poke(addr, value, line, cycle) {
    Until(line, cycle - 5)
    lda #value
    sta addr
    .eval now = now + 6
}

// Like `FillScreen`, with the 24 bytes after the screen: once VC is shifted,
// the VIC reads all 1024 of them, and their content at power-on is arbitrary.
.macro FillMatrix(offset) {
    FillScreen(offset)
    ldx #23
!:  txa
    eor #$55
    sta $07e8,x
    sta $dbe8,x
    dex
    bpl !-
}
