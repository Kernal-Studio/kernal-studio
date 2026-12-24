# Fidelity: 6526 CIA

**Current level: 2** (cycle-exact on timers, interrupts and the serial port output, checked against
VICE with the `tests/fixtures/asm/cia/` programs).

| Item | State |
|---|---|
| Ports A/B, directions, pull-up resistors | ✔ |
| Timers A and B: continuous, one-shot, force load, B counts A's underflows | ✔ cycle-exact (`cia_timers`) |
| Start delay, reload, skipped count after a load | ✔ (decision 0009) |
| Interrupt register: flag, bit 7 one cycle later, pin seen by the CPU one cycle later still | ✔ (`cia_irq`) |
| Mask written while the flag is set | ✔ (`cia_irq`) |
| CIA 1 → IRQ, CIA 2 → NMI, VIC bank through CIA 2 port A | ✔ |
| TOD clock: BCD, AM/PM, latch on read, stop on write, alarm, 50/60 Hz | ✔ (`cia_tod`) |
| Writing 12 into the hours: AM/PM flipped (6526 quirk) | ✔ |
| Serial bus with no device: CLK and DATA outputs (7406 inverters) read back on PA6 and PA7 | ✔ (decision 0009) |
| Serial bus with the 1541: ATN, CLK, DATA shared with the drive, exact to the cycle | ✔ (decision 0018) |
| FLAG pin: cassette read on CIA 1, flag bit 4 and interrupt | ✔ (decision 0019) |
| Serial port output: the "byte sent" flag 4 cycles after the 15th timer A underflow (those of the write cycle and the next one not counted), a byte written meanwhile follows; SDR read back | ✔ identical to VICE (`cia_sdr`, decision 0009) |
| CNT pin: nothing is connected on the C64; timer A and B count no CNT pulse, not even those of their own serial port; timer B counting A's underflows "while CNT is high" counts them all | ✔ identical to VICE (`cia_sdr`) |
| Serial port input (a device on the user port sending bits) | ✘ no such device |
| Phase of the 50 Hz mains (TOD) relative to reset | arbitrary, different from VICE (the only difference in the `cia_tod` traces) |
| Keyboard matrix, scanning in both directions | ✔ |
| Several keys pressed at the same time, ghosting | ✔ (decision 0015) |
| Joysticks on ports 1 and 2 | ✔ (PC keyboard: arrows and right Ctrl) |
| RESTORE → NMI | ✔ |
| 6526 / 6526A differences (interrupt timing) | ✘ a single model, VICE's default |

The 50 Hz mains is simulated by a pulse on the TOD pin every 985,248 / 50 cycles.
