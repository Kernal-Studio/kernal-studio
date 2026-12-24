# Fidelity: 6510 CPU

**Current level: 3** (cycle-exact, checked by comparing traces with VICE 3.9: the full boot
up to READY., about 605,000 instructions, and the test programs are identical instruction by
instruction, timing included; decision 0007).

| Item | State |
|---|---|
| 56 official instructions, all modes | ✔ full Dormann test (decimal mode included) |
| Cycles of the 256 opcodes, page and branch penalties | ✔ unit tests |
| Dummy accesses (reads, RMW double write) | ✔ access sequence tests |
| NMOS decimal mode (N, V, Z flags) | ✔ |
| Stable illegal opcodes (SLO, RLA, SRE, RRA, SAX, LAX, DCP, ISC, ANC, ALR, ARR, SBX, LAS, NOP) | ✔ unit tests |
| Unstable opcodes (XAA, LAX #imm, SHA, SHX, SHY, TAS) | documented approximation (decision 0007) |
| JAM | ✔ locks up until reset |
| IRQ / NMI | polled between instructions; delay after CLI/SEI/PLP handled |
| Branch taken without a page crossing: IRQ polled one cycle earlier (delayed by one instruction) | ✔ (decision 0007); same rule for NMI (`cia/cia_nmi_branch.asm`) |
| Interaction with the VIC-II (RDY, cycle stealing) | ✔ |
| Trace comparison with VICE | ✔ `vice_trace`, `vice_traces` test |
