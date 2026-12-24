//! Pictures of a program compared with VICE, frame by frame.
//!
//! ```text
//! cargo run -p c64-tests --bin vice_frames -- <file.prg> [-n FRAMES] [--every K] [--save K] [--ntsc]
//!     [--new-vic] [--sid 6581|8580] [--dump START LENGTH] [--skip K] [--plus4|--c16]
//! cargo run -p c64-tests --bin vice_frames -- boot --plus4|--c16 [-n FRAMES] ...
//! ```
//!
//! Both machines start from the same state (see `vice_trace`) and run at full
//! speed. Below the display of each frame, they are stopped on the same line:
//! the registers and the beam position are compared, and every K frames
//! (`--every`, 1 by default) the pictures and the RAM. Stops at the first
//! difference and writes both pictures and a map of the differences to
//! `target/vice-frames/`. `--save K` also writes our picture every K frames,
//! to see what the program shows. `--ntsc`: both machines are NTSC (VICE
//! `-model ntsc`, a 6567R8). `--new-vic`: a VIC-II 8565 (8562 on NTSC) on
//! both sides. `--sid 8580`: an 8580 SID on both sides (6581 by default).
//! `--dump`: nothing is compared; after the frames, the VICE RAM
//! from START (hex) is printed, LENGTH bytes (decimal), to read what a test
//! program measured. `--skip K`: the first K frames are not compared. A name of `TED_PROGRAMS` (`ted_text`…) builds that test
//! program. `--plus4` or `--c16`: both machines are that TED
//! machine (VICE `xplus4`); `boot` instead of a file runs no program. On a TED
//! machine the registers are only reported, not compared: `xplus4` times a
//! few instructions differently (decision 0022), which moves the loops a
//! little.

use c64_core::{C64, Machine, Timing, VideoStandard};
use c64_tests::trace::{Session, differences, format_regs, our_regs};
use c64_tests::{load_config, workspace_root};

/// Line where the machines are stopped (the visible picture is complete),
/// and a line run to in between, to leave it.
fn stop_lines(t: &Timing, ted: bool) -> [u16; 2] {
    if ted {
        // Our picture is complete after line 311. VICE's starts on line 275:
        // on line 1 its lines 0-274 are those of the same frame as ours.
        return [150, 1];
    }
    match t.standard {
        VideoStandard::Pal => [20, 300],
        // The picture ends on line 11 of the next frame.
        VideoStandard::Ntsc => [150, 20],
    }
}

const PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0xff, 0xff, 0xff],
    [0x81, 0x33, 0x38],
    [0x75, 0xce, 0xc8],
    [0x8e, 0x3c, 0x97],
    [0x56, 0xac, 0x4d],
    [0x2e, 0x2c, 0x9b],
    [0xed, 0xf1, 0x71],
    [0x8e, 0x50, 0x29],
    [0x55, 0x38, 0x00],
    [0xc4, 0x6c, 0x71],
    [0x4a, 0x4a, 0x4a],
    [0x7b, 0x7b, 0x7b],
    [0xa9, 0xff, 0x9f],
    [0x70, 0x6d, 0xeb],
    [0xb2, 0xb2, 0xb2],
];

fn usage() -> ! {
    eprintln!(
        "usage: vice_frames <file.prg> [-n frames] [--every K] [--save K] [--ntsc] [--new-vic] \
         [--sid 6581|8580] [--dump START LENGTH] [--skip K] [--plus4|--c16]"
    );
    std::process::exit(2);
}

fn save(name: &str, rgb: &[u8], t: &Timing) -> Result<(), String> {
    let dir = workspace_root().join("target/vice-frames");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.png"));
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(file, t.frame_width as u32, t.frame_height as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(rgb))
        .map_err(|e| e.to_string())?;
    println!("  {}", path.display());
    Ok(())
}

fn colors(frame: &[u8], ted: bool) -> Vec<u8> {
    frame
        .iter()
        .flat_map(|&i| {
            if ted {
                c64_core::ted::PALETTE[i as usize & 127]
            } else {
                PALETTE[i as usize & 15]
            }
        })
        .collect()
}

fn run_until_line(c64: &mut C64, line: u16) {
    if c64.mem.machine().has_ted() {
        while !c64.cpu.jammed {
            c64.step();
            if c64.mem.beam().0 == line {
                return;
            }
        }
        return;
    }
    while !c64.cpu.jammed {
        c64.step();
        // VICE moves to the next line one cycle earlier than us.
        let vic = &c64.mem.vic;
        let last_cycle = vic.cycle_in_line() == vic.timing().cycles_per_line - 1;
        if vic.raster_line() + last_cycle as u16 == line {
            break;
        }
    }
}

struct Options {
    standard: VideoStandard,
    new_vic: bool,
    sid: c64_core::sid::SidModel,
    dump: Option<(u16, usize)>,
    ted: Option<Machine>,
}

fn run(
    prg: Option<&[u8]>,
    vice: &std::path::Path,
    opts: [u64; 4],
    choice: &Options,
) -> Result<(), String> {
    let [count, every, save_every, skip] = opts;
    let mut s = match choice.ted {
        Some(machine) => Session::start_ted(vice, machine, choice.standard)?,
        None => Session::start_machine(vice, choice.standard, choice.new_vic, choice.sid)?,
    };
    if choice.new_vic {
        s.c64.set_vic_model(c64_core::VicModel::New);
    }
    let ted = choice.ted.is_some();
    let t = s.c64.timing();
    if let Some(prg) = prg {
        s.load_program(prg)?;
    }
    let mut reported = false;
    for n in 1..=count {
        let mut v = s.vice_start;
        for line in stop_lines(t, ted) {
            v = s.vice.run_until_line(line)?;
            run_until_line(&mut s.c64, line);
        }
        let mut o = our_regs(&s.c64);
        // VICE chains the entry into an interrupt with the instruction before.
        if v.pc != o.pc {
            s.c64.step();
            o = our_regs(&s.c64);
        }
        if save_every > 0 && n % save_every == 0 {
            save(&format!("frame-{n:05}"), &colors(s.c64.mem.frame(), ted), t)?;
        }
        if choice.dump.is_some() || n <= skip {
            continue;
        }
        let mut diff = differences(&v, &s.vice_start, &o, &s.our_start, t);
        if ted && !diff.is_empty() {
            if !reported {
                println!("Frame {n}: the registers differ ({})", diff.join(", "));
                println!("  VICE: {}", format_regs(&v, 0));
                println!("  ours: {}", format_regs(&o, 0));
                reported = true;
            }
            diff.clear();
        }
        if !diff.is_empty() {
            println!("Frame {n}: the machines diverge ({})", diff.join(", "));
            println!("  VICE: {}", format_regs(&v, 0));
            println!("  ours: {}", format_regs(&o, 0));
        }
        if diff.is_empty() && n % every != 0 {
            continue;
        }
        let mut theirs = vice_picture(&mut s, t, ted)?;
        let ours = s.c64.mem.frame();
        if ted {
            // The last 4 pixels xplus4 does not send.
            let n = theirs.len();
            theirs[n - 4..].copy_from_slice(&ours[n - 4..]);
            if let Ok(path) = std::env::var("OUR_FRAME_RAW") {
                std::fs::write(path, ours).map_err(|e| e.to_string())?;
            }
        }
        let wrong: Vec<bool> = theirs.iter().zip(ours).map(|(a, b)| a != b).collect();
        let pixels = wrong.iter().filter(|&&d| d).count();
        let ram: Vec<String> = s
            .vice
            .ram(0x0000, 0xffff)?
            .iter()
            .zip(s.c64.mem.ram.iter())
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| format!("${i:04X}: VICE {a:02X}, ours {b:02X}"))
            .collect();
        if pixels == 0 && ram.is_empty() && diff.is_empty() {
            continue;
        }
        println!(
            "Frame {n}: {pixels} pixels and {} RAM bytes differ",
            ram.len()
        );
        for r in ram.iter().take(16) {
            println!("  {r}");
        }
        if let Some(i) = wrong.iter().position(|&d| d) {
            println!(
                "  first pixel: x={}, raster line {}: VICE {}, ours {}",
                i % t.frame_width,
                (i / t.frame_width + t.first_visible_line as usize) % t.lines_per_frame as usize,
                theirs[i],
                ours[i]
            );
        }
        save("vice", &colors(&theirs, ted), t)?;
        save("ours", &colors(ours, ted), t)?;
        let map: Vec<u8> = theirs
            .iter()
            .zip(&wrong)
            .flat_map(|(&c, &d)| {
                if d {
                    [255, 0, 0]
                } else {
                    if ted {
                        c64_core::ted::PALETTE[c as usize & 127].map(|v| v / 3)
                    } else {
                        PALETTE[c as usize & 15].map(|v| v / 3)
                    }
                }
            })
            .collect();
        save("diff", &map, t)?;
        return Err("the machines differ".into());
    }
    if let Some((start, length)) = choice.dump {
        let end = (start as usize + length - 1).min(0xffff) as u16;
        let bytes = s.vice.ram(start, end)?;
        for (i, row) in bytes.chunks(16).enumerate() {
            let hex: Vec<String> = row.iter().map(|b| format!("{b:02X}")).collect();
            println!("${:04X}: {}", start as usize + i * 16, hex.join(" "));
        }
        return Ok(());
    }
    println!("{count} frames: pictures, registers and RAM identical.");
    Ok(())
}

/// VICE's picture, cut as ours: the display area (320 × 200 from line $33,
/// X $18) with the borders of our frame around it.
fn vice_picture(s: &mut Session, t: &Timing, ted: bool) -> Result<Vec<u8>, String> {
    let left = (t.frame_width - 320) / 2;
    if ted {
        let (width, height, pixels) = s.vice.display_whole()?;
        if (width, height) != (t.frame_width, t.frame_height) {
            return Err(format!("VICE picture: {width} × {height}"));
        }
        if let Ok(path) = std::env::var("VICE_FRAME_RAW") {
            std::fs::write(path, &pixels).map_err(|e| e.to_string())?;
        }
        return Ok(pixels);
    }
    // VICE reports the display area one line higher than line $33 on PAL,
    // on it on NTSC (found by comparing the pictures).
    let offset = match t.standard {
        VideoStandard::Pal => 1,
        VideoStandard::Ntsc => 0,
    };
    let top = (0x33 - t.first_visible_line) as usize + offset;
    s.vice.display(left, top, t.frame_width, t.frame_height)
}

fn main() {
    let mut file = None;
    let mut o = Options {
        standard: VideoStandard::Pal,
        new_vic: false,
        sid: c64_core::sid::SidModel::Mos6581,
        dump: None,
        ted: None,
    };
    let mut opts = [500, 1, 0, 0];
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let slot = match a.as_str() {
            "-n" => 0,
            "--every" => 1,
            "--save" => 2,
            "--skip" => 3,
            "--ntsc" => {
                o.standard = VideoStandard::Ntsc;
                continue;
            }
            "--plus4" | "--c16" => {
                o.ted = Some(if a == "--plus4" {
                    Machine::Plus4
                } else {
                    Machine::C16
                });
                continue;
            }
            "--new-vic" => {
                o.new_vic = true;
                continue;
            }
            "--sid" => {
                let Some(model) = args
                    .next()
                    .and_then(|m| c64_core::sid::SidModel::from_key(&m))
                else {
                    usage()
                };
                o.sid = model;
                continue;
            }
            "--dump" => {
                let start = args
                    .next()
                    .and_then(|v| u16::from_str_radix(v.trim_start_matches('$'), 16).ok());
                let length = args.next().and_then(|v| v.parse().ok());
                let (Some(start), Some(length)) = (start, length) else {
                    usage()
                };
                o.dump = Some((start, length));
                continue;
            }
            _ if file.is_none() => {
                file = Some(a);
                continue;
            }
            _ => usage(),
        };
        opts[slot] = args
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| usage());
    }
    let Some(file) = file else { usage() };
    if opts[1] == 0 {
        usage();
    }
    let Some(vice) = load_config().tests.vice else {
        eprintln!("[tests] vice is required in c64.toml.");
        std::process::exit(2);
    };
    let prg = (file != "boot").then(|| {
        let path = if c64_tests::TED_PROGRAMS.contains(&file.as_str()) {
            let Some(ka) = c64_tests::kickass() else {
                std::process::exit(2)
            };
            c64_tests::build_vic_program(&ka, &file)
        } else {
            file.clone().into()
        };
        std::fs::read(&path).unwrap_or_else(|e| {
            eprintln!("{file}: {e}");
            std::process::exit(2)
        })
    });
    if prg.is_none() && o.ted.is_none() {
        usage();
    }
    if let Err(e) = run(prg.as_deref(), &vice, opts, &o) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}
