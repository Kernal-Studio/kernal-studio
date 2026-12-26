//! Documentation of the IDE, without graphics dependencies:
//!
//! - [`pack`]: the `.ksdoc` documentation packs (prose, memory map,
//!   keywords, instruction set), built once and read at startup;
//! - [`memory`], [`keywords`], [`instructions`]: structured parts of a
//!   pack, used by the debugger and the editor;
//! - [`authored`]: build a pack from Markdown and TOML sources;
//! - [`decompile`]: turn packs back into these sources, to correct them;
//! - [`hugo`]: turn packs into pages of a static site made with Hugo;
//! - [`catalog`]: the packs found on the computer;
//! - [`listing`]: `index.toml`, the list of the packs published in a folder,
//!   and the version numbers of the packs;
//! - [`generated`]: pages shown for the memory maps, keywords and
//!   instructions;
//! - [`model`]: a manual is a list of sections (title, anchor, level) made
//!   of blocks (paragraphs, code, tables, lists);
//! - [`search`]: search in the manuals.
//!
//! Every manual is a pack: the IDE has no documentation of its own
//! (decision 0048).
//!
//! Nothing here reads the original documents (PDF, HTML…): converting one
//! into sources is the work of the `convert-documentation` skill
//! (`.claude/skills/`, decision 0048).

pub mod authored;
pub mod catalog;
pub mod decompile;
pub mod generated;
pub mod hugo;
pub mod instructions;
pub mod keywords;
pub mod links;
pub mod listing;
pub mod memory;
pub mod model;
pub mod pack;
pub mod search;

pub use model::{Block, Code, Inline, Manual, Section, Style, Target};
