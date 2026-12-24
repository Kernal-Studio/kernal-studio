// Symbols defined in an imported file are seen by the importing one.
#define FROM_STANDARD
#if NTSC
        .const CYCLES = 65
#else
        .const CYCLES = 63
#endif
