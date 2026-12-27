//! Debugging tools without a graphical user interface.

pub mod disasm;
pub mod expr;
pub mod screen;
pub mod symbols;
pub mod watch;

pub use disasm::{Instruction, Mode, disassemble, opcode_info};
pub use expr::{Expr, Registers};
pub use screen::{PALETTE, from_simple_palette, petscii_to_screen_code, screen_code_to_char};
pub use symbols::SymbolTable;
pub use watch::{WatchValue, eval_watch};
