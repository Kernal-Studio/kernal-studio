# 0007. 6510 execution model and emulator thread

## Decision

### CPU exact on the bus

The CPU runs instruction by instruction, but each instruction performs on the `Bus` trait
exactly the sequence of accesses of the real 6502, cycle by cycle:

- dummy reads: the byte after a one-byte opcode, the uncorrected address when a page is crossed,
  the zero-page pointer before indexing, the stack before RTS/RTI/PLA/PLP;
- double write of read-modify-write instructions (original value, then result);
- exact sequences for JSR, RTS, RTI, BRK, IRQ, NMI and reset.

A call to `Bus::read` or `Bus::write` is worth one cycle: the cycle count follows from the
accesses instead of a table. The bus advances the chips by one cycle at each access, and makes
the CPU wait when the VIC-II holds the bus. `Cpu` is generic over `Bus`, so the same code is the
processor of the C128, of the TED machines and of the disk drives.

### Interrupts

Interrupts are polled between two instructions, with the delay after CLI, SEI and PLP. A taken
branch that does not cross a page polls one cycle earlier: an IRQ or an NMI edge arriving in its
last cycle waits for the next instruction. `Memory::nmi_before_last_access` keeps the NMI line
for that rule (`cia/cia_nmi_branch.asm`, identical to VICE).

### Illegal opcodes

All 256 opcodes are implemented; the `match` is exhaustive, so the compiler checks that none is
missing. For the unstable ones:

- XAA and LAX #imm use the constant $EE;
- SHA, SHX, SHY and TAS AND with (high byte of the address + 1), and replace the high byte of
  the address when a page is crossed;
- JAM locks the CPU until reset.

### Thread

The thread owns the machine. The interface sends commands through a channel and reads a snapshot
(registers, RAM, CPU view of memory, picture…) protected by a `Mutex`, published about 60 times
per second while running and after each command. While running, the thread paces itself on the
clock of the machine; if it falls more than 100 ms behind, it resynchronizes instead of catching
up. Execution stays deterministic: it depends only on the cycle count.

Messages carry a number, repeated by each publication: the interface shows a message when the
number changes, so none is lost between two reads.

**The emulation never starts by itself.** When the IDE opens, the machine is stopped, right
after reset. It runs on a deliberate action: Run, Step, Build and run.

**A ROM that is not loaded** exposes the RAM underneath: machine code can be tested without the
ROMs.

**Speed.** The core is compiled with `opt-level = 2` even in debug builds (workspace profile),
so that the tests stay fast.
