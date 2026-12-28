//! Commodore 64 emulation core.
//!
//! No direct input/output and no graphics dependency: ROMs and programs are
//! supplied as bytes, and the state is exposed through copyable structures.

pub mod acia;
pub mod bus;
pub mod c128;
pub mod c64;
pub mod cartridge;
pub mod cia;
pub mod cpu;
pub mod drive;
pub mod image;
pub mod keyboard;
pub mod machine;
pub mod memory;
pub mod prg;
pub mod sid;
pub mod snapshot;
pub mod tape;
pub mod ted;
pub mod ted_sound;
pub mod timing;
pub mod vdc;
pub mod vic;
pub mod vsf;

pub use bus::{Bus, FlatRam};
pub use c64::{BASIC_START, C64, Launch};
pub use cartridge::{CartLines, CartType, Cartridge};
pub use cpu::{Access, AccessLog, Cpu, CpuState};
pub use machine::Machine;
pub use memory::{Memory, Region, RomPresence, Roms};
pub use timing::{Timing, VideoStandard};
pub use vic::VicModel;
