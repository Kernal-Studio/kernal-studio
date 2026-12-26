//! KernalKompiler: the built-in 6510 assembler, so that a project can be built without Java or
//! KickAss.
//!
//! Its language is a strict subset of KickAss: every source accepted here is
//! accepted by KickAss unchanged and gives the same bytes. Whatever would
//! not be certain to mean the same thing is refused (see
//! `docs/decisions/0026-kernalkompiler.md`).
//!
//! The first pass reads the sources and gives an address to each statement;
//! the second one computes the operands, once every label is known. As in
//! KickAss, an operand whose value is not known yet in the first pass takes
//! two bytes, even if it ends up in the zero page.

mod encode;
mod expr;
mod lexer;
mod preprocessor;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use c64_debug::Mode;
use c64_i18n::tr;

use crate::{BuildOutput, DebugInfo, Diagnostic, LineRange, Severity, Symbol};
use encode::{Encoding, Modes, instruction};
use expr::{EvalError, Expr, precedence};
use lexer::{Pos, Tok, Token, tokenize};

/// Address of the code that no `*=` places, as in KickAss.
const DEFAULT_PC: usize = 0x2000;
/// Nesting of parentheses and unary operators accepted in an expression.
const MAX_DEPTH: usize = 64;
/// Operators accepted in an expression (each one is a level of recursion).
const MAX_OPERATORS: usize = 1000;
const MEMORY_END: usize = 0x1_0000;

/// Assembles `source` into `out_dir` (`main.asm` → `main.prg`).
pub fn assemble(source: &Path, out_dir: &Path) -> Result<BuildOutput, String> {
    assemble_with(source, out_dir, &[])
}

/// [`assemble`] with preprocessor symbols defined from the start (`PAL` or
/// `NTSC` for a project), like `-define` for KickAss.
pub fn assemble_with(
    source: &Path,
    out_dir: &Path,
    defines: &[String],
) -> Result<BuildOutput, String> {
    let (out_dir, stem) = crate::prepare_output(source, out_dir)?;
    let prg = out_dir.join(stem).with_extension("prg");
    let source = crate::system::canonicalize(source)
        .map_err(|e| tr!("{path}: {error}", path = source.display(), error = e))?;
    let result = assemble_file(&source, defines);
    let success = result.diagnostics.is_empty();
    if success {
        std::fs::write(&prg, &result.prg)
            .map_err(|e| tr!("{path}: {error}", path = prg.display(), error = e))?;
    }
    let mut log = String::from("KernalKompiler\n");
    if !defines.is_empty() {
        log.push_str(&format!("-define {}\n", defines.join(" -define ")));
    }
    for d in &result.diagnostics {
        log.push_str(&format!("{d}\n"));
    }
    for b in result.blocks.iter().filter(|_| success) {
        log.push_str(&format!(
            "${:04X}-${:04X} {}\n",
            b.start,
            b.start + b.bytes.len() - 1,
            b.name
        ));
    }
    Ok(BuildOutput {
        success,
        prg: success.then_some(prg),
        diagnostics: result.diagnostics,
        symbols: result.symbols,
        debug: success.then_some(result.debug),
        packages: Vec::new(),
        log: log.trim_end().to_owned(),
    })
}

/// Assembles a text without writing any file: the program (PRG) and its
/// symbols. `name` only appears in the errors.
pub fn assemble_text(name: &str, text: &str) -> Result<(Vec<u8>, Vec<Symbol>), String> {
    let mut asm = Assembler::default();
    asm.new_block(DEFAULT_PC, String::new(), 0, Pos::default());
    asm.read_source(PathBuf::from(name), text.as_bytes());
    let result = asm.second_pass();
    match result.diagnostics.first() {
        Some(d) => Err(d.to_string()),
        None => Ok((result.prg, result.symbols)),
    }
}

/// Result of the two passes, before any file is written.
struct Assembled {
    prg: Vec<u8>,
    blocks: Vec<Block>,
    symbols: Vec<Symbol>,
    debug: DebugInfo,
    diagnostics: Vec<Diagnostic>,
}

/// Bytes placed by one `*=`.
struct Block {
    name: String,
    start: usize,
    bytes: Vec<u8>,
    file: usize,
    pos: Pos,
}

fn assemble_file(source: &Path, defines: &[String]) -> Assembled {
    let mut asm = Assembler {
        defined: defines.iter().cloned().collect(),
        ..Default::default()
    };
    asm.new_block(DEFAULT_PC, String::new(), 0, Pos::default());
    match std::fs::read(source) {
        Ok(bytes) => asm.read_source(source.to_owned(), &bytes),
        Err(e) => {
            asm.sources.push(source.to_owned());
            asm.error(
                0,
                Pos { line: 1, column: 1 },
                tr!("{path}: {error}", path = source.display(), error = e),
            );
        }
    }
    asm.second_pass()
}

/// Value of a name.
#[derive(Debug, Clone)]
enum Value {
    Known(f64),
    /// Depends on a name defined further on.
    Later(Expr),
    /// Being computed: meeting it again is a cycle.
    Computing,
    /// Definition in error, already reported.
    Bad,
}

#[derive(Debug, Clone)]
struct SymbolDef {
    value: Value,
    is_label: bool,
    /// Rank and address of the statement that defines it.
    seq: usize,
    pc: u16,
    file: usize,
    pos: Pos,
}

/// What a statement puts in memory.
#[derive(Debug)]
enum Code {
    Raw(Vec<u8>),
    Bytes(Vec<(Expr, Pos)>),
    Words(Vec<(Expr, Pos)>),
    Fill(usize, (Expr, Pos)),
    Instruction {
        opcode: u8,
        mode: Mode,
        operand: Option<(Expr, Pos)>,
    },
}

impl Code {
    fn size(&self) -> usize {
        match self {
            Self::Raw(b) => b.len(),
            Self::Bytes(v) => v.len(),
            Self::Words(v) => 2 * v.len(),
            Self::Fill(n, ..) => *n,
            Self::Instruction { mode, .. } => mode.size() as usize,
        }
    }
}

#[derive(Debug)]
struct Statement {
    code: Code,
    block: usize,
    pc: u16,
    seq: usize,
    file: usize,
    line: usize,
}

/// An error and the rank of its statement, to sort them.
type Error = (usize, Diagnostic);
/// Error of the statement being read.
type Fail = (Pos, String);

#[derive(Default)]
struct Assembler {
    sources: Vec<PathBuf>,
    /// Files being read, from the main one to the current one.
    reading: Vec<PathBuf>,
    symbols: HashMap<String, SymbolDef>,
    statements: Vec<Statement>,
    blocks: Vec<Block>,
    pc: usize,
    encoding: Encoding,
    seq: usize,
    errors: Vec<Error>,
    /// Preprocessor symbols defined (`#define`, and those of the build).
    defined: HashSet<String>,
}

impl Assembler {
    fn error(&mut self, file: usize, pos: Pos, message: String) {
        let seq = self.seq;
        self.error_at(seq, file, pos, message);
    }

    fn error_at(&mut self, seq: usize, file: usize, pos: Pos, message: String) {
        self.errors.push((
            seq,
            Diagnostic {
                severity: Severity::Error,
                file: self.sources.get(file).cloned(),
                line: pos.line,
                column: pos.column,
                message,
            },
        ));
    }

    fn new_block(&mut self, start: usize, name: String, file: usize, pos: Pos) {
        self.pc = start;
        self.blocks.push(Block {
            name,
            start,
            bytes: Vec::new(),
            file,
            pos,
        });
    }

    /// First pass on a file, in the place where it is imported.
    fn read_source(&mut self, path: PathBuf, bytes: &[u8]) {
        let file = match self.sources.iter().position(|s| *s == path) {
            Some(i) => i,
            None => {
                self.sources.push(path.clone());
                self.sources.len() - 1
            }
        };
        self.reading.push(path);
        let tokens = tokenize(&String::from_utf8_lossy(bytes));
        Parser {
            asm: self,
            tokens: &tokens,
            i: 0,
            file,
            operators: 0,
            conditions: Vec::new(),
        }
        .read();
        self.reading.pop();
    }

    /// Value of an expression as far as the names are known.
    fn eval_now(&self, e: &Expr) -> Result<f64, EvalError> {
        e.eval(
            self.pc as u16,
            &mut |name, _| match self.symbols.get(name).map(|s| &s.value) {
                Some(Value::Known(v)) => Ok(*v),
                Some(Value::Bad) => Err(EvalError::Reported),
                _ => Err(EvalError::Unresolved),
            },
        )
    }

    /// Final value of a name used by the statement of rank `seq`.
    fn resolve(&mut self, name: &str, pos: Pos, seq: usize) -> Result<f64, EvalError> {
        let Some(def) = self.symbols.get_mut(name) else {
            return Err(EvalError::At(
                pos,
                if name.eq_ignore_ascii_case("a") {
                    tr!(
                        "Unknown symbol '{name}': for the accumulator, write the instruction alone",
                        name = name
                    )
                } else {
                    tr!("Unknown symbol '{name}'", name = name)
                },
            ));
        };
        if !def.is_label && def.seq >= seq {
            return Err(EvalError::At(
                pos,
                tr!(
                    "The constant '{name}' is used before its definition",
                    name = name
                ),
            ));
        }
        let expr = match &def.value {
            Value::Known(v) => return Ok(*v),
            Value::Bad => return Err(EvalError::Reported),
            Value::Computing => {
                return Err(EvalError::At(
                    pos,
                    tr!("'{name}' is defined from itself", name = name),
                ));
            }
            Value::Later(e) => e.clone(),
        };
        def.value = Value::Computing;
        let (def_seq, pc, file, at, is_label) = (def.seq, def.pc, def.file, def.pos, def.is_label);
        let value = expr
            .eval(pc, &mut |n, p| self.resolve(n, p, def_seq))
            .and_then(|v| check_label(v, is_label, at));
        let (stored, result) = match value {
            Ok(v) => (Value::Known(v), Ok(v)),
            Err(e) => {
                // Reported at the definition, not at each use.
                if let EvalError::At(p, message) = e {
                    self.error_at(def_seq, file, p, message);
                }
                (Value::Bad, Err(EvalError::Reported))
            }
        };
        if let Some(def) = self.symbols.get_mut(name) {
            def.value = stored;
        }
        result
    }

    fn second_pass(mut self) -> Assembled {
        // Names that no statement uses are checked too.
        let mut names: Vec<(usize, String)> = self
            .symbols
            .iter()
            .map(|(n, s)| (s.seq, n.clone()))
            .collect();
        names.sort();
        for (_, name) in &names {
            let _ = self.resolve(name, Pos::default(), usize::MAX);
        }
        // A statement in error has no size: the distances are not reliable.
        let sizes_known = self.errors.is_empty();

        let mut debug = DebugInfo::default();
        for st in std::mem::take(&mut self.statements) {
            let bytes = self.bytes_of(&st, sizes_known);
            if let Some(last) = bytes.len().checked_sub(1) {
                debug.ranges.push(LineRange {
                    start: st.pc,
                    end: st.pc + last as u16,
                    file: st.file,
                    line: st.line,
                });
            }
            self.blocks[st.block].bytes.extend(bytes);
        }
        self.blocks.retain(|b| !b.bytes.is_empty());
        self.blocks.sort_by_key(|b| b.start);
        for i in 1..self.blocks.len() {
            let (a, b) = (&self.blocks[i - 1], &self.blocks[i]);
            let end = a.start + a.bytes.len();
            if b.start < end && sizes_known {
                let message = tr!(
                    "The code placed at {start} overlaps the block {first} to {last}",
                    start = hex(b.start),
                    first = hex(a.start),
                    last = hex(end - 1)
                );
                let (file, pos) = if b.pos.line > 0 {
                    (b.file, b.pos)
                } else {
                    (a.file, a.pos)
                };
                self.error_at(usize::MAX, file, pos, message);
            }
        }
        if self.blocks.is_empty() && self.errors.is_empty() {
            self.error(
                0,
                Pos { line: 1, column: 1 },
                tr!("The program is empty: no instruction or data").into(),
            );
        }
        self.errors.sort_by_key(|(seq, _)| *seq);
        let diagnostics: Vec<Diagnostic> = self.errors.into_iter().map(|(_, d)| d).collect();

        let mut prg = Vec::new();
        if let (Some(first), true) = (self.blocks.first(), diagnostics.is_empty()) {
            let start = first.start;
            prg.extend((start as u16).to_le_bytes());
            for b in &self.blocks {
                // The holes between the blocks are filled with zeros.
                prg.resize(2 + b.start - start, 0);
                prg.extend(&b.bytes);
            }
        }
        let symbols = names
            .into_iter()
            .filter_map(|(_, name)| {
                let def = &self.symbols[&name];
                let Value::Known(v) = def.value else {
                    return None;
                };
                Some(Symbol {
                    value: v as i64,
                    is_label: def.is_label,
                    name,
                })
            })
            .collect();
        debug.sources = self.sources;
        Assembled {
            prg,
            blocks: self.blocks,
            symbols,
            debug,
            diagnostics,
        }
    }

    /// Final value of an expression of `st`; an error is recorded.
    fn final_value(&mut self, st: &Statement, e: &Expr) -> Option<i64> {
        match e.eval(st.pc, &mut |n, p| self.resolve(n, p, st.seq)) {
            Ok(v) => Some(v as i64),
            Err(EvalError::At(pos, message)) => {
                self.error_at(st.seq, st.file, pos, message);
                None
            }
            Err(_) => None,
        }
    }

    /// Same, between `min` and `max`; 0 if there is an error.
    fn value_in(&mut self, st: &Statement, (e, pos): &(Expr, Pos), min: i64, max: i64) -> i64 {
        match self.final_value(st, e) {
            Some(v) if (min..=max).contains(&v) => v,
            Some(v) => {
                let message = tr!(
                    "Value out of range: {value} ({min} to {max} expected)",
                    value = v,
                    min = min,
                    max = max
                );
                self.error_at(st.seq, st.file, *pos, message);
                0
            }
            None => 0,
        }
    }

    /// Bytes of a statement; zeros in place of the values in error.
    fn bytes_of(&mut self, st: &Statement, sizes_known: bool) -> Vec<u8> {
        match &st.code {
            Code::Raw(b) => b.clone(),
            Code::Bytes(list) => list
                .iter()
                .map(|v| self.value_in(st, v, -128, 255) as u8)
                .collect(),
            Code::Words(list) => list
                .iter()
                .flat_map(|v| (self.value_in(st, v, -32768, 65535) as u16).to_le_bytes())
                .collect(),
            Code::Fill(n, v) => vec![self.value_in(st, v, -128, 255) as u8; *n],
            Code::Instruction {
                opcode,
                operand: None,
                ..
            } => vec![*opcode],
            Code::Instruction {
                opcode,
                mode,
                operand: Some(v),
            } => {
                let mut out = vec![*opcode];
                match mode {
                    Mode::Imm => out.push(self.value_in(st, v, -128, 255) as u8),
                    Mode::Rel => out.push(self.branch(st, v, sizes_known)),
                    _ if mode.size() == 2 => out.push(self.value_in(st, v, 0, 255) as u8),
                    _ => out.extend((self.value_in(st, v, 0, 65535) as u16).to_le_bytes()),
                }
                out
            }
        }
    }

    /// Offset of a branch.
    fn branch(&mut self, st: &Statement, (e, pos): &(Expr, Pos), sizes_known: bool) -> u8 {
        let Some(target) = self.final_value(st, e) else {
            return 0;
        };
        let offset = target - (i64::from(st.pc) + 2);
        if !(-128..=127).contains(&offset) && sizes_known {
            let message = tr!(
                "Branch too far: {offset} bytes (-128 to 127); use jmp",
                offset = offset
            );
            self.error_at(st.seq, st.file, *pos, message);
        }
        offset as u8
    }
}

fn hex(addr: usize) -> String {
    format!("${addr:04X}")
}

/// A `.label` is an address: KickAss refuses fractions.
fn check_label(v: f64, is_label: bool, pos: Pos) -> Result<f64, EvalError> {
    if is_label && (v.fract() != 0.0 || !(0.0..65536.0).contains(&v)) {
        return Err(EvalError::At(
            pos,
            tr!("The value of a label is an integer from 0 to 65535; use .const").into(),
        ));
    }
    Ok(v)
}

/// Directives of the assembler, without their dot.
pub const DIRECTIVES: &[&str] = &[
    "align", "byte", "const", "encoding", "fill", "import", "label", "text", "word",
];

/// Words that KickAss does not accept as names.
const RESERVED: &[&str] = &["true", "false", "null"];

struct Parser<'a> {
    asm: &'a mut Assembler,
    tokens: &'a [Token],
    i: usize,
    file: usize,
    /// Operators of the expression being read.
    operators: usize,
    /// `#if`s of this file not closed yet.
    conditions: Vec<preprocessor::Condition>,
}

impl Parser<'_> {
    fn tok(&self) -> &Tok {
        &self.tokens[self.i].tok
    }

    fn next_tok(&self) -> Option<&Token> {
        self.tokens.get(self.i + 1)
    }

    fn pos(&self) -> Pos {
        self.tokens[self.i].pos
    }

    fn is(&self, p: &str) -> bool {
        matches!(self.tok(), Tok::Punct(q) if *q == p)
    }

    fn eat(&mut self, p: &str) -> bool {
        let found = self.is(p);
        self.i += usize::from(found);
        found
    }

    fn at_end(&self) -> bool {
        matches!(self.tok(), Tok::Newline | Tok::End) || self.is(";")
    }

    fn fail<T>(&self, message: String) -> Result<T, Fail> {
        Err((self.pos(), message))
    }

    /// Error for a token that has no place here.
    fn unexpected<T>(&self) -> Result<T, Fail> {
        let text = match self.tok() {
            Tok::Bad(message) | Tok::Unclosed(message) => return self.fail(message.clone()),
            Tok::Newline | Tok::End => {
                return self.fail(tr!("Incomplete line: a value is missing").into());
            }
            Tok::Punct(";") => {
                return self.fail(tr!("Incomplete instruction before ';'").into());
            }
            Tok::Punct(p @ ("{" | "}" | "!" | "@")) => return self.unsupported(p),
            Tok::Punct(p) => (*p).to_owned(),
            Tok::Ident(s) => s.clone(),
            Tok::Directive(s) => format!(".{s}"),
            Tok::Number(n) => n.to_string(),
            Tok::Char(c) => format!("'{c}'"),
            Tok::Str(s) => format!("\"{s}\""),
        };
        self.fail(tr!("Unexpected '{token}'", token = text))
    }

    fn unsupported<T>(&self, what: &str) -> Result<T, Fail> {
        self.fail(tr!(
            "'{what}' is not supported by KernalKompiler. KickAss can be selected in the \
             project settings.",
            what = what
        ))
    }

    fn expect_end(&self) -> Result<(), Fail> {
        if self.at_end() {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    /// The operand is separated from the instruction or directive: KickAss
    /// reads `lda(` as the call of a macro.
    fn expect_blank(&self) -> Result<(), Fail> {
        if self.tokens[self.i].glued && !self.at_end() {
            return self.fail(tr!("A space is missing before the operand").into());
        }
        Ok(())
    }

    /// Reads every statement of the file.
    fn read(mut self) {
        let mut after_semicolon = false;
        loop {
            match self.tok() {
                Tok::End => {
                    self.close_conditions();
                    return;
                }
                Tok::Newline => {
                    self.i += 1;
                    after_semicolon = false;
                    continue;
                }
                Tok::Punct(";") => {
                    self.i += 1;
                    after_semicolon = true;
                    continue;
                }
                _ => {}
            }
            self.asm.seq += 1;
            if let Err((pos, mut message)) = self.statement() {
                if after_semicolon {
                    message = tr!(
                        "{message} (a comment starts with //, ';' separates two instructions)",
                        message = message
                    );
                }
                self.asm.error(self.file, pos, message);
                // The rest of the line is not reliable.
                while !matches!(self.tok(), Tok::Newline | Tok::End) {
                    self.i += 1;
                }
            }
        }
    }

    fn statement(&mut self) -> Result<(), Fail> {
        while let Tok::Ident(name) = self.tok()
            && let Some(next) = self.next_tok()
            && next.tok == Tok::Punct(":")
            && next.glued
        {
            let (name, pos) = (name.clone(), self.pos());
            let pc = self.asm.pc as f64;
            self.define(&name, pos, true, Ok(pc), None)?;
            self.i += 2;
        }
        if self.at_end() {
            return Ok(());
        }
        let token = &self.tokens[self.i];
        let line = token.pos.line;
        match &token.tok {
            Tok::Ident(name) => {
                let name = name.clone();
                let code = self.instruction(&name)?;
                self.expect_end()?;
                self.put(code, line)
            }
            Tok::Directive(name) => {
                let name = name.clone();
                self.directive(&name, line)
            }
            Tok::Punct("*") => {
                self.i += 1;
                self.origin()
            }
            Tok::Punct("#") => self.preprocessor(),
            _ => self.unexpected(),
        }
    }

    /// Adds the code of a statement at the current address.
    fn put(&mut self, code: Code, line: usize) -> Result<(), Fail> {
        let size = code.size();
        if self.asm.pc + size > MEMORY_END {
            return self.fail(tr!("The program goes beyond $FFFF").into());
        }
        if size > 0 {
            self.asm.statements.push(Statement {
                code,
                block: self.asm.blocks.len() - 1,
                pc: self.asm.pc as u16,
                seq: self.asm.seq,
                file: self.file,
                line,
            });
            self.asm.pc += size;
        }
        Ok(())
    }

    /// Records a name; `expr` is kept if its value is not known yet.
    fn define(
        &mut self,
        name: &str,
        pos: Pos,
        is_label: bool,
        value: Result<f64, EvalError>,
        expr: Option<Expr>,
    ) -> Result<(), Fail> {
        if RESERVED.contains(&name) {
            return Err((pos, tr!("'{name}' is a reserved word", name = name)));
        }
        if let Some(old) = self.asm.symbols.get(name) {
            let file = self.asm.sources[old.file].file_name().unwrap_or_default();
            return Err((
                pos,
                tr!(
                    "'{name}' is already defined ({file}, line {line})",
                    name = name,
                    file = file.to_string_lossy(),
                    line = old.pos.line
                ),
            ));
        }
        let value = value.and_then(|v| check_label(v, is_label && expr.is_some(), pos));
        let (stored, failed) = match (value, expr) {
            (Ok(v), _) => (Value::Known(v), None),
            (Err(EvalError::Unresolved), Some(e)) => (Value::Later(e), None),
            (Err(EvalError::At(p, message)), _) => (Value::Bad, Some((p, message))),
            (Err(_), _) => (Value::Bad, None),
        };
        self.asm.symbols.insert(
            name.to_owned(),
            SymbolDef {
                value: stored,
                is_label,
                seq: self.asm.seq,
                pc: self.asm.pc as u16,
                file: self.file,
                pos,
            },
        );
        failed.map_or(Ok(()), Err)
    }

    /// `*= address ["name"]`, after the `*`.
    fn origin(&mut self) -> Result<(), Fail> {
        if !self.eat("=") {
            return self.unexpected();
        }
        let pos = self.pos();
        let e = self.expression()?;
        let start = self.size_now(&e, pos, MEMORY_END as i64 - 1)?;
        let mut name = String::new();
        if let Tok::Str(s) = self.tok() {
            name = s.clone();
            self.i += 1;
        }
        self.expect_end()?;
        self.asm.new_block(start, name, self.file, pos);
        Ok(())
    }

    /// Value that the addresses depend on: needed in the first pass.
    fn size_now(&self, e: &Expr, pos: Pos, max: i64) -> Result<usize, Fail> {
        match self.asm.eval_now(e) {
            Ok(v) if v >= 0.0 && v as i64 <= max => Ok(v as usize),
            Ok(v) => Err((
                pos,
                tr!(
                    "Value out of range: {value} ({min} to {max} expected)",
                    value = v as i64,
                    min = 0,
                    max = max
                ),
            )),
            Err(EvalError::At(p, message)) => Err((p, message)),
            Err(_) => Err((
                pos,
                tr!("This value must only use names defined above").into(),
            )),
        }
    }

    fn string(&mut self) -> Result<(String, Pos), Fail> {
        let pos = self.pos();
        let Tok::Str(s) = self.tok() else {
            return match self.tok() {
                Tok::Bad(_) | Tok::Unclosed(_) => self.unexpected(),
                _ => self.fail(tr!("Text between quotes expected").into()),
            };
        };
        let s = s.clone();
        self.i += 1;
        Ok((s, pos))
    }

    fn resolve_path(&self, name: &str) -> PathBuf {
        // Relative to the file that imports, as in KickAss.
        let dir = self.asm.sources[self.file].parent();
        dir.unwrap_or(Path::new(".")).join(name)
    }

    fn import_source(&mut self) -> Result<(), Fail> {
        let (name, pos) = self.string()?;
        if !matches!(self.tok(), Tok::Newline | Tok::End) {
            return self.fail(tr!("#import must be alone on its line").into());
        }
        let path = self.resolve_path(&name);
        let read =
            crate::system::canonicalize(&path).and_then(|p| std::fs::read(&p).map(|b| (p, b)));
        let (path, bytes) = match read {
            Ok(r) => r,
            Err(e) => return Err((pos, tr!("{path}: {error}", path = name, error = e))),
        };
        if self.asm.reading.contains(&path) {
            return Err((pos, tr!("{file} imports itself", file = name)));
        }
        self.asm.read_source(path, &bytes);
        Ok(())
    }

    fn directive(&mut self, name: &str, line: usize) -> Result<(), Fail> {
        if DIRECTIVES.contains(&name) && self.next_tok().is_some_and(|t| t.glued) {
            self.i += 1;
            self.expect_blank()?;
            self.i -= 1;
        }
        match name {
            "byte" | "word" => {
                self.i += 1;
                let mut list = Vec::new();
                loop {
                    let pos = self.pos();
                    list.push((self.expression()?, pos));
                    if !self.eat(",") {
                        break;
                    }
                }
                self.expect_end()?;
                let code = if name == "byte" {
                    Code::Bytes(list)
                } else {
                    Code::Words(list)
                };
                self.put(code, line)
            }
            "text" => {
                self.i += 1;
                let (text, pos) = self.string()?;
                self.expect_end()?;
                let bytes = text
                    .chars()
                    .enumerate()
                    .map(|(i, c)| {
                        self.encode(
                            c,
                            Pos {
                                column: pos.column + 1 + i,
                                ..pos
                            },
                        )
                    })
                    .collect::<Result<_, _>>()?;
                self.put(Code::Raw(bytes), line)
            }
            "fill" => {
                self.i += 1;
                let pos = self.pos();
                let count = self.expression()?;
                let count = self.size_now(&count, pos, MEMORY_END as i64)?;
                if !self.eat(",") {
                    return self.unexpected();
                }
                let pos = self.pos();
                let value = self.expression()?;
                self.expect_end()?;
                if let Some(pos) = value.find("i") {
                    // In KickAss, `i` is the rank of the byte here.
                    return Err((
                        pos,
                        tr!("'i' cannot be used in .fill with KernalKompiler").into(),
                    ));
                }
                self.put(Code::Fill(count, (value, pos)), line)
            }
            "align" => {
                self.i += 1;
                let pos = self.pos();
                let e = self.expression()?;
                self.expect_end()?;
                let size = self.size_now(&e, pos, MEMORY_END as i64)?;
                if size == 0 {
                    return Err((pos, tr!("The alignment must be at least 1").into()));
                }
                let padding = self.asm.pc.next_multiple_of(size) - self.asm.pc;
                self.put(Code::Raw(vec![0; padding]), line)
            }
            "const" | "label" => {
                self.i += 1;
                let Tok::Ident(symbol) = self.tok() else {
                    return self.unexpected();
                };
                let (symbol, pos) = (symbol.clone(), self.pos());
                self.i += 1;
                let is_label = name == "label";
                let value = if self.eat("=") {
                    self.expression().and_then(|e| {
                        self.expect_end()?;
                        Ok(e)
                    })
                } else {
                    self.unexpected()
                };
                match value {
                    Ok(e) => {
                        let v = self.asm.eval_now(&e);
                        self.define(&symbol, pos, is_label, v, Some(e))
                    }
                    Err(fail) => {
                        // Known but in error: its uses are not reported.
                        let _ = self.define(&symbol, pos, is_label, Err(EvalError::Reported), None);
                        Err(fail)
                    }
                }
            }
            "encoding" => {
                self.i += 1;
                let (name, pos) = self.string()?;
                self.expect_end()?;
                self.asm.encoding = Encoding::from_name(&name)
                    .ok_or_else(|| (pos, tr!("Unknown encoding: {name}", name = name)))?;
                Ok(())
            }
            "import" => {
                match self.next_tok().map(|t| &t.tok) {
                    Some(Tok::Ident(kind)) if kind == "binary" => {}
                    _ => return self.unsupported(".import"),
                }
                self.i += 2;
                let (name, pos) = self.string()?;
                self.expect_end()?;
                let bytes = std::fs::read(self.resolve_path(&name))
                    .map_err(|e| (pos, tr!("{path}: {error}", path = name, error = e)))?;
                self.put(Code::Raw(bytes), line)
            }
            _ => self.unsupported(&format!(".{name}")),
        }
    }

    fn encode(&self, c: char, pos: Pos) -> Result<u8, Fail> {
        self.asm.encoding.encode(c).ok_or_else(|| {
            (
                pos,
                tr!(
                    "The character '{character}' does not exist on the C64",
                    character = c
                ),
            )
        })
    }

    fn instruction(&mut self, name: &str) -> Result<Code, Fail> {
        let Some(modes) = instruction(name) else {
            let lower = name.to_ascii_lowercase();
            return self.fail(if instruction(&lower).is_some() {
                tr!(
                    "Instructions are written in lower case: {name}",
                    name = lower
                )
            } else if self.next_tok().is_some_and(|t| t.tok == Tok::Punct("=")) {
                tr!("To define a name, write .const {name} = …", name = name)
            } else {
                tr!("Unknown instruction '{name}'", name = name)
            });
        };
        let at = self.pos();
        self.i += 1;
        if let (Tok::Directive(ext), true) = (self.tok(), self.tokens[self.i].glued) {
            return self.unsupported(&format!("{name}.{ext}"));
        }
        let pick = |list: &[Mode]| list.iter().find_map(|m| Some((*m, *modes.get(m)?)));
        if self.at_end() {
            return match pick(&[Mode::Imp, Mode::Acc]) {
                Some((mode, opcode)) => Ok(Code::Instruction {
                    opcode,
                    mode,
                    operand: None,
                }),
                None => Err((at, tr!("'{name}' needs an operand", name = name))),
            };
        }
        self.expect_blank()?;
        let pos = self.pos();
        let (shape, e, value_pos) = self.operand()?;
        let (mode, opcode) = self.choose_mode(name, modes, shape, &e, pos)?;
        Ok(Code::Instruction {
            opcode,
            mode,
            operand: Some((e, value_pos)),
        })
    }

    /// Mode written (an address is taken as absolute), operand and its place.
    fn operand(&mut self) -> Result<(Mode, Expr, Pos), Fail> {
        if self.eat("#") {
            let pos = self.pos();
            return Ok((Mode::Imm, self.expression()?, pos));
        }
        if self.is("(") {
            let start = self.i;
            self.i += 1;
            let pos = self.pos();
            let e = self.expression()?;
            if self.eat(",") {
                if self.register() != Some('x') || !self.eat(")") {
                    return self.unexpected();
                }
                return Ok((Mode::Izx, e, pos));
            }
            if self.eat(")") {
                if self.at_end() {
                    return Ok((Mode::Ind, e, pos));
                }
                if self.eat(",") && self.register() == Some('y') {
                    return Ok((Mode::Izy, e, pos));
                }
            }
            // `(2+3)*4` or `(5),x`: parentheses of an expression.
            self.i = start;
        }
        let pos = self.pos();
        let e = self.expression()?;
        if !self.eat(",") {
            return Ok((Mode::Abs, e, pos));
        }
        match self.register() {
            Some('x') => Ok((Mode::Abx, e, pos)),
            Some(_) => Ok((Mode::Aby, e, pos)),
            None => self.unexpected(),
        }
    }

    /// `x` or `y`, in lower case.
    fn register(&mut self) -> Option<char> {
        let Tok::Ident(s) = self.tok() else {
            return None;
        };
        let r = match s.as_str() {
            "x" | "X" => 'x',
            "y" | "Y" => 'y',
            _ => return None,
        };
        self.i += 1;
        Some(r)
    }

    fn choose_mode(
        &self,
        name: &str,
        modes: &Modes,
        shape: Mode,
        e: &Expr,
        pos: Pos,
    ) -> Result<(Mode, u8), Fail> {
        let get = |m: Mode| modes.get(&m).map(|op| (m, *op));
        if shape == Mode::Abs
            && let Some(rel) = get(Mode::Rel)
        {
            return Ok(rel);
        }
        let zero_page = match shape {
            Mode::Abs => get(Mode::Zp),
            Mode::Abx => get(Mode::Zpx),
            Mode::Aby => get(Mode::Zpy),
            _ => None,
        };
        if modes.keys().all(|m| *m == Mode::Imp) {
            return Err((pos, tr!("'{name}' takes no operand", name = name)));
        }
        let value = self.asm.eval_now(e);
        match (zero_page, get(shape)) {
            (Some(zp), _) if value.as_ref().is_ok_and(|v| *v < 256.0) => Ok(zp),
            (_, Some(mode)) => Ok(mode),
            (Some(_), None) => Err((
                pos,
                if value.is_ok() {
                    tr!(
                        "'{name}' only accepts a zero page address here ($00 to $FF)",
                        name = name
                    )
                } else {
                    tr!(
                        "'{name}' only accepts a zero page address here, defined above",
                        name = name
                    )
                },
            )),
            (None, None) => Err((
                pos,
                tr!(
                    "'{name}' does not have this addressing mode: {mode}",
                    name = name,
                    mode = shape.name()
                ),
            )),
        }
    }

    fn expression(&mut self) -> Result<Expr, Fail> {
        self.operators = 0;
        self.binary(1, 0)
    }

    fn binary(&mut self, min: u8, depth: usize) -> Result<Expr, Fail> {
        let mut left = self.unary(depth)?;
        while let Tok::Punct(op) = *self.tok()
            && let Some(p) = precedence(op)
            && p >= min
        {
            let pos = self.pos();
            self.operators += 1;
            if self.operators > MAX_OPERATORS {
                return self.fail(tr!("Expression too complex").into());
            }
            self.i += 1;
            let right = self.binary(p + 1, depth + 1)?;
            left = Expr::Binary(op, Box::new(left), Box::new(right), pos);
        }
        Ok(left)
    }

    fn unary(&mut self, depth: usize) -> Result<Expr, Fail> {
        if depth > MAX_DEPTH {
            return self.fail(tr!("Expression too complex").into());
        }
        let token = &self.tokens[self.i];
        let e = match &token.tok {
            Tok::Number(n) => Expr::Number(*n),
            Tok::Char(c) => Expr::Number(f64::from(self.encode(*c, token.pos)?)),
            Tok::Ident(s) if !RESERVED.contains(&s.as_str()) => Expr::Symbol(s.clone(), token.pos),
            Tok::Punct("*") => Expr::Pc,
            Tok::Punct("-") => {
                self.i += 1;
                return Ok(Expr::Neg(Box::new(self.unary(depth + 1)?)));
            }
            // They apply to the whole expression on their right.
            Tok::Punct("<") => {
                self.i += 1;
                return Ok(Expr::Low(Box::new(self.binary(1, depth + 1)?)));
            }
            Tok::Punct(">") => {
                self.i += 1;
                return Ok(Expr::High(Box::new(self.binary(1, depth + 1)?)));
            }
            Tok::Punct(open @ ("(" | "[")) => {
                let close = if *open == "(" { ")" } else { "]" };
                self.i += 1;
                let e = self.binary(1, depth + 1)?;
                if !self.eat(close) {
                    return self.unexpected();
                }
                return Ok(e);
            }
            _ => return self.unexpected(),
        };
        self.i += 1;
        Ok(e)
    }
}

#[cfg(test)]
mod tests;
