// Scrolling and smaller window: XSCROLL 3, YSCROLL 5, 38 columns, 24 rows,
// and attributes with bit 7 set (flashing characters).
#import "common.asm"

start:  sei
        Colors($5e, $13, $00, $00, $00)
        FillSteps(CHARS, 1)
        FillSteps(ATTRS, 17)    // bit 7 set in half of them
        lda TED_CTRL1
        and #$70                // 24 rows
        ora #$15                // DEN, YSCROLL 5
        sta TED_CTRL1
        lda TED_CTRL2
        and #$f0                // 38 columns
        ora #$03                // XSCROLL 3
        sta TED_CTRL2
        jmp *
