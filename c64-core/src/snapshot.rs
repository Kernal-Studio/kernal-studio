//! Snapshots: the complete machine state in a block of bytes, to save it
//! and reload it later.
//!
//! Format: `KRNLSNAP`, version (u16, little-endian), then the state encoded by
//! serde in postcard format.
//! ROMs are not included (only their fingerprint, to warn if they have
//! changed), nor what comes from outside: the PC keyboard and joysticks, and
//! the SID audio settings.

use c64_i18n::tr;
use serde::{Deserialize, Serialize};

use crate::C64;
use crate::cpu::Cpu;
use crate::memory::Memory;

pub const MAGIC: &[u8; 8] = b"KRNLSNAP";
/// To be incremented whenever the saved state changes: only this version is
/// read (decision 0014).
pub const VERSION: u16 = 1;

/// 64-bit FNV-1a fingerprint (enough to recognize a ROM).
fn fingerprint(data: Option<&[u8]>) -> Option<u64> {
    data.map(|d| {
        d.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
            (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3)
        })
    })
}

/// Everything a snapshot holds, in this order; [`State`] reads it back.
#[derive(Serialize)]
struct StateRef<'a> {
    roms: [Option<u64>; 3],
    cpu: &'a Cpu,
    mem: &'a Memory,
    /// Bus hand-over to the VIC-II.
    vic_ba_low: u8,
    /// The 1541 and its disk, with the C64 clock it follows.
    drive: Option<(u64, &'a crate::drive::Drive)>,
    datasette: &'a crate::tape::Datasette,
    /// Bank and lines of the cartridge (its ROM is not saved).
    cartridge: Option<crate::cartridge::CartState>,
    video: crate::VideoStandard,
    /// Delays inside the envelope generators.
    sid_envelopes: [crate::sid::EnvTiming; 3],
    vic_model: crate::VicModel,
    light_pen: crate::vic::LightPen,
    /// See [`crate::sid::Sid::hidden_state`].
    sid_hidden: ([u32; 3], [u32; 2]),
    c128: Option<&'a crate::c128::C128>,
    /// Motor line of the datasette, its delay and fast winding.
    transport: crate::tape::Transport,
    /// TED part of a C16 or Plus/4, with the fingerprints of its KERNAL and
    /// BASIC.
    ted: Option<(&'a crate::memory::TedPart, [Option<u64>; 2])>,
    /// Sprites whose DMA runs without display.
    sprites_hidden: u8,
    /// RAM of a C16, in KB.
    ted_ram: u8,
    acia: crate::acia::Acia,
    /// The 1551 on the parallel cable, with the clocks it follows.
    d1551: Option<((u64, u64), &'a crate::drive::d1551::Drive1551)>,
    /// Is the tape made of half-waves (TAP version 2)?
    tape_half_waves: bool,
}

#[derive(Deserialize)]
struct State {
    roms: [Option<u64>; 3],
    cpu: Cpu,
    mem: Memory,
    vic_ba_low: u8,
    drive: Option<(u64, Box<crate::drive::Drive>)>,
    datasette: crate::tape::Datasette,
    cartridge: Option<crate::cartridge::CartState>,
    video: crate::VideoStandard,
    sid_envelopes: [crate::sid::EnvTiming; 3],
    vic_model: crate::VicModel,
    light_pen: crate::vic::LightPen,
    sid_hidden: ([u32; 3], [u32; 2]),
    c128: Option<Box<crate::c128::C128>>,
    transport: crate::tape::Transport,
    ted: Option<(Box<crate::memory::TedPart>, [Option<u64>; 2])>,
    sprites_hidden: u8,
    ted_ram: u8,
    acia: crate::acia::Acia,
    d1551: Option<((u64, u64), crate::drive::d1551::Drive1551)>,
    tape_half_waves: bool,
}

/// C64 cycle at which a snapshot was taken, read without loading it.
pub fn cycles_of(data: &[u8]) -> Option<u64> {
    let body = data.strip_prefix(MAGIC.as_slice())?;
    let (roms_and_cpu, _): (([Option<u64>; 3], Cpu), _) =
        postcard::take_from_bytes(body.get(2..)?).ok()?;
    Some(roms_and_cpu.1.cycles)
}

impl C64 {
    fn rom_fingerprints(&self) -> [Option<u64>; 3] {
        let r = self.mem.roms();
        [
            fingerprint(r.kernal()),
            fingerprint(r.basic()),
            fingerprint(r.chargen()),
        ]
    }

    /// Fingerprints of the KERNAL (of the standard) and BASIC of a TED
    /// machine.
    fn ted_rom_fingerprints(&self) -> [Option<u64>; 2] {
        self.ted_rom_fingerprints_for(self.timing().standard)
    }

    fn ted_rom_fingerprints_for(&self, standard: crate::VideoStandard) -> [Option<u64>; 2] {
        let r = self.mem.roms();
        let kernal = match standard {
            crate::VideoStandard::Pal => &r.plus4_kernal,
            crate::VideoStandard::Ntsc => &r.plus4_kernal_ntsc,
        };
        [
            fingerprint(kernal.as_deref()),
            fingerprint(r.plus4_basic.as_deref()),
        ]
    }

    /// Complete machine state.
    pub fn save_state(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&VERSION.to_le_bytes());
        let state = StateRef {
            roms: self.rom_fingerprints(),
            cpu: &self.cpu,
            mem: &self.mem,
            vic_ba_low: self.mem.vic.ba_low,
            drive: self.mem.drive_state(),
            datasette: &self.mem.datasette,
            cartridge: self.mem.cartridge().map(|c| c.state()),
            video: self.timing().standard,
            sid_envelopes: self.mem.sid.envelope_timing(),
            vic_model: self.mem.vic.model(),
            light_pen: self.mem.vic.light_pen(),
            sid_hidden: self.mem.sid.hidden_state(),
            c128: self.mem.c128.as_deref(),
            transport: self.mem.datasette.transport(),
            ted: self
                .mem
                .ted
                .as_deref()
                .map(|t| (t, self.ted_rom_fingerprints())),
            sprites_hidden: self.mem.vic.sprites_hidden(),
            ted_ram: self.mem.ted.as_deref().map_or(0, |t| t.ram_kb),
            acia: self.mem.ted.as_deref().map(|t| t.acia).unwrap_or_default(),
            d1551: self.mem.d1551_state(),
            tape_half_waves: self.mem.datasette.tape_half_waves(),
        };
        postcard::to_extend(&state, out).expect("state encoding")
    }

    /// Reloads a state saved by [`C64::save_state`]. The current ROMs,
    /// keyboard and audio settings are kept; the machine takes the video
    /// standard of the snapshot. Returns warnings (ROMs that differ from
    /// those of the snapshot, change of standard).
    pub fn load_state(&mut self, data: &[u8]) -> Result<Vec<String>, String> {
        let body = data
            .strip_prefix(MAGIC.as_slice())
            .ok_or(tr!("not a Kernal Studio snapshot"))?;
        let (version, body) = body.split_at_checked(2).ok_or(tr!("truncated snapshot"))?;
        let version = u16::from_le_bytes([version[0], version[1]]);
        if version != VERSION {
            return Err(tr!(
                "unsupported snapshot version: {version} (expected: {expected})",
                version = version,
                expected = VERSION
            ));
        }
        let mut state: State = postcard::from_bytes(body)
            .map_err(|e| tr!("unreadable snapshot: {error}", error = e))?;
        state.mem.vic.ba_low = state.vic_ba_low;
        let video = state.video;
        // A TED machine runs only with its ROMs: refused before anything
        // changes.
        if state.ted.is_some() {
            let missing = self.mem.roms().missing_ted(video);
            if !missing.is_empty() {
                return Err(tr!(
                    "the snapshot was taken on a C16 or Plus/4, whose ROMs are missing: {roms}",
                    roms = missing.join(", ")
                ));
            }
        }
        let mut warnings = Vec::new();
        // The C64 ROMs do not run on a TED machine: its own are compared.
        let (names, saved, now): (&[&str], Vec<_>, Vec<_>) = match &state.ted {
            Some((_, roms)) => (
                &["KERNAL", "BASIC 3.5"],
                roms.to_vec(),
                self.ted_rom_fingerprints_for(video).to_vec(),
            ),
            None => (
                &["KERNAL", "BASIC", "CHARGEN"],
                state.roms.to_vec(),
                self.rom_fingerprints().to_vec(),
            ),
        };
        for ((name, saved), now) in names.iter().zip(saved).zip(now) {
            if saved != now {
                warnings.push(tr!(
                    "{name} ROM differs from the one in the snapshot",
                    name = name
                ));
            }
        }
        if state.cartridge.is_some() != self.mem.cartridge().is_some() {
            warnings.push(if state.cartridge.is_some() {
                tr!("the snapshot was taken with a cartridge, and none is plugged in").into()
            } else {
                tr!("a cartridge is plugged in, the snapshot was taken without one").into()
            });
        }
        if video != self.timing().standard {
            warnings.push(
                match video {
                    crate::VideoStandard::Pal => {
                        tr!("the machine was switched to PAL, the standard of the snapshot")
                    }
                    crate::VideoStandard::Ntsc => {
                        tr!("the machine was switched to NTSC, the standard of the snapshot")
                    }
                }
                .into(),
            );
        }
        if state.vic_model != self.mem.vic.model() {
            let chip = state.vic_model.chip(video);
            warnings.push(tr!(
                "the VIC-II was changed to {chip}, the model of the snapshot",
                chip = chip
            ));
        }
        if state.drive.is_some() && self.mem.roms().drive().is_none() {
            warnings
                .push(tr!("the snapshot uses a 1541 drive, whose ROM is not configured").into());
        }
        self.cpu = state.cpu;
        let machine = match (&state.ted, &state.c128) {
            (Some((t, _)), _) => t.machine,
            (None, Some(_)) => crate::Machine::C128,
            (None, None) => crate::Machine::C64,
        };
        if machine != self.mem.machine() {
            warnings.push(tr!(
                "the machine was changed to {machine}, the machine of the snapshot",
                machine = machine.name()
            ));
        }
        // Before the memory: it follows the clock of the machine.
        self.mem.c128 = state.c128;
        self.mem.ted = state.ted.map(|(mut part, _)| {
            part.ted.restore_timing(crate::ted::timing(video));
            part.ram_kb = state.ted_ram;
            part.acia = state.acia;
            part
        });
        self.mem.restore_from(state.mem, video);
        self.mem.vic.set_sprites_hidden(state.sprites_hidden);
        self.mem.vic.set_model(state.vic_model);
        self.mem.vic.set_light_pen(state.light_pen);
        self.mem.sid.set_envelope_timing(state.sid_envelopes);
        self.mem.sid.set_hidden_state(state.sid_hidden);
        self.mem.restore_drive(state.drive);
        self.mem.restore_1551(state.d1551);
        let mut datasette = state.datasette;
        datasette.take_clock_of(&self.mem.datasette);
        datasette.set_tape_half_waves(state.tape_half_waves);
        datasette.set_transport(state.transport);
        self.mem.datasette = datasette;
        if let (Some(state), Some(cart)) = (state.cartridge, self.mem.cartridge_mut()) {
            cart.set_state(state);
        }
        Ok(warnings)
    }
}

/// Large arrays (more than 32 elements, which serde does not handle on its
/// own): encoded as a sequence.
pub(crate) mod big_array {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, T: Serialize, const N: usize>(
        a: &[T; N],
        s: S,
    ) -> Result<S::Ok, S::Error> {
        a.as_slice().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
        d: D,
    ) -> Result<[T; N], D::Error> {
        let v = Vec::<T>::deserialize(d)?;
        let len = v.len();
        v.try_into()
            .map_err(|_| D::Error::custom(format!("{len} elements instead of {N}")))
    }
}

/// Boxed byte blocks (RAM).
pub(crate) mod boxed_bytes {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(a: &[u8; N], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(a)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(
        d: D,
    ) -> Result<Box<[u8; N]>, D::Error> {
        let v = Vec::<u8>::deserialize(d)?;
        let len = v.len();
        v.into_boxed_slice()
            .try_into()
            .map_err(|_| D::Error::custom(format!("{len} bytes instead of {N}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small program without ROMs: writes to the VIC, the SID and a CIA
    /// timer, then loops.
    fn machine() -> C64 {
        machine_on(crate::VideoStandard::Pal)
    }

    fn machine_on(standard: crate::VideoStandard) -> C64 {
        let mut c = C64::new();
        c.set_video_standard(standard);
        let prog = [
            0xa9, 0x35, 0x85, 0x01, // lda #$35 ; sta $01 (I/O visible)
            0xa9, 0x1b, 0x8d, 0x11, 0xd0, // lda #$1b ; sta $d011
            0xa9, 0x21, 0x8d, 0x04, 0xd4, // lda #$21 ; sta $d404
            0xa9, 0x10, 0x8d, 0x01, 0xd4, // lda #$10 ; sta $d401
            0xa9, 0x11, 0x8d, 0x0e, 0xdc, // lda #$11 ; sta $dc0e
            0xee, 0x20, 0xd0, // inc $d020
            0x4c, 0x18, 0x10, // jmp $1018
        ];
        c.mem.ram[0x1000..0x1000 + prog.len()].copy_from_slice(&prog);
        c.cpu.pc = 0x1000;
        c
    }

    #[test]
    fn reloaded_machine_runs_identically() {
        let mut a = machine();
        a.run_until(50_000, false, |_| false);
        let snap = a.save_state();
        assert_eq!(super::cycles_of(&snap), Some(a.cpu.cycles));
        assert_eq!(super::cycles_of(b"KRNLSNAP"), None);
        a.run_until(100_000, false, |_| false);

        let mut b = C64::new();
        assert!(b.load_state(&snap).unwrap().is_empty());
        assert_eq!(b.save_state(), snap, "reloaded state is identical");
        b.run_until(100_000, false, |_| false);
        assert_eq!(b.save_state(), a.save_state(), "same execution afterwards");
        assert_eq!(b.mem.vic.frame(), a.mem.vic.frame());
    }

    #[test]
    fn host_settings_are_kept() {
        let mut a = machine();
        a.run_until(10_000, false, |_| false);
        let snap = a.save_state();
        let mut b = C64::new();
        b.mem.sid.set_sample_rate(48_000);
        b.mem.sid.set_scope(true);
        b.load_state(&snap).unwrap();
        assert!(b.mem.sid.scope_enabled());
        b.run_until(20_000, false, |_| false);
        assert!(!b.mem.sid.take_samples().is_empty());
    }

    #[test]
    fn ntsc_machine_is_saved_and_reloaded() {
        use crate::VideoStandard::{Ntsc, Pal};
        let mut a = machine_on(Ntsc);
        a.run_until(50_000, false, |_| false);
        let snap = a.save_state();
        a.run_until(100_000, false, |_| false);

        // Into an NTSC machine: nothing to say.
        let mut b = machine_on(Ntsc);
        assert!(b.load_state(&snap).unwrap().is_empty());
        assert_eq!(b.save_state(), snap);
        // Into a PAL machine: it becomes NTSC, and says so.
        let mut b = C64::new();
        let warnings = b.load_state(&snap).unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("NTSC"));
        assert_eq!(b.timing().standard, Ntsc);
        assert_eq!(b.mem.sid.clock_hz(), crate::Timing::NTSC.clock_hz);
        assert_eq!(b.save_state(), snap, "reloaded state is identical");
        b.run_until(100_000, false, |_| false);
        assert_eq!(b.save_state(), a.save_state(), "same execution afterwards");

        // And back: a PAL snapshot makes it PAL again.
        let pal = machine().save_state();
        assert_eq!(b.load_state(&pal).unwrap().len(), 1);
        assert_eq!(b.timing().standard, Pal);
        assert_eq!(b.mem.vic.frame().len(), 384 * 272);
    }

    /// Two states are equal; otherwise where they differ first.
    fn same(a: &[u8], b: &[u8], what: &str) {
        if a != b {
            let at = a.iter().zip(b).position(|(x, y)| x != y);
            let i = at.unwrap_or(0);
            panic!(
                "{what}: lengths {} and {}, first difference at {at:?}: {:?} / {:?}",
                a.len(),
                b.len(),
                &a[i.saturating_sub(4)..(i + 8).min(a.len())],
                &b[i.saturating_sub(4)..(i + 8).min(b.len())]
            );
        }
    }

    /// A Plus/4 or C16 with made-up ROMs: the KERNAL starts the timers, a
    /// voice and the display, then counts in a loop.
    fn ted_machine(machine: crate::Machine, standard: crate::VideoStandard) -> C64 {
        let mut kernal = vec![0xea; 0x4000];
        let prog = [
            0xa9, 0x10, 0x8d, 0x00, 0xff, // timer 1
            0xa9, 0x00, 0x8d, 0x01, 0xff, //
            0xa9, 0x58, 0x8d, 0x0e, 0xff, // voice 1
            0xa9, 0x18, 0x8d, 0x11, 0xff, //
            0xa9, 0x71, 0x8d, 0x19, 0xff, // border
            0xa9, 0x1b, 0x8d, 0x06, 0xff, // display on
            0xe6, 0x10, 0x4c, 0x1e, 0xc0, // inc $10, jmp
        ];
        kernal[..prog.len()].copy_from_slice(&prog);
        kernal[0x3ffc] = 0x00;
        kernal[0x3ffd] = 0xc0;
        let mut roms = crate::Roms::default();
        roms.set_plus4_kernal(kernal.clone()).unwrap();
        roms.set_plus4_kernal_ntsc(kernal).unwrap();
        roms.set_plus4_basic(vec![0; 0x4000]).unwrap();
        let mut c = C64::new();
        c.set_video_standard(standard);
        c.set_roms(roms);
        c.set_machine(machine).unwrap();
        c
    }

    #[test]
    fn c16_memory_expansion_is_saved() {
        use crate::{Machine, VideoStandard::Pal};
        let mut a = ted_machine(Machine::C16, Pal);
        assert_eq!(a.ram_size(), 16);
        a.set_ted_ram(64);
        assert_eq!(a.ram_size(), 64);
        // Under the ROM: the writes reach the RAM.
        crate::Bus::write(&mut a.mem, 0x8123, 0x55);
        crate::Bus::write(&mut a.mem, 0x4123, 0xaa);
        assert_eq!(a.mem.ram[0x8123], 0x55);
        assert_eq!(a.peek(0x0123), 0, "not mirrored");
        let snap = a.save_state();
        let mut b = ted_machine(Machine::C16, Pal);
        assert!(b.load_state(&snap).unwrap().is_empty());
        assert_eq!(b.ram_size(), 64);
        assert_eq!(b.mem.ram[0x8123], 0x55);
        same(&b.save_state(), &snap, "reloaded state is identical");
        // 16 KB: the RAM shows four times.
        let mut c = ted_machine(Machine::C16, Pal);
        crate::Bus::write(&mut c.mem, 0x4123, 0x77);
        assert_eq!(c.peek(0x0123), 0x77);
        c.set_ted_ram(32);
        assert_eq!(c.ram_size(), 32);
        // A Plus/4 keeps its 64 KB.
        let mut d = ted_machine(Machine::Plus4, Pal);
        d.set_ted_ram(16);
        assert_eq!(d.ram_size(), 64);
    }

    #[test]
    fn ted_machine_is_saved_and_reloaded() {
        use crate::{Machine, VideoStandard::Pal};
        let mut a = ted_machine(Machine::Plus4, Pal);
        a.run_until(150_000, false, |_| false);
        let snap = a.save_state();
        a.run_until(400_000, false, |_| false);

        // Into a Plus/4: identical, and the same run afterwards.
        let mut b = ted_machine(Machine::Plus4, Pal);
        assert!(b.load_state(&snap).unwrap().is_empty());
        same(&b.save_state(), &snap, "reloaded state is identical");
        b.run_until(400_000, false, |_| false);
        same(
            &b.save_state(),
            &a.save_state(),
            "same execution afterwards",
        );
        assert_eq!(b.mem.frame(), a.mem.frame(), "same picture");

        // Into a C64 that has the TED ROMs: it becomes a Plus/4, and says so.
        let mut c = ted_machine(Machine::Plus4, Pal);
        c.set_machine(Machine::C64).unwrap();
        let warnings = c.load_state(&snap).unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(c.mem.machine(), Machine::Plus4);
        c.run_until(400_000, false, |_| false);
        assert_eq!(c.save_state(), a.save_state());

        // A C64 snapshot makes it a C64 again.
        assert_eq!(c.load_state(&machine().save_state()).unwrap().len(), 1);
        assert_eq!(c.mem.machine(), Machine::C64);
    }

    #[test]
    fn ted_sound_goes_on_after_a_load() {
        use crate::{Machine, VideoStandard::Ntsc};
        let mut a = ted_machine(Machine::C16, Ntsc);
        a.run_until(100_000, false, |_| false);
        let snap = a.save_state();
        let mut b = ted_machine(Machine::C16, Ntsc);
        b.mem.sid.set_sample_rate(48_000);
        b.load_state(&snap).unwrap();
        b.run_until(200_000, false, |_| false);
        assert!(
            !b.mem.take_samples().is_empty(),
            "the TED still makes samples"
        );
    }

    #[test]
    fn ted_snapshot_needs_the_ted_roms() {
        let mut a = ted_machine(crate::Machine::Plus4, crate::VideoStandard::Pal);
        a.run_until(10_000, false, |_| false);
        let snap = a.save_state();
        let mut b = machine();
        let before = b.save_state();
        assert!(b.load_state(&snap).unwrap_err().contains("Plus/4 KERNAL"));
        assert_eq!(b.save_state(), before, "nothing changed");
    }

    #[test]
    fn kind_of_tape_is_saved() {
        let tape = |half_waves| crate::tape::Tape {
            pulses: vec![240; 100],
            modified: true,
            half_waves,
        };
        let mut a = ted_machine(crate::Machine::Plus4, crate::VideoStandard::Pal);
        for half_waves in [true, false] {
            a.mem.datasette.insert(Some(tape(half_waves)));
            let tap = a.mem.datasette.tape().unwrap().to_tap();
            let snap = a.save_state();
            a.load_state(&snap).unwrap();
            assert_eq!(a.mem.datasette.tape().unwrap().to_tap(), tap);
        }
    }

    #[test]
    fn refused_c128_leaves_the_machine_as_it_is() {
        let mut a = ted_machine(crate::Machine::Plus4, crate::VideoStandard::Pal);
        a.run_until(10_000, false, |_| false);
        let before = a.save_state();
        assert!(a.set_machine(crate::Machine::C128).is_err());
        assert_eq!(a.mem.machine(), crate::Machine::Plus4);
        assert_eq!(a.save_state(), before);
    }

    #[test]
    fn restore_is_no_nmi_on_a_ted_machine() {
        let mut a = ted_machine(crate::Machine::Plus4, crate::VideoStandard::Pal);
        a.mem.keyboard.set_restore(true);
        assert!(!a.mem.nmi());
        let mut b = machine();
        b.mem.keyboard.set_restore(true);
        assert!(b.mem.nmi());
    }

    #[test]
    fn transport_is_saved() {
        let mut a = machine();
        a.mem.datasette.insert(Some(crate::tape::Tape {
            pulses: vec![1000; 100],
            modified: false,
            half_waves: false,
        }));
        a.mem.datasette.play(false);
        a.mem.port_ddr = 0x2f;
        a.mem.port_data = 0x07; // motor on, then off by the program
        a.run_until(10_000, false, |_| false);
        let delay = a.mem.datasette.transport();
        assert!(delay.countdown > 0, "a change on its way: {delay:?}");
        let mut b = machine();
        assert!(b.load_state(&a.save_state()).unwrap().is_empty());
        assert_eq!(b.mem.datasette.transport(), delay);
    }

    #[test]
    fn sid_test_time_is_saved() {
        let mut a = machine();
        a.mem.sid.write(0x12, 0x88);
        a.run_until(20_000, false, |_| false);
        let mut b = machine();
        assert!(b.load_state(&a.save_state()).unwrap().is_empty());
        assert_eq!(b.mem.sid.hidden_state(), a.mem.sid.hidden_state());
        assert_ne!(b.mem.sid.voices[2].test_cycles, 0);
    }

    #[test]
    fn vic_generation_and_light_pen_are_saved() {
        let mut a = machine();
        a.set_vic_model(crate::VicModel::New);
        a.run_until(10_000, false, |_| false);
        // CIA 1 drives PB4 low: the light pen latch is taken.
        crate::Bus::write(&mut a.mem, 0xdc03, 0x10);
        crate::Bus::write(&mut a.mem, 0xdc01, 0xef);
        let pen = a.mem.vic.light_pen();
        assert!(pen.taken && pen.low);
        let snap = a.save_state();
        let mut b = machine();
        let warnings = b.load_state(&snap).unwrap();
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("8565"));
        assert_eq!(b.mem.vic.model(), crate::VicModel::New);
        assert_eq!(b.mem.vic.light_pen(), pen);
        assert_eq!(b.save_state(), snap);
        b.run_until(100_000, false, |_| false);
        a.run_until(100_000, false, |_| false);
        assert_eq!(b.save_state(), a.save_state(), "same execution afterwards");
    }

    #[test]
    fn cartridge_bank_is_saved() {
        let chips: Vec<_> = (0..4u16)
            .map(|b| (b, 0x8000, vec![b as u8; 0x2000]))
            .collect();
        let crt = crate::cartridge::tests::crt(19, 0, 1, &chips);
        let mut a = machine();
        a.mem
            .set_cartridge(Some(crate::Cartridge::from_crt(&crt).unwrap()));
        a.mem.reset();
        a.mem.port_ddr = 0x2f;
        a.mem.port_data = 0x37;
        crate::Bus::write(&mut a.mem, 0xde00, 2);
        let snap = a.save_state();
        let mut b = machine();
        b.mem
            .set_cartridge(Some(crate::Cartridge::from_crt(&crt).unwrap()));
        assert!(b.load_state(&snap).unwrap().is_empty());
        assert_eq!(b.peek(0x8000), 2);
        // Without the cartridge: a warning, the RAM shows.
        let mut c = machine();
        assert_eq!(c.load_state(&snap).unwrap().len(), 1);
    }

    #[test]
    fn bad_snapshots_are_rejected() {
        let mut c = C64::new();
        let snap = machine().save_state();
        assert!(c.load_state(b"something else").is_err());
        assert!(c.load_state(&snap[..snap.len() / 2]).is_err());
        let mut other = snap.clone();
        other[8..10].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert!(c.load_state(&other).unwrap_err().contains("version"));
        // Nothing changed after a failure.
        assert_eq!(c.save_state(), C64::new().save_state());
    }

    #[test]
    fn different_roms_give_a_warning() {
        let snap = machine().save_state();
        let mut c = C64::new();
        let mut roms = crate::Roms::default();
        roms.set_chargen(vec![0; crate::memory::CHARGEN_SIZE])
            .unwrap();
        c.mem.set_roms(roms);
        let w = c.load_state(&snap).unwrap();
        assert_eq!(w, vec!["CHARGEN ROM differs from the one in the snapshot"]);
    }
}
