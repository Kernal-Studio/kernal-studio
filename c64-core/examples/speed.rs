//! Speed of the emulation core: boots, launches a PRG and runs it for
//! 20 seconds of C64 time, with every frame drawn and as in warp (one frame
//! in 10, no SID sound). Best of three runs, as a multiple of real time.
//!
//! cargo run --release -p c64-core --example speed -- <kernal> <basic> <chargen> <prg>
use c64_core::{C64, Roms, Timing};
const PAL_CLOCK_HZ: u32 = Timing::PAL.clock_hz;
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut roms = Roms::default();
    roms.set_kernal(std::fs::read(&a[1]).unwrap()).unwrap();
    roms.set_basic(std::fs::read(&a[2]).unwrap()).unwrap();
    roms.set_chargen(std::fs::read(&a[3]).unwrap()).unwrap();
    let prg = std::fs::read(&a[4]).unwrap();
    for (label, draw_one_in) in [("all frames", 1), ("warp 1/10", 10)] {
        let mut best = 0.0f64;
        for _ in 0..3 {
            let mut c = C64::with_roms(roms.clone());
            assert!(c.run_until_basic_ready(5 * PAL_CLOCK_HZ as u64));
            c.load_and_launch(&prg).unwrap();
            c.mem.vic.draw_one_in = draw_one_in;
            c.mem.sid.analog_paused = draw_one_in > 1;
            let secs = 20u64;
            let t = Instant::now();
            c.run_for(secs * PAL_CLOCK_HZ as u64);
            best = best.max(secs as f64 / t.elapsed().as_secs_f64());
        }
        println!("{label}: x{best:.2}");
    }
}
