---
name: toolchain
description: How programs get built in Kernal Studio - crate c64-toolchain (Assembler enum, BuildOutput, Diagnostic, KickAss subprocess and its asminfo/symbol/debug-info parsers, 64tass and ACME and their listings (tass.rs, acme.rs)), KernalKompiler (the built-in assembler, a strict subset of KickAss, with a preprocessor, in builtin/), the tokenizer and checker of BASIC V2, 7.0 (C128) and 3.5 (C16, Plus/4) (basic/), the background build in c64-ide (compile.rs, App::build, .c64/build.toml), the tests that compare with KickAss and the ROMs, and the KernalKompiler manual (../docs/manuals/kernalkompiler). Use when asked to add or change an assembler directive, an opcode or addressing mode, an assembler error message, a build symbol (PAL, NTSC, C128, TED), a BASIC keyword/check/warning, a build output (symbols, debug info, log, PRG), the assembler of a project, KickAss invocation, or the Compiler output panel. French wording - "ajoute une directive", "nouvelle erreur de l'assembleur", "opcode illégal", "règle de vérification BASIC", "le build ne marche pas", "compare avec KickAss", "mets à jour le manuel KernalKompiler". Names - BuildOutput, Assembler::KernalKompiler, Basic7, Basic35, Dialect, builtin/mod.rs, preprocessor.rs, DIRECTIVES, Code, EvalError, parse_asminfo, DebugInfo, tokenize_for, check.rs, CompilePanel, AssemblerKind, build.toml, builtin_assembler.rs, basic_programs.rs, basic_35.rs.
---

# Toolchain: building programs

`app.rs` below stands for `IdeApp`: `c64-ide/src/app.rs` and its modules `c64-ide/src/app/*.rs` (which function is where: skill `ide-ui`).

Crate `c64-toolchain` (no GUI) turns a main file into a PRG plus symbols and a line/address map.
Four builders share one result type: KernalKompiler (built in, `.asm`), KickAss (Java subprocess,
`.asm`), 64tass and ACME (subprocesses, `.asm` or `.a`), BASIC tokenizer (`.bas`, three dialects). The debugger, breakpoints and error panel never know which one ran.
Rules from CLAUDE.md apply: English everywhere, user-visible text through `tr!` plus a French entry.

## Map

`c64-toolchain/src/`
- `lib.rs`: `Severity`, `Diagnostic {severity, file, line, column, message}` (line/column from 1; `Display` = `file:l:c: error: msg`), `BuildOutput {success, prg, diagnostics, symbols, debug, log}`, `enum Assembler {KernalKompiler, KickAss(KickAss), Basic, Basic7, Basic35}` with `assemble(source, out_dir)` and `assemble_with(source, out_dir, defines)` (preprocessor symbols; ignored for BASIC), `prepare_output` (creates out dir, canonicalizes, **deletes the old `.prg/.sym/.asminfo.txt/.dbg`** so a failure never leaves a stale PRG), `struct KickAss {java, jar}` (`new`, `with_java`, `version`, `assemble`, `assemble_with` = `-define name` per symbol).
- `tass.rs` (decision 0056): `Tass {program, case_sensitive}` (`version`, `assemble_with`), `project_symbols` (every symbol, true or false), `parse_messages` (`-E` file), `parse_labels` (VICE labels + dump of constants), `parse_listing` (`-L --line-numbers`: the line/address map). Outputs `<stem>.lst`, `.labels.txt`, `.symbols.txt`. Tests: `tests/tests/tass.rs`, fixtures `tests/fixtures/asm/tass/`.
- `acme.rs` (decision 0057): `Acme {program, dialect}` (`version`, `assemble_with`, `value_of` = second run that computes the address of a `!pseudopc`), `DIALECTS`, `parse_messages` (error output), `parse_symbols` (symbol list), `segments` (`-v2` log), `Listing::read` (`--report`: frames of files and macros, truncated lines, moved code), `pieces`/`Source` (blocks of a source). Outputs `<stem>.lst`, `.symbols.txt`. Tests: `tests/tests/acme.rs`, fixtures `tests/fixtures/asm/acme/`. The example `denial-of-service.a` supplied with ACME never ends and writes gigabytes: never build it.
- `asminfo.rs`: `parse_asminfo` reads KickAss `-asminfo errors|files` (`Error;l,c,l,c,fileIdx;msg` + `[files]` table) into `Diagnostic`s. Errors come from this report, not from console text.
- `symbols.rs`: `Symbol {name, value, is_label}`, `parse_symbols` for KickAss `.sym` (`.label n=$xxxx`, `.const`, namespaces prefix names `ns.name`).
- `debuginfo.rs`: `DebugInfo {sources, ranges: Vec<LineRange>, breakpoints, basic_lines: Vec<BasicLine>}`, `parse_debug_info` (KickAss `-debugdump`, C64debugger format), `addresses_for(file,line)`, `location_of(addr)` (narrowest range wins), `basic_location(number)`, `same_file`.
- `system.rs`: `command(program)` (hides the console window on Windows, adds Homebrew dirs on macOS), `find_program`, `canonicalize` (dunce: no `\\?\` prefix). Use these, never raw `Command::new`/`fs::canonicalize`.
- `package/` (decision 0028): media made from the PRG. `mod.rs`: `Medium {Disk, Tape, Cartridge}` (`fits(machine)`), `Packaging {title, machine, media}` (`remove_old` before the build, `apply(&mut BuildOutput)` after it, `make(medium, prg)` = the bytes), `Package {medium, path, commands}` in `BuildOutput::packages`; failures are warnings. `cartridge_loader.asm`: Magic Desk loader, assembled with constants put above it. Formats in c64-core: `image::write_d64`, `Tape::from_programs` / `from_ted_programs`, `Cartridge::magic_desk`. Tests: `tests/tests/packages.rs`.
- `builtin/` = KernalKompiler:
  - `mod.rs`: `assemble(source,out_dir)` / `assemble_with(source,out_dir,defines)` (writes PRG only on success; log = `KernalKompiler`, `-define X` line if any, diagnostics, `$start-$end name` per block), `assemble_text(name,text)` (no files; used by `c64-ide/src/assets/music.rs` for the SID tracker export), `assemble_file`, `Assembler` (private struct: `symbols`, `statements`, `blocks`, `pc`, `encoding`, `seq`, `errors`, `defined` = preprocessor symbols; `second_pass`, `resolve`, `bytes_of`, `branch`, `value_in`), `Parser` (`read`, `statement`, `directive`, `instruction`, `operand`, `choose_mode`, `origin` for `*=`, `define`, `put`, `size_now`, `import_source`, `expression`/`binary`/`unary`), `enum Code {Raw, Bytes, Words, Fill, Instruction}` (has `size()`), `Statement`, `Value {Known, Later(Expr), Computing, Bad}`, `SymbolDef`, `Block`, consts `DIRECTIVES`, `RESERVED`, `DEFAULT_PC` ($2000), `MEMORY_END`, `MAX_DEPTH`, `MAX_OPERATORS`; `type Fail = (Pos, String)`.
  - `preprocessor.rs` (decision 0026): `Parser::preprocessor` (every line starting with `#`, `#import` included), `Condition` stack per file (`Parser::conditions`, closed by `close_conditions` at the file's end), `condition`/`or`/`and`/`term` (`!`, `&&` before `||`, parentheses), `skip` (left-out lines: still tokenized, `Tok::Unclosed` and unknown `#directives` reported). A condition error is reported with `report` *before* skipping (the read loop's skip-to-end-of-line must not eat the `#endif` line).
  - `lexer.rs`: `tokenize`, `Tok {Ident, Directive, Number, Char, Str, Punct, Newline, End, Bad, Unclosed}` (`Unclosed` = text or comment not closed, an error even in a left-out part), `Token {tok,pos,first,glued}`, `PUNCTS` (includes operators we do not support, so `5--3` is one token and gets refused).
  - `expr.rs`: `Expr`, `EvalError {Unresolved, Reported, At}`, `precedence`, `Expr::eval`, `LIMIT`.
  - `encode.rs`: `instruction(name)` (opcode table built from `c64_debug::opcode_info`, official opcode wins per mode, JAM excluded), `ALIASES` (KickAss illegal aliases), `Encoding` + `from_name`/`encode` (`.encoding` charsets).
  - `tests.rs`: unit tests (helpers `run`, `bytes`, `error`, `Dir`).
- `basic/`: `mod.rs` (`build`, `build_for`, `tokenize(text)` / `tokenize_for(text, dialect)` `-> Program {prg, lines, problems}`, `Dialect {V2, V7, V35}` with `start()`, `memory_end()`, `extended()`, `name()`, `MAX_LINE_NUMBER` 63999, `MAX_LINE_LENGTH` 250 (tokenized), `KEYWORDS` in ROM order, `CONTROLS` `{CLR}` names, `numbered_line`, `crunch`, `keyword`, `control`, `petscii`), `check.rs` (`check(lines, complete, dialect)`: ROM-faithful statement parser, `Program` gathers targets/functions/names, warnings), `inspect.rs` (reads BASIC variables from RAM for watches/conditions: `Condition::parse`, `is_true`, `watch`; debugger side, see decision 0027).

`c64-ide/src/`: `compile.rs` (`CompilePanel`, `start(assembler, source, defines, out_dir, packaging, ..)`, `Finished`), `app.rs` (`App::build`: defines = `[project_video().name()]` plus `project_machine().build_symbols()`, i.e. `PAL`/`NTSC` and `C64`/`C128`/`C16`/`PLUS4` (+ `TED` for C16 and Plus/4) of the project, not of the switched machine (decision 0022); polling at `self.compile.poll()`), `project.rs` (`AssemblerKind`, `BuildSettings` with `media(machine)`, `Project::save_build`), `project_dir.rs` (`BUILD = "build.toml"`), `project_settings_ui.rs` (`assembler_choice`), `config.rs` (`Config::kickass()`, `[kickass] jar/java` in c64.toml), `breakpoints.rs` (`set_debug`, uses `DebugInfo`), `highlight/kickass.rs` and the `kickass-directives` pack in `../docs/manuals/` (editor highlighting and hover help for the full KickAss language: unchanged when KernalKompiler grows).

Tests: `c64-toolchain` unit tests, `tests/tests/builtin_assembler.rs`, `build_and_run.rs` (KickAss + emulator), `basic_programs.rs`, `basic_35.rs` and `c128.rs` (BASIC 3.5 and 7.0 against the ROMs); fixtures `tests/fixtures/asm/builtin/{opcodes,syntax,hello,preprocessor}.asm` (+ `lib/`; `preprocessor.asm` is compared with `PAL`, `NTSC`, the machine symbols and no symbol by `compare_with`), `tests/fixtures/asm/{hello,machine,broken}.asm` + `lib/`.

Manual (separate repo folder, NOT inside kernal-studio/): `/home/damien/dev/kernal-studio/docs/manuals/kernalkompiler/{manual.toml,en/*.md,fr/*.md}`: `01-introduction 02-source 03-expressions 04-instructions 05-directives 06-recipes 07-errors 08-kickass`; built packs in `../docs/dist/*.ksdoc` (versioned).

## How it works

**Project to assembler.** `.c64/build.toml` holds `assembler = "kernalkompiler" | "kickass" | "64tass" | "acme"` (`AssemblerKind`, serde lowercase). New projects get KernalKompiler; **a project without `build.toml` is KickAss** (`#[default]`, decision 0006). `App::build`: refuses if a build is running, no main file or extension not `.asm`/`.a`/`.bas` (`project::is_main_source`); `.bas` always uses `Assembler::Basic` (`Basic7` / `Basic35` for a C128 / C16 or Plus4 project) whatever the setting; saves all docs; for KickAss loads `c64.toml` via `Config::load(..).kickass()`, and on error suggests switching to KernalKompiler. Output dir is `<root>/build`, files named after the main file stem.

**Background build.** `CompilePanel::start` spawns a thread named `assembler`, sends `Result<BuildOutput,String>` over an mpsc channel, calls `ctx.request_repaint()`. `poll()` (every frame from `app.rs`) returns `Finished {prg, debug, symbols, run_after}`. `Err(String)` = the build could not even run (missing JAR, I/O); `Ok` with `success=false` = diagnostics to show. On success `app.rs` does `emu.set_symbols(..)`, `bps.set_debug(done.debug)`, `Command::ResetHits`, `sync_breakpoints()` **before** sending `Command::RunPrg` (so a breakpoint can hit at once). Failure opens the Compiler pane. The panel shows diagnostics (click = open file at line:col), `PRG: path (n symbols)`, and the log behind a toggle.

**KickAss path.** `java -jar KickAss.jar src -odir out -o out/stem.prg -symbolfile -debugdump -asminfo errors|files -asminfofile out/stem.asminfo.txt [-define PAL|NTSC] [-define C64|C128|C16|PLUS4] [-define TED]`, cwd = source folder. Success = exit status OK and PRG exists. If it fails without an Error in the report, the last 3 non-empty log lines become one diagnostic. Reference version 5.25.

**KernalKompiler passes** (decision 0026). Pass 1 (`Parser::read`, per file, `#import` recurses with `Assembler::read_source`): each statement gets a `seq`, `pc`, block and a `Code`; sizes are fixed here. An instruction operand takes the zero-page form only if its value is **already known** (`eval_now`), otherwise absolute (as KickAss). `*=`, `.align`, `.fill` count use `size_now`: only names defined above. Pass 2 (`second_pass`): resolves every symbol (cycles, `Value::Later`), then `bytes_of` per statement (range checks, branch distance), fills `DebugInfo.ranges` (one per statement with bytes), sorts blocks, checks overlaps, builds PRG (load address = first block start, holes zero-filled), orders errors by `seq`. An error in pass 1 skips the rest of the line; with any error `sizes_known=false` so branch errors are not reported on unreliable addresses. Symbols returned include `.const` (KickAss's file lacks them; tests compare labels only). `DebugInfo.breakpoints` is never filled by KernalKompiler (no `.break`).

**BASIC path.** `basic::build` -> `tokenize` (lines BTreeMap by number, ROM keyword matching, `{NAME}`/`{$hh}` control codes, case-insensitive) -> `check::check`. Success = no `Severity::Error`; warnings keep the build. `DebugInfo {sources:[file], basic_lines}`; no symbols. Memory limits: `Dialect::start()` / `memory_end()` (V2 `$0801`/`$A000`). BASIC 7.0 of the C128 (decision 0021): `basic::Dialect::V7`, `tokenize_for`/`build_for`, `Assembler::Basic7` (chosen by `App::build` for a `.bas` of a project with `machine = "c128"`): start `$1C01`, end `$FF00`, `KEYWORDS_V7` (one byte from `$CC`), `KEYWORDS_FE`/`KEYWORDS_CE` (two-byte tokens, searched first: `DOPEN` is not `DO`); `keyword()` returns (prefix, token, len). `check::check(lines, complete, dialect)` checks BASIC 7.0 too (decision 0021; `Parser.dialect`, `statement_extended`, `function_v7`): V2 statements with the V7 changes (ELSE, `RESTORE line`, `RUN "name"`, GO64, GETKEY, PRINT USING, `MID$(...)=`), V7 functions as functions with their arguments as expressions (HEX$ and ERR$ give text), new V7 statements accepted unchecked; `tests/tests/c128.rs::basic_7_checked_like_the_rom` and `random_lines_checked_like_the_c128_rom` compare with the C128 ROM (error caught at the IERROR vector `$0300`). `tests/tests/c128.rs::basic_7_tokenized_like_the_rom` compares every keyword with the C128 ROM. BASIC 3.5 of the C16/Plus/4 (decision 0022): `Dialect::V35` (start `$1001`, end `$FD00`, `KEYWORDS_V35` = the one-byte table of V7 with `RLUM` at `$CE`, no two-byte token; `Dialect::extended()` = V35 or V7), `Assembler::Basic35` (chosen for a `.bas` of a C16/Plus4 project); the checker's `Parser.dialect` + `statement_extended` (V7 only: `RUN "name"`, GO64; both: ELSE, `RESTORE line`, GETKEY, PRINT USING, `MID$(...)=`), V35 functions `$CC-$D4` one byte. `tests/tests/basic_35.rs` compares tokens, chosen lines and 2,000 random lines with the Plus/4 ROM (no TED snapshots: it resets after each ROM error, because some errors break the next `RUN`). `ON n GOTO ,x` with a numeric `n` choosing an empty place reports line 0 (all dialects).

## Recipes

### Add a directive to KernalKompiler (stay a strict subset of KickAss)
1. Measure KickAss first (decision 0026 "measured on KickAss 5.25"): write the construct in a scratch `.asm`, run the real jar, note bytes, case rules, edge cases (truncation, float arithmetic, spacing like `lda(`). Anything where KickAss reads differently or silently truncates must be an **error**, not an emulation. No extensions of our own.
2. `builtin/mod.rs`: add the name (no dot, lower case) to `DIRECTIVES` (this list also drives the "space missing before operand" check in `Parser::directive`), add a match arm in `Parser::directive`. Copy `"align"` (value known now: `size_now`) or `"byte" | "word"` (list of expressions evaluated in pass 2) or `"text"` (needs `self.encode`). Produce a `Code` via `self.put(code, line)`; if none fits, add a `Code` variant and handle it in `Code::size` and `Assembler::bytes_of`. Use `self.expression()`, `self.expect_end()`, `self.string()`, `self.fail(..)`/`Err((pos, tr!(..)))`. Unknown directives already fall to `self.unsupported(".name")` ("choose KickAss").
3. Messages: `tr!` with named placeholders; zero-arg `tr!` returns `&'static str` (use `.into()` for `String`). Add the French entry in `c64-i18n/locales/fr/debug-toolchain.toml` under `# builtin/`. Run `cargo test -p c64-i18n`.
4. Tests, **fixtures first**: add the directive (all valid forms) to `tests/fixtures/asm/builtin/syntax.asm`; refused forms to the table in `errors_have_a_position_and_a_reason` (`builtin/tests.rs`: source, line, column, message part); a unit test in `directives()` for the bytes. `same_result_for_the_whole_syntax` then proves identical bytes/labels/lines against KickAss.
5. Manual (en and fr, both): `05-directives.md` (table row at the top + a `## name {#anchor}` section; anchors identical in both languages), remove it from the "missing" table in `08-kickass.md`, update `07-errors.md` if new messages, `06-recipes.md` if useful. Rebuild packs: `sh /home/damien/dev/kernal-studio/docs/scripts/build.sh` (see pitfalls) and keep `docs/dist` in sync.
6. Update the "Accepted" list of decision 0026 only through a **new decision** (next number in `docs/decisions/`) saying what was added and why; README/todo if user-visible.
7. Does the IDE need anything? Highlighting/help already know every KickAss directive; nothing to do. If the directive affects the sprite/font/SID exports, they emit KernalKompiler-compatible text, check `assets/`.

### Add an error message (assembler)
- Pass-1 error: return `Err((pos, tr!(...)))` from the `Parser` method (the loop in `read` records it with `self.asm.error`, appends the "// comment" hint after a `;`, skips the line). Pass-2 error: `self.error_at(st.seq, file, pos, msg)` as in `value_in`/`branch`; `EvalError::At(pos, msg)` from expressions.
- Lexer-level errors: `Tok::Bad(message)` in `lexer.rs`; `Parser::unexpected` turns it into the failure.
- Add French catalog entry (`debug-toolchain.toml`, `# builtin/`), a row in `errors_have_a_position_and_a_reason` with exact line/column, and a row in manual `07-errors.md` (en + fr, then rebuild dist). Messages that tell the user to use KickAss go through `Parser::unsupported`.
- Errors are sorted by `seq` and reported once; keep that (`every_error_is_reported_once_in_order`).

### Add an illegal opcode or addressing mode
- Opcodes live in `c64-debug/src/disasm.rs` (`OPCODES` table of `o(..)` official / `x(..)` illegal, `enum Mode`, `Mode::size`, `syntax`, `name`); the assembler derives its table from `opcode_info`, so **a new opcode needs only the table row** there (the disassembler and assembler stay in agreement). Official opcode wins over illegal for the same mode; the lowest opcode wins among equals; `JAM` is unassemblable.
- KickAss alternative names go in `ALIASES` of `builtin/encode.rs` (alias, canonical); `aliases_exist` checks them.
- Mnemonic list for highlighting: `ILLEGAL_MNEMONICS` in `c64-ide/src/highlight/kickass.rs`.
- Add the instruction in every mode to `tests/fixtures/asm/builtin/opcodes.asm` (compared with KickAss) and extend the manual `04-instructions.md` (en/fr).
- A **new `Mode`** (e.g. a 65C02 mode) touches: `Mode` + `size` + `syntax` + `name` in `c64-debug`, `Parser::operand` (shape detection) and `choose_mode` (zero-page narrowing, error messages) in `builtin/mod.rs`, `bytes_of` encoding of the operand, and `every_official_opcode_round_trips` in `builtin/tests.rs`. Keep "refuse when unsure": KickAss's `.cpu` selection is not implemented.

### Add a BASIC check rule or warning
1. `basic/check.rs`: errors come from `Parser::statement` (match on the token byte, calling `expression`, `number`, `text`, `byte`, `address`, `variables`, `jump`/`target`...) returning `Err((pos, msg))`; follow what the ROM does, tolerances included; **when in doubt, accept** (decision 0027). Program-wide findings go in `Program` (`targets`, `functions`/`calls`, `names`, `read`/`has_data`) and are emitted at the end of `check()` only when `complete` (every line tokenized). Warnings: `program.report(Severity::Warning, place, tr!(..))` (see `remember` for the same-variable warning, the `READ` without `DATA` one).
2. Tokenizing errors (bad line number, unknown character, control code) belong in `basic/mod.rs` (`numbered_line`, `crunch`, `tokenize`).
3. French entry in `debug-toolchain.toml` under `# BASIC programs`.
4. Tests: a unit test in `check.rs` (`problems(text)` returns `"E line:col message"`) and, for a rule that mirrors the ROM, add the line to `VALID` or `INVALID` in `tests/tests/basic_programs.rs` (`checked_like_the_rom` runs each line in the emulator and requires our verdict = the ROM's; `random_lines_checked_like_the_rom` fuzzes 4000 lines). Needs ROMs.
5. A new keyword/token is impossible (the tables of the three ROMs are fixed); a new control-code name goes in `CONTROLS` (petcat names).
6. Document in the BASIC manual `/home/damien/dev/kernal-studio/docs/manuals/basic-v2` if user-visible (use the `convert-documentation` skill format for packs).

### Add a build output (symbols, debug info, file)
- Extend `BuildOutput` or `DebugInfo` in `lib.rs`/`debuginfo.rs` (struct literals exist in `builtin/mod.rs::assemble`, `basic/mod.rs::build`, `KickAss::assemble`: fix all three; `DebugInfo` derives `Default` so use `..Default::default()`).
- KickAss side: add the jar option in `KickAss::assemble`, a parser (copy `parse_symbols` or `parse_debug_info`, each has unit tests in-file), and add the new extension to the list in `prepare_output` so old files are removed.
- KernalKompiler side: fill it in `second_pass` (symbols are collected there; ranges per statement) and in `assemble`'s log if textual. BASIC side: `basic::build`.
- IDE: `Finished` in `compile.rs` copies what `app.rs` needs from `BuildOutput`; add the field in `poll()` and consume it where `self.compile.poll()` is handled in `app.rs` (symbols to `emu.set_symbols`, debug to `bps.set_debug`). Show text in `CompilePanel::ui` with `tr!`.
- Test that both assemblers give the same value (extend `compare` in `builtin_assembler.rs`: it already compares `lines`, `labels`, bytes).

### Add or change the assembler choice
Add a variant to `AssemblerKind` (serde lowercase = the `build.toml` value; keep `KickAss` default), a radio in `assembler_choice` (`project_settings_ui.rs`, used by Project settings and New project), the `match kind` in `App::build`, a template in `project.rs::asm_template` if new projects can use it, and `Assembler::assemble` in `lib.rs`. `build.toml` keeps unknown keys/comments when rewritten (`project_dir::write`), so never rewrite it by hand-serializing. New kind of setting = new file in `.c64/` (decision 0006).

### Run the KickAss comparison
- Needs `[kickass] jar = ".../KickAss.jar"` in the repo's `c64.toml` (or the file named by env `C64_CONFIG`) and Java on PATH (or `java =`). Without it the tests print `SKIPPED` and pass.
- `cargo test -p c64-tests --test builtin_assembler` (opcodes, syntax, 3000 random statements, then `program_runs_without_kickass`, which also needs ROMs). Output goes to `target/builtin-tests/<test>/{builtin,kickass}`; diff the `.prg` there on failure. `compare()` asserts same lines, same labels (constants excluded), same bytes, and that KickAss accepts.
- The random test drops statements refused by KernalKompiler in a loop until it builds, then requires KickAss to accept all of them: a failure means we accept something KickAss refuses or reads differently, so tighten the built-in assembler, not the test.
- For a full KickAss-vs-built-in look at one source: run both `builtin::assemble` and `KickAss::assemble` on it (as `compare` does) or `java -jar KickAss.jar file.asm -o out.prg` and `cmp`.

## Conventions and pitfalls
- **Subset, not superset**: nothing that KickAss would not read identically. Instructions lower case only (`asl a` is an error), `lda(` glued is a macro call in KickAss (error here), `lda #300` is an error (KickAss truncates), `.byte 5--3` refused, no `.macro/.for/.if/BasicUpstart2/!label/{}`, no `#importif/#importonce`, no `==`/`!=` in `#if`; an `#if` must end in its own file (KickAss lets an import close it); `true/false/null` reserved; constants cannot be used before their definition, labels can.
- Arithmetic is on f64, truncated at the end (`7/2*2` = 7); `<`/`>` bind everything to their right (`>$1200+$100` = `$13`); precedence `| ^ & << >> + - * /` (see `precedence`). `.fill` `i` is refused.
- Zero-page vs absolute depends on whether the symbol is defined above the statement; this changes sizes and therefore addresses, so never "improve" it.
- `.label x = expr` of a non-integer value is refused; label names go through `define` (`RESERVED`, duplicate message cites file and line).
- Do not call `prepare_output` after writing anything: it deletes the old `.prg .sym .asminfo.txt .dbg` of that stem.
- Paths: `#import`/`.import binary` are relative to the importing file; sources are canonicalized (`system::canonicalize`); `DebugInfo.sources[0]` is the main file (index `file` in `LineRange`). Compare files with `same_file`.
- `tr!` argument must be a single literal (line continuation `\` allowed, no `concat!`); catalog test scans sources. Placeholders must match the French entry. Texts in `tests`/logs (`"KernalKompiler"`, `"BASIC V2"` log headers) are plain English.
- Debug-info `breakpoints` (`.break`) exist only with KickAss. BASIC breakpoints are line-based via `basic_lines` (decision 0027); `breakpoints.rs` keeps them separate from code addresses.
- A `.bas` build ignores the project's assembler; any change to what BASIC accepts must keep `tokenized_like_the_rom` (bytes identical to the ROM's) green.
- GUI checks (if you touch the build panel): Xvfb `DISPLAY=:99`, and redirect `XDG_CONFIG_HOME` as well as the config path, or the IDE saves into `~/.config/kernal-studio/c64.toml`.

## Verify
```
cargo test -p c64-toolchain                         # unit tests, no external need
cargo test -p c64-i18n                              # French catalog for every new tr!
cargo test -p c64-tests --test builtin_assembler    # KickAss comparison (needs [kickass] jar; ROMs for the last test)
cargo test -p c64-tests --test basic_programs       # needs ROMs ([roms] in c64.toml)
cargo test -p c64-tests --test basic_35 --test c128  # BASIC 3.5 and 7.0 against their ROMs
cargo test -p c64-tests --test build_and_run        # KickAss + ROMs, full chain
cargo test -p c64-tests --test tass                 # 64tass (PATH or [64tass] program)
cargo test -p c64-tests --test acme                 # ACME (PATH or [acme] program)
cargo test -p c64-ide project                       # build.toml / AssemblerKind tests
cargo clippy --workspace --all-targets && cargo fmt --all
```
Tests without their external resources print `SKIPPED` and pass: check the output (`-- --nocapture`) before claiming the comparison ran. Docs: `ksdoc check` runs inside `docs/scripts/build.sh`.

## Related decisions (`docs/decisions/`)

- `0025-kickass.md`: Kick Assembler
- `0026-kernalkompiler.md`: KernalKompiler, the built-in assembler
- `0056-64tass.md`: 64tass
- `0057-acme.md`: ACME
- `0027-basic-programs.md`: BASIC programs
- `0028-disk-tape-and-cartridge-builds.md`: Disk, tape and cartridge made by the build
- `0006-projects.md`: Projects and the `.c64/` folder
- `0020-cartridges.md`: CRT cartridges
- `0021-c128.md`: Commodore 128
- `0022-c16-and-plus4.md`: Commodore 16 and Plus/4
- `0029-breakpoints-and-stepping.md`: Breakpoints, stepping and expressions
- `0030-symbols.md`: Symbols in the debugger
- `0047-music-editor.md`: SID tracker
- `0048-documentation-packs.md`: Documentation packs
