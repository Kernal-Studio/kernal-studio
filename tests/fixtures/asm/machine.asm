// Machine code program loaded at $C000 (no BASIC line).
* = $c000
        lda #2
        sta $d021
        lda #$01        // 'A'
        sta $0400
done:   jmp done
