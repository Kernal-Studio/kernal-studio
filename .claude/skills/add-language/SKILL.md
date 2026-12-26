---
name: add-language
description: Add a new interface language to Kernal Studio (for example German or Spanish) - Lang in c64-i18n/src/lib.rs, a catalog folder c64-i18n/locales/<code>/, launcher and AppStream metadata. Use when asked to support, add or start a translation into another language; in French "ajoute l'allemand", "traduis l'interface en espagnol", "nouvelle langue". For texts of an existing language, use `translate`.
---

# Adding an interface language

English is the source language; French is the first translation. To add a language
(example: German, code `de`):

1. In `c64-i18n/src/lib.rs`, add a `Lang` variant, append it to `Lang::ALL`, and fill
   `code()` (ISO 639-1, lowercase) and `native_name()` (name in that language, e.g.
   "Deutsch"). `from_code` and the system detection then work without other changes.
   Add a case to the `locale_codes` test.
2. Create `c64-i18n/locales/de/` with the same files as `locales/fr/` (same names, same
   sections; nine today). The build script embeds every `locales/<code>/*.toml`
   automatically.
3. Translate every key of the French catalogs from the **English key**, not from the
   French text. Keep placeholders identical. Untranslated keys fall back to English at
   run time, but the catalog test requires every key in every language: the language
   is not done until `cargo test -p c64-i18n` passes.
4. The Settings > Language page lists `Lang::ALL`: nothing to change there. Update the
   `language` comment of `c64.example.toml` and the language section of `CLAUDE.md`.
5. Localize the Linux launcher and metadata: `Name`/`GenericName`/`Comment`/`Keywords`
   `[de]` keys in `packaging/linux/kernal-studio.desktop`, and `xml:lang="de"` elements
   in `packaging/linux/kernal-studio.metainfo.xml`. Validate with
   `desktop-file-validate` and `appstreamcli validate --no-net`.
6. Check the interface in the new language under Xvfb (`DISPLAY=:99`) with
   `[ide] language = "de"`: truncated texts, layouts, menus.
7. Mention the language in `README.md` and `features.md`.
8. Translate the manual of the application and take its screenshots: skill `user-manual`, recipe
   "A language".

Follow the `translate` skill for style and for the rules on what is not translated.
