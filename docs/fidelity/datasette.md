# Fidelity: datasette

**Current level: 1** (KERNAL LOAD, SAVE and the PRESS PLAY / RECORD messages
checked by `tests/tests/datasette.rs`; the "Sherwood" turbo loader checked by
hand).

| Item | State |
|---|---|
| Read signal → CIA 1 FLAG, one falling edge per pulse | ✔ |
| Motor (port $01 bit 5), key sense (bit 4), write signal (bit 3) | ✔ |
| TAP version 0 and 1 | ✔ |
| TAP version 2 (half-waves, C16/Plus4) | ✔ read and written on TED machines (decision 0022), with the polarity of VICE (decision 0019); `xplus4` writes full waves instead, so its files do not load |
| Recording: write periods measured to the cycle | ✔, appended from the current position |
| T64 encoded in the KERNAL format | ✔ |
| Motor delay: the tape starts and stops 32,000 cycles after port $01 bit 5, a stopped pulse is not resumed | ✔ identical to VICE on an ideal tape (`tape/tape_motor.asm`, decision 0019) |
| Tape speed variations (VICE: speed tuning, wobble, azimuth error) | ✘ (an ideal tape) |
| Fast forward and rewind at 20 times the play speed, key sense down, no signal | ≈ estimate of a C2N, not compared with VICE (decision 0019) |
