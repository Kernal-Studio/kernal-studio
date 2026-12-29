// Runs a script of reads and writes on the expansion port, and logs what it
// reads (tests/src/cart_probe.rs). Everything sits below $1000: the only RAM
// seen in every mode of a cartridge, Ultimax included.
//
// Script: 4 bytes a step, (action, address low, address high, value):
//   0 end, 1 read (logged), 2 write, 3 freeze button, 4 log the NMI count.

.const SCRIPT = $0400
.const LOG = $0c00
.const script = $fb
.const log = $fd

* = $0340
start:
        sei
        cld
        ldx #$ff
        txs
        lda #$2f
        sta $00
        lda #$37
        sta $01
        // Blank screen, no sprites, no interrupt.
        lda #$0b
        sta $d011
        lda #0
        sta $d015
        sta $d01a
        sta nmis
        lda #$14
        sta $d018
        lda #$08
        sta $d016
        lda #$3f
        sta $dd02
        sta $dd00
        lda #$7f
        sta $dc0d
        sta $dd0d
        lda $dc0d
        lda $dd0d
        // The KERNAL jumps through this vector.
        lda #<nmi
        sta $0318
        lda #>nmi
        sta $0319
        lda #<SCRIPT
        sta script
        lda #>SCRIPT
        sta script+1
        lda #<LOG
        sta log
        lda #>LOG
        sta log+1
        // A whole frame: the VIC restarts its refresh on both sides.
        jsr pause

loop:
        ldy #1
        lda (script),y
        sta read+1
        sta write+1
        iny
        lda (script),y
        sta read+2
        sta write+2
        iny
        lda (script),y
        tax
        ldy #0
        lda (script),y
        beq done
        cmp #2
        beq do_write
        cmp #3
        beq freeze
        cmp #4
        beq count
read:
        lda $ffff
store:
        sta (log),y
        inc log
        bne next
        inc log+1
        jmp next
count:
        lda nmis
        jmp store
do_write:
        txa
write:
        sta $ffff
        jmp next
// The button is pressed when the CPU comes here. VICE waits up to a frame
// before it acts: so does the program.
freeze:
        jsr pause
next:
        clc
        lda script
        adc #4
        sta script
        bcc loop
        inc script+1
        jmp loop
done:
        jmp done
pause:
        ldx #25
        ldy #0
wait:
        dey
        bne wait
        dex
        bne wait
        rts

* = $0f00
nmi:
        inc nmis
        rti
nmis:
        .byte 0

// Reset vector of the ROMs that hold one.
* = $0f10
reset:
        nop
        jmp done
