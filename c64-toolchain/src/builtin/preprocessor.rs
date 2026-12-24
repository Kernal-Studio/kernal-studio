//! Preprocessor of KernalKompiler: `#define`, `#undef`, `#if`, `#elif`,
//! `#else` and `#endif`, with the meaning they have in KickAss (decision
//! 0026). A symbol is defined or not; a condition combines symbols with
//! `!`, `&&` (before `||`), `||` and parentheses. The build defines `PAL` or
//! `NTSC`, like `-define` on the KickAss command line.
//!
//! As in KickAss, the part of the source that a condition leaves out is
//! still split into tokens (an unclosed text or comment is an error), and
//! its preprocessor directives must be known ones. Stricter than KickAss:
//! an `#if` ends in its own file, a condition is never empty, and `==` and
//! `!=` are refused.

use c64_i18n::tr;

use super::lexer::{Pos, Tok};
use super::{Fail, MAX_DEPTH, Parser, RESERVED};

/// An `#if` whose `#endif` has not come yet.
pub(super) struct Condition {
    pos: Pos,
    /// One of its branches was assembled (or the condition was in error):
    /// the others are left out.
    taken: bool,
    /// `#else` was met.
    in_else: bool,
}

/// Directives that a left-out part may hold without effect.
const OTHERS: &[&str] = &["define", "undef", "import", "importif", "importonce"];

impl Parser<'_> {
    /// A line starting with `#`: `self.i` is on it.
    pub(super) fn preprocessor(&mut self) -> Result<(), Fail> {
        let hash = self.pos();
        let first = self.tokens[self.i].first;
        let word = match self.next_tok() {
            Some(t) => match (&t.tok, t.glued) {
                (Tok::Ident(word), true) => word.clone(),
                (Tok::Ident(_), false) => {
                    return self.fail(
                        tr!("Write the preprocessor directive without a space after '#'").into(),
                    );
                }
                _ => return self.unexpected(),
            },
            None => return self.unexpected(),
        };
        if word == "import" {
            if !first {
                return self.fail(tr!("#import must be alone on its line").into());
            }
            self.i += 2;
            return self.import_source();
        }
        if !first {
            return self.fail(tr!(
                "#{directive} must be at the start of its line",
                directive = word
            ));
        }
        self.i += 2;
        match word.as_str() {
            "define" | "undef" => {
                let name = self.symbol_name()?;
                self.line_end()?;
                if word == "define" {
                    self.asm.defined.insert(name);
                } else {
                    self.asm.defined.remove(&name);
                }
                Ok(())
            }
            "if" => {
                let value = self.condition(&word);
                self.conditions.push(Condition {
                    pos: hash,
                    taken: *value.as_ref().unwrap_or(&true),
                    in_else: false,
                });
                self.report(&value);
                if value != Ok(true) {
                    self.skip();
                }
                Ok(())
            }
            "elif" => {
                let value = self.condition(&word);
                let Some(c) = self.conditions.last_mut() else {
                    return Err((hash, tr!("#elif without #if").into()));
                };
                if c.in_else {
                    return Err((hash, tr!("#elif after #else").into()));
                }
                let take = !c.taken && value == Ok(true);
                c.taken |= take || value.is_err();
                self.report(&value);
                if !take {
                    self.skip();
                }
                Ok(())
            }
            "else" => {
                self.line_end()?;
                let Some(c) = self.conditions.last_mut() else {
                    return Err((hash, tr!("#else without #if").into()));
                };
                if c.in_else {
                    return Err((hash, tr!("#else after #else").into()));
                }
                c.in_else = true;
                if c.taken {
                    self.skip();
                } else {
                    c.taken = true;
                }
                Ok(())
            }
            "endif" => {
                self.line_end()?;
                match self.conditions.pop() {
                    Some(_) => Ok(()),
                    None => Err((hash, tr!("#endif without #if").into())),
                }
            }
            "importif" | "importonce" => {
                self.i -= 2;
                self.unsupported(&format!("#{word}"))
            }
            _ => Err((
                hash,
                tr!("Unknown preprocessor directive '#{name}'", name = word),
            )),
        }
    }

    /// Reports the error of a condition at once: the lines that follow are
    /// then skipped, which the reading loop would not expect after an error.
    fn report(&mut self, value: &Result<bool, Fail>) {
        if let Err((pos, message)) = value {
            self.asm.error(self.file, *pos, message.clone());
        }
    }

    /// Reports the `#if`s of the file left open, at its end.
    pub(super) fn close_conditions(&mut self) {
        for c in std::mem::take(&mut self.conditions) {
            self.asm.error(
                self.file,
                c.pos,
                tr!("#if without #endif in this file").into(),
            );
        }
    }

    /// Condition of `#if` or `#elif`, up to the end of the line. On an
    /// error, the line is passed, so that the lines left out can be skipped.
    fn condition(&mut self, directive: &str) -> Result<bool, Fail> {
        let value = if self.at_line_end() {
            self.fail(tr!(
                "A condition is missing after #{directive}",
                directive = directive
            ))
        } else {
            self.or(0).and_then(|v| self.line_end().map(|()| v))
        };
        if value.is_err() {
            while !self.at_line_end() {
                self.i += 1;
            }
        }
        value
    }

    fn or(&mut self, depth: usize) -> Result<bool, Fail> {
        let mut value = self.and(depth)?;
        while self.eat("||") {
            // Both sides are read: an error on the right is not hidden.
            value |= self.and(depth)?;
        }
        Ok(value)
    }

    fn and(&mut self, depth: usize) -> Result<bool, Fail> {
        let mut value = self.term(depth)?;
        while self.eat("&&") {
            value &= self.term(depth)?;
        }
        if self.is("==") || self.is("!=") {
            let op = if self.is("==") { "==" } else { "!=" };
            return self.unsupported(op);
        }
        Ok(value)
    }

    fn term(&mut self, depth: usize) -> Result<bool, Fail> {
        if depth > MAX_DEPTH {
            return self.fail(tr!("Expression too complex").into());
        }
        if self.eat("!") {
            return Ok(!self.term(depth + 1)?);
        }
        if self.eat("(") {
            let value = self.or(depth + 1)?;
            if !self.eat(")") {
                return self.unexpected();
            }
            return Ok(value);
        }
        let name = self.symbol_name()?;
        Ok(self.asm.defined.contains(&name))
    }

    /// Name of a preprocessor symbol.
    fn symbol_name(&mut self) -> Result<String, Fail> {
        let Tok::Ident(name) = self.tok() else {
            return match self.tok() {
                Tok::Bad(_) | Tok::Unclosed(_) => self.unexpected(),
                _ => self.fail(tr!("Name of a preprocessor symbol expected").into()),
            };
        };
        if RESERVED.contains(&name.as_str()) {
            return self.fail(tr!("'{name}' is a reserved word", name = name));
        }
        let name = name.clone();
        self.i += 1;
        Ok(name)
    }

    fn at_line_end(&self) -> bool {
        matches!(self.tok(), Tok::Newline | Tok::End)
    }

    /// A preprocessor directive takes the whole line (a comment may follow).
    fn line_end(&self) -> Result<(), Fail> {
        if self.at_line_end() {
            Ok(())
        } else {
            self.unexpected()
        }
    }

    /// Leaves out the lines up to the `#elif`, `#else` or `#endif` that
    /// matches, and stops on it. What these lines hold is not assembled, but
    /// an unclosed text or comment, and an unknown directive, are errors.
    fn skip(&mut self) {
        let mut depth = 0;
        loop {
            while !self.at_line_end() {
                if let Tok::Unclosed(message) = self.tok() {
                    let message = message.clone();
                    self.asm.error(self.file, self.pos(), message);
                }
                self.i += 1;
            }
            if *self.tok() == Tok::End {
                return;
            }
            self.i += 1;
            if !self.is("#") {
                continue;
            }
            let word = match self.next_tok() {
                Some(t) => match (&t.tok, t.glued) {
                    (Tok::Ident(word), true) => word.clone(),
                    (Tok::Ident(_), false) => {
                        let message =
                            tr!("Write the preprocessor directive without a space after '#'");
                        self.asm.error(self.file, self.pos(), message.into());
                        continue;
                    }
                    _ => continue,
                },
                None => continue,
            };
            match word.as_str() {
                "if" => depth += 1,
                "elif" | "else" | "endif" if depth == 0 => return,
                "endif" => depth -= 1,
                "elif" | "else" => {}
                w if OTHERS.contains(&w) => {}
                _ => {
                    let message = tr!("Unknown preprocessor directive '#{name}'", name = word);
                    self.asm.error(self.file, self.pos(), message);
                }
            }
        }
    }
}
