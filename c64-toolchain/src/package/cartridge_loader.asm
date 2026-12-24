// Start of a Magic Desk cartridge that holds a program (decision 0028).
//
// Assembled by package/mod.rs, which puts these constants above:
//   START, END   addresses of the program in RAM (END excluded)
//   PAGES        number of memory pages it touches
//   SOURCE       high byte of the first page of the program in bank 0
// and the symbol BASIC when RUN starts the program.
//
// The program keeps in ROM the low byte of its RAM address, so that one
// index serves both sides of the copy.

.const LOADER = $0334       // where the copy runs: the cassette buffer
.const BANK = $de00         // bank number; bit 7 takes the cartridge away
.const PORT = $01

.const bank = $f7
.const pages = $f8
.const config = $f9
.const source = $fb
.const target = $fd

*= $8000 "Cartridge"
    .word cold
    .word $febc             // RESTORE: end of the KERNAL interrupts
    .byte $c3, $c2, $cd, $38, $30

// What the KERNAL and BASIC do at reset, without the startup message.
cold:
    sei
    stx $d016
    jsr $fda3               // CIAs, SID, processor port
    jsr $fd50               // RAM
    jsr $fd15               // KERNAL vectors
    jsr $ff5b               // screen and keyboard
    ldx #<$a000             // the RAM test stopped at the cartridge
    ldy #>$a000
    clc
    jsr $ff99               // MEMTOP
    jsr $e453               // BASIC vectors
    jsr $e3bf               // BASIC variables
    jsr $a644               // NEW
    ldx #$fb
    txs

    sei
    lda #0
    sta bank
    sta source
    sta target
    lda #PAGES
    sta pages
    lda #SOURCE
    sta source+1
    lda #>START
    sta target+1
    ldx #ram_end-ram
move:
    lda ram-1,x
    sta LOADER-1,x
    dex
    bne move
    ldy #<START
    jmp LOADER

// Runs in RAM, wherever it is: no absolute address inside.
ram:
page:
    ldx #$37
    lda target+1            // under the I/O area, write with all RAM
    and #$f0
    cmp #$d0
    bne chosen
    ldx #$34
chosen:
    stx config
copy:
    lda (source),y
    ldx config
    stx PORT
    sta (target),y
    ldx #$37
    stx PORT
    iny
    bne copy
    inc target+1
    dec pages
    beq done
    inc source+1
    lda source+1
    cmp #$a0
    bne page
    lda #$80
    sta source+1
    inc bank
    lda bank
    sta BANK
    bne page

done:
    lda #$80
    sta BANK
    ldx #7
    lda #0
clear:
    sta bank,x
    dex
    bpl clear
#if BASIC
    ldx #<END
    stx $2d
    ldx #>END
    stx $2e
    jsr $ff90               // no KERNAL messages, as RUN does
    cli
    jsr $a533               // links of the BASIC lines
    jsr $a659               // CLR, back to the first line
    jmp $a7ae               // run
#else
    cli
    jsr START
    jmp $a474               // READY.
#endif
ram_end:
