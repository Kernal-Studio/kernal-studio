# 0002. English project, translated interface

## Decision

- **English everywhere**: code, identifiers, comments, tests, messages, comments of `c64.toml`,
  documentation and decision records. Other languages only live in the translation catalogs.
- **`c64-i18n` crate**, without GUI dependency, used by every crate that produces user-visible
  text:
  - the English text is the key (gettext style): code stays readable and a missing translation
    falls back to English;
  - `tr!("…")` gives a `&'static str`; `tr!("… {name} …", name = value)` gives a `String` with
    named placeholders, since word order differs between languages; `tr_noop!` marks texts in
    `const`/`static`, translated where they are shown with `translate`;
  - catalogs are flat TOML tables in `c64-i18n/locales/<lang>/*.toml`, one file per area of the
    IDE, embedded at build time: nothing to install, nothing to load at run time;
  - the current language is a global (`set_lang`, an atomic): egui redraws every frame, so a
    change of language shows at once without passing a context everywhere.
- **Choice of the language**: `[ide] language = "en" | "fr"` in `c64.toml`; absent, the first
  system locale that Kernal Studio knows (`sys-locale`), else English.
- **Checked by a test** (`c64-i18n/tests/catalogs.rs`): it scans the sources for `tr!` and
  `tr_noop!` literals and fails on a missing, unused or duplicated entry, or on placeholders
  that differ from the English text.
- The Linux launcher and the AppStream metadata are translated in their own files (`[fr]` keys,
  `xml:lang="fr"` elements).

## Consequences

- Every new user-visible text needs its French entry, or the test fails.
- A widget whose egui id would come from its label needs a stable id, so that changing the
  language does not reset its state.
