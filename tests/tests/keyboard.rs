//! Real keyboard: everything goes through the CIA 1 matrix
//! and the KERNAL scan, like keys pressed on a real C64.

use c64_core::C64;
use c64_core::keyboard::{C64Key, Tap};
use c64_tests::{boot_c64, run_until_ready};

const PAL_CLOCK_HZ: u32 = c64_core::Timing::PAL.clock_hz;

fn screen_text(c64: &C64) -> Vec<String> {
    (0..25)
        .map(|row| {
            c64.mem.ram[0x0400 + row * 40..0x0400 + row * 40 + 40]
                .iter()
                .map(|&c| match c & 0x7f {
                    0 => '@',
                    c @ 1..=26 => (b'@' + c) as char,
                    c @ 0x20..=0x3f => c as char,
                    _ => '?',
                })
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

fn has_line(c64: &C64, text: &str) -> bool {
    screen_text(c64).iter().any(|l| l.trim_start() == text)
}

/// Types the text, waits for the keystrokes to finish, then lets BASIC work.
fn type_text(c64: &mut C64, text: &str) {
    c64.mem.keyboard.type_taps(Tap::for_text(text));
    while c64.mem.keyboard.is_typing() {
        c64.run_for(10_000);
    }
    c64.run_for(PAL_CLOCK_HZ as u64 / 5);
}

#[test]
fn type_list_and_run_a_basic_program() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);

    type_text(&mut c64, "10 PRINT \"HELLO\";6*7\r20 GOTO 10\r");
    // Nothing runs: the lines are stored in BASIC memory.
    // 18 bytes: link, line number, PRINT, ` "HELLO";6*7`, end of line.
    assert_eq!(
        c64.mem.ram[0x0801..0x0803],
        [0x13, 0x08][..],
        "link of line 10"
    );

    type_text(&mut c64, "LIST\r");
    assert!(
        has_line(&c64, "10 PRINT \"HELLO\";6*7"),
        "{:#?}",
        screen_text(&c64)
    );
    assert!(has_line(&c64, "20 GOTO 10"));

    type_text(&mut c64, "RUN\r");
    let lines = screen_text(&c64);
    assert!(
        lines.iter().filter(|l| l.as_str() == "HELLO 42").count() >= 3,
        "{lines:#?}"
    );

    // RUN/STOP + RESTORE: stops the program and returns to the prompt.
    c64.mem.keyboard.set_held(&[C64Key::RunStop], None);
    c64.run_for(PAL_CLOCK_HZ as u64 / 20);
    c64.mem.keyboard.set_restore(true);
    c64.run_for(PAL_CLOCK_HZ as u64 / 20);
    c64.mem.keyboard.set_restore(false);
    c64.mem.keyboard.set_held(&[], None);
    c64.run_for(PAL_CLOCK_HZ as u64 / 2);
    assert!(has_line(&c64, "READY."), "{:#?}", screen_text(&c64));
    assert!(
        c64.run_until_basic_ready(PAL_CLOCK_HZ as u64),
        "BASIC waits for a command"
    );

    // And the program is still there.
    type_text(&mut c64, "LIST 20\r");
    assert!(has_line(&c64, "20 GOTO 10"));
}

#[test]
fn shifted_characters_and_held_keys() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    // Characters that need SHIFT on the C64, mixed with others that forbid it.
    type_text(&mut c64, "PRINT \"(A:B)?<>\"\r");
    assert!(has_line(&c64, "(A:B)?<>"), "{:#?}", screen_text(&c64));

    // Held key: a letter does not repeat (KERNAL setting, $028A = 0)…
    c64.mem.keyboard.set_held(&[C64Key::X], None);
    c64.run_for(PAL_CLOCK_HZ as u64);
    c64.mem.keyboard.set_held(&[], None);
    c64.run_for(PAL_CLOCK_HZ as u64 / 10);
    assert_eq!(c64.mem.ram[0x00d3], 1, "a single X, cursor in column 1");
    // … but the cursor key repeats while it is held.
    c64.mem.keyboard.set_held(&[C64Key::CursorRight], None);
    c64.run_for(PAL_CLOCK_HZ as u64);
    c64.mem.keyboard.set_held(&[], None);
    c64.run_for(PAL_CLOCK_HZ as u64 / 10);
    assert!(c64.mem.ram[0x00d3] > 10, "column {}", c64.mem.ram[0x00d3]);
}

/// CIA level 2: the port 2 joystick reads at $DC00, the port 1 joystick at
/// $DC01 (active-low bits), from a BASIC program running while they are
/// moved. As on the real machine, a joystick moved while typing would show
/// up as keys: nothing is typed meanwhile.
#[test]
fn joysticks_read_from_basic() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    type_text(
        &mut c64,
        "10 POKE 1024,PEEK(56320):POKE 1025,PEEK(56321):GOTO 10\rRUN\r",
    );
    let read = |c64: &C64| (c64.mem.ram[0x0400] & 0x1f, c64.mem.ram[0x0401] & 0x1f);
    assert_eq!(read(&c64), (0x1f, 0x1f), "nothing pressed");
    c64.mem.keyboard.set_joystick(2, 0x10 | 0x04); // fire + left
    c64.run_for(PAL_CLOCK_HZ as u64 / 5);
    assert_eq!(read(&c64).0, 0x1f & !0x14);
    c64.mem.keyboard.set_joystick(2, 0);
    c64.mem.keyboard.set_joystick(1, 0x02); // down
    c64.run_for(PAL_CLOCK_HZ as u64 / 5);
    assert_eq!(read(&c64), (0x1f, 0x1f & !0x02));
}

#[test]
fn a_key_after_a_short_shifted_key_is_not_shifted() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    let frame = 19_656u64;
    let held = |c64: &mut C64, keys: &[C64Key], frames: u64| {
        c64.mem.keyboard.set_held(keys, None);
        c64.run_for(frames * frame);
    };
    // As the virtual keyboard sends them: SHIFT+S for one frame, then F.
    held(&mut c64, &[C64Key::LeftShift], 20);
    // Both messages can reach the emulator before it runs a cycle.
    held(&mut c64, &[C64Key::S, C64Key::LeftShift], 0);
    held(&mut c64, &[], 20);
    held(&mut c64, &[C64Key::F], 0);
    held(&mut c64, &[], 20);
    let line = &c64.mem.ram[0x0400 + 6 * 40..0x0400 + 6 * 40 + 2];
    // Screen codes: SHIFT+S is the heart ($53), F is $06.
    assert_eq!(line, [0x53, 0x06], "{:#?}", screen_text(&c64));
}

#[test]
fn paddles_are_read_through_the_sid() {
    let Some(mut c64) = boot_c64() else { return };
    run_until_ready(&mut c64);
    c64.mem.keyboard.set_pots(1, Some([0x30, 0x31]));
    c64.mem.keyboard.set_pots(2, Some([0xa0, 0xa1]));
    // SEI; select a port in $DC00; wait over 512 cycles; read POTX/POTY.
    #[rustfmt::skip]
    let code = [
        0x78,
        0xa9, 0x40, 0x8d, 0x00, 0xdc,
        0xa2, 0x00, 0xca, 0xd0, 0xfd,
        0xad, 0x19, 0xd4, 0x8d, 0x00, 0xc1,
        0xad, 0x1a, 0xd4, 0x8d, 0x01, 0xc1,
        0xa9, 0x80, 0x8d, 0x00, 0xdc,
        0xa2, 0x00, 0xca, 0xd0, 0xfd,
        0xad, 0x19, 0xd4, 0x8d, 0x02, 0xc1,
        0x58, 0x60,
    ];
    c64.mem.ram[0xc000..0xc000 + code.len()].copy_from_slice(&code);
    type_text(&mut c64, "SYS49152\r");
    assert_eq!(c64.mem.ram[0xc100..0xc103], [0x30, 0x31, 0xa0][..]);
}
