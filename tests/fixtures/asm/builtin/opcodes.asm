// Every instruction in every addressing mode, illegal opcodes included.
* = $1000 "Opcodes"
    brk
    ora ($12,x)
    ora $12
    asl $12
    php
    ora #$12
    asl
    ora $1234
    asl $1234
    bpl *+2
    ora ($12),y
    ora $12,x
    asl $12,x
    clc
    ora $1234,y
    ora $1234,x
    asl $1234,x
    jsr $1234
    and ($12,x)
    bit $12
    and $12
    rol $12
    plp
    and #$12
    rol
    bit $1234
    and $1234
    rol $1234
    bmi *+2
    and ($12),y
    and $12,x
    rol $12,x
    sec
    and $1234,y
    and $1234,x
    rol $1234,x
    rti
    eor ($12,x)
    eor $12
    lsr $12
    pha
    eor #$12
    lsr
    jmp $1234
    eor $1234
    lsr $1234
    bvc *+2
    eor ($12),y
    eor $12,x
    lsr $12,x
    cli
    eor $1234,y
    eor $1234,x
    lsr $1234,x
    rts
    adc ($12,x)
    adc $12
    ror $12
    pla
    adc #$12
    ror
    jmp ($1234)
    adc $1234
    ror $1234
    bvs *+2
    adc ($12),y
    adc $12,x
    ror $12,x
    sei
    adc $1234,y
    adc $1234,x
    ror $1234,x
    sta ($12,x)
    sty $12
    sta $12
    stx $12
    dey
    txa
    sty $1234
    sta $1234
    stx $1234
    bcc *+2
    sta ($12),y
    sty $12,x
    sta $12,x
    stx $12,y
    tya
    sta $1234,y
    txs
    sta $1234,x
    ldy #$12
    lda ($12,x)
    ldx #$12
    ldy $12
    lda $12
    ldx $12
    tay
    lda #$12
    tax
    ldy $1234
    lda $1234
    ldx $1234
    bcs *+2
    lda ($12),y
    ldy $12,x
    lda $12,x
    ldx $12,y
    clv
    lda $1234,y
    tsx
    ldy $1234,x
    lda $1234,x
    ldx $1234,y
    cpy #$12
    cmp ($12,x)
    cpy $12
    cmp $12
    dec $12
    iny
    cmp #$12
    dex
    cpy $1234
    cmp $1234
    dec $1234
    bne *+2
    cmp ($12),y
    cmp $12,x
    dec $12,x
    cld
    cmp $1234,y
    cmp $1234,x
    dec $1234,x
    cpx #$12
    sbc ($12,x)
    cpx $12
    sbc $12
    inc $12
    inx
    sbc #$12
    nop
    cpx $1234
    sbc $1234
    inc $1234
    beq *+2
    sbc ($12),y
    sbc $12,x
    inc $12,x
    sed
    sbc $1234,y
    sbc $1234,x
    inc $1234,x
    slo ($12,x)
    nop $12
    slo $12
    anc #$12
    nop $1234
    slo $1234
    slo ($12),y
    nop $12,x
    slo $12,x
    slo $1234,y
    nop $1234,x
    slo $1234,x
    rla ($12,x)
    rla $12
    rla $1234
    rla ($12),y
    rla $12,x
    rla $1234,y
    rla $1234,x
    sre ($12,x)
    sre $12
    alr #$12
    sre $1234
    sre ($12),y
    sre $12,x
    sre $1234,y
    sre $1234,x
    rra ($12,x)
    rra $12
    arr #$12
    rra $1234
    rra ($12),y
    rra $12,x
    rra $1234,y
    rra $1234,x
    nop #$12
    sax ($12,x)
    sax $12
    xaa #$12
    sax $1234
    sha ($12),y
    sax $12,y
    tas $1234,y
    shy $1234,x
    shx $1234,y
    sha $1234,y
    lax ($12,x)
    lax $12
    lax #$12
    lax $1234
    lax ($12),y
    lax $12,y
    las $1234,y
    lax $1234,y
    dcp ($12,x)
    dcp $12
    sbx #$12
    dcp $1234
    dcp ($12),y
    dcp $12,x
    dcp $1234,y
    dcp $1234,x
    isc ($12,x)
    isc $12
    isc $1234
    isc ($12),y
    isc $12,x
    isc $1234,y
    isc $1234,x
// Other names of the illegal opcodes.
    axs #1
    ahx $1234,y
    ahx ($12),y
    isb $12
    ins $12
    dcm $12
    asr #1
    lae $1234,y
    lds $1234,y
    ane #1
    shs $1234,y
