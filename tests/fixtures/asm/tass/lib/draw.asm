; Draws one character of the text.
draw    .namespace
char
        lda text,x
        sta SCREEN + 15*40,x
_end    rts
        .enc "screen"
text    .text "hello"
        .enc "none"
        .endn
