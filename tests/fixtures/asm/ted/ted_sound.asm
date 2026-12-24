// TED sound (decision 0022): a sequence of settings, each held for 25
// frames, to compare with xplus4's sound (`vice_audio ted_sound --plus4`).
//   1. voice 1, square, frequency $300, volume 8
//   2. the same, frequency $3C0
//   3. voice 2, square, frequency $200, volume 8
//   4. both voices, volumes 8
//   5. voice 2 noise, frequency $380
//   6. voice 2 noise, frequency $3F0
//   7. D/A mode (bit 7) with voice 1, volumes 0 to 8, 10 frames each
//   8. D/A mode with both voices, volume 8
//   9. voice 1, square, frequency $3C0, volumes 0 to 15, 10 frames each
//  10. both voices, squares $3C0 and $380, volumes 0 to 15, 10 frames each
//  11. silence

#import "common.asm"

.label FREQ1_LO = $ff0e
.label FREQ2_LO = $ff0f
.label FREQ2_HI = $ff10
.label SOUND = $ff11
.label FREQ1_HI = $ff12

        sei
        lda #0
        sta SOUND
        lda #$00
        sta FREQ1_LO
        lda FREQ1_HI
        and #$fc
        ora #$03
        sta FREQ1_HI
        lda #$18                // voice 1 on, volume 8
        sta SOUND
        ldx #25
        jsr frames

        lda #$c0
        sta FREQ1_LO
        ldx #25
        jsr frames

        lda #$00
        sta FREQ2_LO
        lda #$02
        sta FREQ2_HI
        lda #$28                // voice 2 on, volume 8
        sta SOUND
        ldx #25
        jsr frames

        lda #$38                // both voices
        sta SOUND
        ldx #25
        jsr frames

        lda #$80
        sta FREQ2_LO
        lda #$03
        sta FREQ2_HI
        lda #$48                // voice 2 noise
        sta SOUND
        ldx #25
        jsr frames

        lda #$f0
        sta FREQ2_LO
        ldx #25
        jsr frames

        ldy #0
volumes:
        tya
        ora #$90                // D/A mode, voice 1
        sta SOUND
        ldx #10
        jsr frames
        iny
        cpy #9
        bne volumes

        lda #$b8                // D/A mode, both voices
        sta SOUND
        ldx #25
        jsr frames

        ldy #0
square_volumes:
        tya
        ora #$10                // voice 1
        sta SOUND
        ldx #10
        jsr frames
        iny
        cpy #16
        bne square_volumes

        ldy #0
both_volumes:
        tya
        ora #$30                // both voices
        sta SOUND
        ldx #10
        jsr frames
        iny
        cpy #16
        bne both_volumes

        lda #0
        sta SOUND
done:
        jmp done

// Waits X frames: raster line 0 seen X times.
frames:
        lda $ff1d
        bne frames
        lda $ff1c
        and #1
        bne frames
wait_leave:
        lda $ff1d
        beq wait_leave
        dex
        bne frames
        rts
