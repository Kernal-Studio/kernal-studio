// Preprocessor directives, built with -define PAL and with -define NTSC,
// and with the symbols of the machines: the same bytes as KickAss each time.
        *= $1000

#import "lib/standard.asm"

#if PAL
        .const LINES = 312
#elif NTSC
        .const LINES = 263
#else
        .const LINES = 0
#endif

start:  lda #<LINES
        ldx #>LINES
        ldy #CYCLES

  #if PAL && !NTSC          // indented, with a comment
        .byte 1
  #endif
#if !PAL && (NTSC || DEBUG)
        .byte 2
#endif

#define DEBUG
#if DEBUG
debug:  inc $d020
    #if NTSC
        .text "ntsc"
    #else
        .text "pal"
    #endif
#endif
#undef DEBUG
#if DEBUG
        .byte $ff
#endif

#if FROM_STANDARD
        .byte 3
#endif

#if NEVER_DEFINED
        Anything readable: KickAss only splits these lines into tokens.
        #import "missing.asm"
    #if NTSC
        brk
    #endif
#endif

// The machine of the project (decision 0022).
#if TED && PLUS4
        .byte $44
#elif TED
        .byte $16
#elif C128
        .byte $80
#elif C64
        .byte $64
#endif
        rts
