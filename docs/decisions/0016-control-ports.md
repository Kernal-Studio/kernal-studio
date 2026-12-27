# 0016. Control ports: joysticks, mouse, paddles, light pen

## Decision

### A device per port

Each port holds a **joystick**, a **1351 mouse**, **paddles**, a **light pen** (port 1 only,
where the VIC-II reads it) or **nothing**. The Joystick panel shows the devices of both ports,
then one box per port made for what is plugged in.

**These choices belong to the project** (`.c64/joystick.toml`): a paddle game and a two-player
game do not want the same ports. The file is written at the first change made while the project
is open; until then the project follows `[joystick]` of `c64.toml`, which also serves without a
project. Keys, gamepad controls and autofire rate stay in `c64.toml`: they depend on the person
and the PC.

### Joysticks

- **One input per joystick**: PC keys, gamepad 1, gamepad 2 or on-screen only. An input drives
  one port: choosing that of the other port swaps the two. By default the keys are on port 2 and
  the first gamepad on port 1.
- **On-screen joystick**, one per joystick: eight directions by 45° sectors with a dead zone,
  and a fire button. A right click locks fire, so that a single mouse can move while firing.
- `joystick::Mixer` combines the sources of a port and sends only the ports that change, once
  per frame.
- **Keys** are chosen in Settings ▸ Emulator ▸ Joystick (arrows and right Ctrl by default). A
  joystick key is detected by its logical key when pressed, released by its physical key, and
  types nothing. Keys the IDE needs are refused. While its port holds no joystick, a key keeps
  its role as a C64 key.
- **In the screen editor, these keys type.** While the machine waits for a line (BASIC prompt or
  `INPUT`), they are C64 keys again: the arrows move the cursor, to correct a line and run it
  again. The emulator recognizes the loop of the KERNAL that waits for a key
  (`C64::at_basic_prompt`), left for less than a fifth of a second. A key held when a program
  starts stays a C64 key until released. A program that plays from an interrupt, with the prompt
  still there, only gets the gamepads and the on-screen joystick.
- **Gamepads** through `gilrs`, with hot plugging:
  - each action has a list of controls, as the D-pad and the stick are both of use; "Change"
    replaces the list with the next control pressed, "Add" completes it. A control belongs to
    one action;
  - one mapping for all gamepads; buttons are named by their position, since letters change from
    one brand to another;
  - buttons `gilrs` does not recognize are accepted by their system code (`Button65824`), as
    many USB joysticks need;
  - the secondary keyboard interfaces that the kernel presents as gamepads ("System Control",
    "Consumer Control") are discarded.
- **Autofire** is a switch per joystick, with a common rate (2 to 20 shots a second). The first
  shot leaves at once. The buttons of the mouse and paddles are not repeated.
- **Second button** (C64GS, Cheetah Annihilator), off by default: it ties POTX of its port to +5
  V, so a program reads $00 in $D419 while it is held. While the switch is off, its key keeps
  its role as a C64 key and its gamepad controls fire like the first button.

### Mouse, paddles and light pen

They are played with **the PC mouse over the C64 screen**, which is not captured: leaving the
screen gives the mouse back to the IDE.

- **1351 mouse**, proportional mode: the motion moves two counters, read on POTX and POTY (bits
  1-6). Left button: fire line; right button: "up" line.
- **Paddles**: the horizontal position gives paddle 1 (POTX), from $FF at the left to $00 at the
  right, as turning a paddle clockwise lowers its resistance. The left button is its fire
  ("left" line). Paddle 2 reads $FF.
- **On-screen paddle**, one per port: a knob to drag and a fire button. A double click **locks
  the pointer** on it: its raw motion turns the knob and a click anywhere fires. Another double
  click, Escape or the loss of the focus gives the pointer back. The grab is `Locked` on macOS
  and `Confined` elsewhere, since X11 and Windows cannot lock.
- **Light pen**: the VIC-II pulses LP when its beam draws the pixel under the mouse. The left
  button is that of the pen, on the "up" line. Brightness is ignored, as in VICE.

The state of the devices belongs to the PC: it is not saved in snapshots.

On a C16 or Plus/4, which have no SID, only joysticks are offered, without a second button.

## Not done

A second paddle, pointer capture for the 1351 and its joystick mode, joysticks whose second
button uses another line, unrecognized gamepad axes.
