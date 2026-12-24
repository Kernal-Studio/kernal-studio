@init:
    jmp @start
@play:
    jmp @paced
@sfx:
    jmp @start_sfx

// Init: A = song.
@start:
    tay
    ldx @song_first,y
    tya
// A = song, X = position to start from (counted among all the songs).
@start_at:
    pha
    txa
    pha
    lda #0
    ldy #@vars_end - @vars
@clear_vars:
    dey
    sta @vars,y
    bne @clear_vars
    ldy #$18
@clear_sid:
    sta $d400,y
    dey
    bpl @clear_sid
    ldy #3
@set_offsets:
    lda @sid_offset,y
    sta @offset,y
    dey
    bpl @set_offsets
    // The first call reads the row after the last one: row 0 of position X.
    pla
    tax
    dex
    stx @pos
    pla
    tay
    lda @song_end,y
    sta @end_pos
    lda @song_loop,y
    sta @loop_pos
    lda @song_speed,y
    sta @row_frames
    lda #@rows
    sta @row
    lda #2
    sta @tick
    lda #15
    sta @volume
    // The machine: the KERNAL writes 1 (PAL) or 0 (NTSC) at $02A6. Notes
    // are read from 0 on PAL and from ntsc_notes on NTSC; the pace makes
    // the tempo the same on both (0: every call plays one frame).
    ldy #0
    ldx #@pal_pace
    lda $02a6
    bne @set_machine
    ldy #@ntsc_notes
    ldx #@ntsc_pace
@set_machine:
    sty @notes
    stx @pace
    stx @pace_count
    rts

// Play: one frame, but on the other standard than the one the music is
// written for, one call in six is skipped (NTSC) or one call in five plays
// two frames (PAL).
@paced:
    lda @pace
    beq @frame
    dec @pace_count
    bne @frame
    sta @pace_count
    lda @notes
    bne @skip
    jsr @frame
    jmp @frame
@skip:
    rts

// Sound effect A on voice 3, from the next frame. The music of voice 3 is
// not heard until its next note after the effect: its registers are written
// at $D419-$D41F, which the SID ignores.
@start_sfx:
    tax
    inx
    lda #0
    sta @sfx_time
    sta $d412
    sta $d413
    sta $d414
    lda #25
    sta @offset + 2
    stx @sfx_next
    rts

@frame:
    lda $fb
    pha
    lda $fc
    pha
    lda #0
    sta @apply
    lda @tick
    bne @count_down
    lda @row_frames
    sta @tick
    inc @apply
@count_down:
    dec @tick
    ldx #2
@voice_loop:
    lda @apply
    beq @row_applied
    jsr @apply_row
@row_applied:
    lda @started,x
    beq @voice_done
    jsr @voice
@voice_done:
    dex
    bpl @voice_loop

    // Sound effect: started, then played on its own slot, 3.
    ldy @sfx_next
    beq @sfx_play
    dey
    lda @sfx_length,y
    sta @sfx_time
    lda @sfx_instrument,y
    sta @selected + 3
    lda @sfx_note,y
    sta @new_note + 3
    lda #0
    sta @sfx_next
    sta @command + 3
    ldx #3
    jsr @trigger
@sfx_play:
    lda @sfx_time
    beq @sfx_done
    ldx #3
    jsr @voice
    dec @sfx_time
    bne @sfx_done
    lda #$fe
    sta @gate + 3
    and @control + 3
    sta $d412
@sfx_done:

    // Filter and volume, shared by the voices.
    lda @cutoff
    sta $d416
    lda @routing
    ora @resonance
    sta $d417
    lda @mode
    ora @volume
    sta $d418
    lda @sweep
    beq @sweep_done
    bmi @sweep_down
    clc
    adc @cutoff
    bcc @sweep_store
    lda #$ff
    bne @sweep_store
@sweep_down:
    clc
    adc @cutoff
    bcs @sweep_store
    lda #0
@sweep_store:
    sta @cutoff
@sweep_done:

    // The next row is read two frames early, to release its notes in time.
    lda @tick
    cmp #1
    bne @frame_end
    jsr @fetch
@frame_end:
    pla
    sta $fc
    pla
    sta $fb
    rts

// Reads the next row of the three voices.
@fetch:
    lda @row
    cmp #@rows
    bcc @read_row
    lda #0
    sta @row
    inc @pos
    lda @pos
    cmp @end_pos
    bcc @load_patterns
    lda @loop_pos
    sta @pos
@load_patterns:
    ldx #0
    ldy @pos
    lda @order1,y
    jsr @set_pattern
    inx
    ldy @pos
    lda @order2,y
    jsr @set_pattern
    inx
    ldy @pos
    lda @order3,y
    jsr @set_pattern
@read_row:
    inc @row
    ldx #2
@read_voice:
    lda #$61
    sta @new_note,x
    lda #0
    sta @new_instrument,x
    sta @new_command,x
    lda @rest,x
    beq @read_pattern
    dec @rest,x
    jmp @read_next
@read_pattern:
    lda @pointer_lo,x
    sta $fb
    lda @pointer_hi,x
    sta $fc
    ldy #0
@read_byte:
    lda ($fb),y
    iny
    cmp #$e0
    bcs @read_command
    cmp #$c0
    bcs @read_instrument
    cmp #$80
    bcs @read_rest
    sta @new_note,x
@row_end:
    tya
    clc
    adc $fb
    sta @pointer_lo,x
    lda #0
    adc $fc
    sta @pointer_hi,x
    // Hard restart: the envelope falls before the note, which starts cleanly.
    lda @new_note,x
    cmp #$60
    bcs @read_next
    lda @new_command,x
    cmp #3
    beq @read_next
    lda #$fe
    sta @gate,x
    ldy @offset,x
    and @control,x
    sta $d404,y
    lda #0
    sta $d405,y
    sta $d406,y
@read_next:
    dex
    bpl @read_voice
    rts
@read_rest:
    and #$3f
    sta @rest,x
    jmp @row_end
@read_instrument:
    and #$1f
    sta @new_instrument,x
    jmp @read_byte
@read_command:
    and #$0f
    sta @new_command,x
    lda ($fb),y
    iny
    sta @new_parameter,x
    jmp @read_byte

// Voice X starts pattern A.
@set_pattern:
    tay
    lda @pattern_lo,y
    sta @pointer_lo,x
    lda @pattern_hi,y
    sta @pointer_hi,x
    lda #0
    sta @rest,x
    rts

// Voice X plays the row read two frames before.
@apply_row:
    lda @new_command,x
    sta @command,x
    lda @new_parameter,x
    sta @parameter,x
    lda @new_instrument,x
    beq @same_instrument
    sec
    sbc #1
    sta @selected,x
@same_instrument:
    lda @new_note,x
    cmp #$61
    beq @to_commands
    cmp #$60
    bne @note_on
    lda #$fe
    sta @gate,x
@to_commands:
    jmp @row_commands
@note_on:
    lda @command,x
    cmp #3
    bne @trigger
    lda @started,x
    beq @trigger
    // Glide: same pitch as before, seen from the new note.
    lda @note,x
    clc
    adc @notes
    tay
    lda @freq_lo,y
    clc
    adc @bend_lo,x
    sta @bend_lo,x
    lda @freq_hi,y
    adc @bend_hi,x
    sta @bend_hi,x
    lda @new_note,x
    sta @note,x
    clc
    adc @notes
    tay
    lda @bend_lo,x
    sec
    sbc @freq_lo,y
    sta @bend_lo,x
    lda @bend_hi,x
    sbc @freq_hi,y
    sta @bend_hi,x
    jmp @row_commands
@trigger:
    // Voice 3 is heard again at its first note after an effect.
    cpx #2
    bne @trigger_on
    lda @sfx_time
    bne @trigger_on
    lda #14
    sta @offset + 2
@trigger_on:
    lda @new_note,x
    sta @note,x
    lda #$ff
    sta @gate,x
    sta @started,x
    lda #0
    sta @bend_lo,x
    sta @bend_hi,x
    sta @step,x
    sta @pulse_dir,x
    sta @vib_dir,x
    sta @vib_lo,x
    sta @vib_hi,x
    ldy @selected,x
    tya
    sta @instrument,x
    lda @ins_pulse_lo,y
    sta @pulse_lo,x
    lda @ins_pulse_hi,y
    sta @pulse_hi,x
    lda @ins_vib_delay,y
    sta @vib_wait,x
    lda @ins_vib_speed,y
    lsr
    adc #0
    sta @vib_count,x
    // A voice not heard leaves the filter alone.
    lda @offset,x
    cmp #25
    beq @filter_done
    lda @ins_filter,y
    beq @unfiltered
    sta @mode
    lda @ins_resonance,y
    sta @resonance
    lda @ins_cutoff,y
    sta @cutoff
    lda @ins_sweep,y
    sta @sweep
    lda @routing
    ora @voice_bit,x
    bne @set_routing
@unfiltered:
    lda @voice_bit,x
    eor #$ff
    and @routing
@set_routing:
    sta @routing
@filter_done:
    lda @ins_sr,y
    pha
    lda @ins_ad,y
    pha
    // Vibrato: a fraction of the distance to the next semitone.
    lda @ins_vib_shift,y
    beq @envelope
    sta @index
    lda @note,x
    clc
    adc @notes
    tay
    lda @freq_lo + 1,y
    sec
    sbc @freq_lo,y
    sta @vib_lo,x
    lda @freq_hi + 1,y
    sbc @freq_hi,y
    sta @vib_hi,x
    ldy @index
@vib_divide:
    lsr @vib_hi,x
    ror @vib_lo,x
    dey
    bne @vib_divide
@envelope:
    ldy @offset,x
    pla
    sta $d405,y
    pla
    sta $d406,y
@row_commands:
    ldy @offset,x
    lda @command,x
    cmp #5
    beq @set_attack_decay
    cmp #6
    beq @set_sustain_release
    cmp #12
    beq @set_cutoff
    cmp #13
    beq @set_volume
    cmp #15
    beq @set_speed
    rts
@set_attack_decay:
    lda @parameter,x
    sta $d405,y
    rts
@set_sustain_release:
    lda @parameter,x
    sta $d406,y
    rts
@set_cutoff:
    lda @parameter,x
    sta @cutoff
    rts
@set_volume:
    lda @parameter,x
    and #15
    sta @volume
    rts
@set_speed:
    lda @parameter,x
    sta @row_frames
    sta @tick
    dec @tick
    rts

// One frame of voice X.
@voice:
    lda @command,x
    beq @vibrato
    cmp #4
    bcs @vibrato
    tay
    lda @parameter,x
    asl
    sta @value_lo
    lda #0
    rol
    sta @value_hi
    asl @value_lo
    rol @value_hi
    dey
    beq @slide_up
    dey
    beq @slide_down
    lda @bend_hi,x
    bmi @glide_up
    jsr @bend_down
    bcs @pitch
    bcc @glide_end
@glide_up:
    jsr @bend_up
    bcc @pitch
@glide_end:
    lda #0
    sta @bend_lo,x
    sta @bend_hi,x
    beq @pitch
@slide_up:
    jsr @bend_up
    jmp @pitch
@slide_down:
    jsr @bend_down
    jmp @pitch
@vibrato:
    lda @vib_lo,x
    ora @vib_hi,x
    beq @pitch
    lda @vib_wait,x
    beq @vib_move
    dec @vib_wait,x
    jmp @pitch
@vib_move:
    lda @vib_lo,x
    sta @value_lo
    lda @vib_hi,x
    sta @value_hi
    lda @vib_dir,x
    bne @vib_down
    jsr @bend_up
    jmp @vib_turn
@vib_down:
    jsr @bend_down
@vib_turn:
    dec @vib_count,x
    bne @pitch
    ldy @instrument,x
    lda @ins_vib_speed,y
    sta @vib_count,x
    lda @vib_dir,x
    eor #1
    sta @vib_dir,x

    // Step of the wave table: waveform and note.
@pitch:
    ldy @instrument,x
    lda @ins_wave,y
    clc
    adc @step,x
    sta @index
    inc @step,x
    lda @step,x
    cmp @ins_wave_length,y
    bcc @step_done
    lda @ins_wave_loop,y
    sta @step,x
@step_done:
    ldy @index
    lda @wave_control,y
    sta @control,x
    lda @wave_note,y
    bmi @absolute_note
    clc
    adc @note,x
    sec
    sbc #$40
    bpl @note_positive
    lda #0
@note_positive:
    cmp #95
    bcc @absolute_note
    lda #94
@absolute_note:
    and #$7f
    clc
    adc @notes
    tay
    lda @freq_lo,y
    clc
    adc @bend_lo,x
    sta @value_lo
    lda @freq_hi,y
    adc @bend_hi,x
    sta @value_hi
    // The frequency stops at both ends instead of wrapping around.
    lda @bend_hi,x
    bmi @bent_down
    bcc @pulse
    lda #$ff
    bne @limit
@bent_down:
    bcs @pulse
    lda #0
@limit:
    sta @value_lo
    sta @value_hi

    // Pulse width, back and forth between $0100 and $0F00.
@pulse:
    ldy @instrument,x
    lda @ins_pulse_speed,y
    beq @write_voice
    lda @pulse_dir,x
    bne @pulse_down
    lda @pulse_hi,x
    cmp #15
    bcs @pulse_turn
@pulse_up:
    lda @pulse_lo,x
    clc
    adc @ins_pulse_speed,y
    sta @pulse_lo,x
    bcc @write_voice
    inc @pulse_hi,x
    bcs @write_voice
@pulse_down:
    lda @pulse_hi,x
    beq @pulse_turn_up
@pulse_lower:
    lda @pulse_lo,x
    sec
    sbc @ins_pulse_speed,y
    sta @pulse_lo,x
    bcs @write_voice
    dec @pulse_hi,x
    bcc @write_voice
@pulse_turn:
    lda #1
    sta @pulse_dir,x
    bne @pulse_lower
@pulse_turn_up:
    sta @pulse_dir,x
    beq @pulse_up

@write_voice:
    ldy @offset,x
    lda @pulse_lo,x
    sta $d402,y
    lda @pulse_hi,x
    sta $d403,y
    lda @value_lo
    sta $d400,y
    lda @value_hi
    sta $d401,y
    lda @control,x
    and @gate,x
    sta $d404,y
    rts

// Moves the pitch of voice X by the value; the carry tells if it crossed 0.
@bend_up:
    lda @bend_lo,x
    clc
    adc @value_lo
    sta @bend_lo,x
    lda @bend_hi,x
    adc @value_hi
    sta @bend_hi,x
    rts
@bend_down:
    lda @bend_lo,x
    sec
    sbc @value_lo
    sta @bend_lo,x
    lda @bend_hi,x
    sbc @value_hi
    sta @bend_hi,x
    rts

@sid_offset:
    .byte 0,7,14,14
@voice_bit:
    .byte 1,2,4,4

// Variables, cleared by init.
@vars:
@pos:
    .fill 1, 0
@row:
    .fill 1, 0
@tick:
    .fill 1, 0
@row_frames:
    .fill 1, 0
@apply:
    .fill 1, 0
@volume:
    .fill 1, 0
@cutoff:
    .fill 1, 0
@sweep:
    .fill 1, 0
@mode:
    .fill 1, 0
@resonance:
    .fill 1, 0
@routing:
    .fill 1, 0
@value_lo:
    .fill 1, 0
@value_hi:
    .fill 1, 0
@index:
    .fill 1, 0
@notes:
    .fill 1, 0
@pace:
    .fill 1, 0
@pace_count:
    .fill 1, 0
@end_pos:
    .fill 1, 0
@loop_pos:
    .fill 1, 0
@sfx_next:
    .fill 1, 0
@sfx_time:
    .fill 1, 0
@offset:
    .fill 4, 0
@pointer_lo:
    .fill 3, 0
@pointer_hi:
    .fill 3, 0
@rest:
    .fill 3, 0
@new_note:
    .fill 4, 0
@new_instrument:
    .fill 3, 0
@new_command:
    .fill 3, 0
@new_parameter:
    .fill 3, 0
@command:
    .fill 4, 0
@parameter:
    .fill 4, 0
@selected:
    .fill 4, 0
@instrument:
    .fill 4, 0
@started:
    .fill 4, 0
@note:
    .fill 4, 0
@gate:
    .fill 4, 0
@control:
    .fill 4, 0
@step:
    .fill 4, 0
@bend_lo:
    .fill 4, 0
@bend_hi:
    .fill 4, 0
@pulse_lo:
    .fill 4, 0
@pulse_hi:
    .fill 4, 0
@pulse_dir:
    .fill 4, 0
@vib_lo:
    .fill 4, 0
@vib_hi:
    .fill 4, 0
@vib_wait:
    .fill 4, 0
@vib_count:
    .fill 4, 0
@vib_dir:
    .fill 4, 0
@vars_end:
