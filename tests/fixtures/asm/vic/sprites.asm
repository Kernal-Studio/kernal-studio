// Sprites: hires and multicolor, expanded, priorities, X > 255, screen
// edges, overlaps. After a few frames, the collision registers and the
// interrupt flags are written on the last line.
#import "common.asm"
BasicUpstart2(start)

start:  sei
        lda #$1b
        sta $d011
        lda #$08
        sta $d016
        lda #$14
        sta $d018
        Colors(14, 6, 2, 5, 7)
        FillScreen(0)
        ldx #0
!:      lda positions,x
        sta $d000,x
        inx
        cpx #17
        bne !-
        ldx #0
!:      lda colors,x
        sta $d025,x
        inx
        cpx #10
        bne !-
        ldx #0          // pointers: sprite n at $3000 + n * 64
!:      txa
        clc
        adc #$c0
        sta $07f8,x
        inx
        cpx #8
        bne !-
        lda #%10010010  // multicolor
        sta $d01c
        lda #%00010100  // expanded in X
        sta $d01d
        lda #%00011000  // expanded in Y
        sta $d017
        lda #%10001000  // behind the background
        sta $d01b
        lda $d01e       // clears the collisions
        lda $d01f
        lda #$ff
        sta $d019
        sta $d015       // all 8 sprites
        WaitFrame()
        WaitFrame()
        WaitFrame()
        lda $d01e
        sta $07c0
        lda $d01f
        sta $07c1
        lda $d019
        and #$06
        sta $07c2
        jmp *

//                X    Y
positions: .byte  24,  50  // 0: screen corner
           .byte  40,  60  // 1: multicolor, overlaps 0
           .byte 100, 100  // 2: expanded in X
           .byte 120, 110  // 3: expanded in Y, behind the background
           .byte  44, 150  // 4: X = 300, expanded, multicolor
           .byte  10,  40  // 5: overflows at the top left
           .byte  74, 230  // 6: X = 330, overflows at the bottom right
           .byte 130, 120  // 7: multicolor, behind, overlaps 3
           .byte %01010000 // bit 8 of X (sprites 4 and 6)
// $D025, $D026 then colors of sprites 0 to 7 (10 registers written).
colors:    .byte 7, 8, 1, 2, 3, 4, 5, 10, 13, 15

*=$3000 "sprites"
        .for (var s = 0; s < 8; s++) {
            .fill 63, mod((i * (s + 3)) ^ (s * 29) ^ floor(i / 3) * 5, 256)
            .byte 0
        }
