//! Kinds of files offered by the New file menus: File menu, icon above the
//! project tree and context menu of the folders (decision 0006).

use std::path::Path;

use c64_i18n::tr;

use crate::assets;
use crate::highlight::Language;
use crate::icons::Symbol;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Basic,
    Assembly,
    Sprites,
    Font,
    Bitmap,
    Music,
}

impl FileKind {
    /// In the order of the menus.
    pub const ALL: [FileKind; 6] = [
        FileKind::Basic,
        FileKind::Assembly,
        FileKind::Sprites,
        FileKind::Font,
        FileKind::Bitmap,
        FileKind::Music,
    ];

    pub fn title(self) -> &'static str {
        match self {
            FileKind::Basic => "BASIC",
            FileKind::Assembly => tr!("Assembly"),
            FileKind::Sprites => tr!("Sprites"),
            FileKind::Font => tr!("Font"),
            FileKind::Bitmap => tr!("Bitmap"),
            FileKind::Music => tr!("Music"),
        }
    }

    /// The same symbol as in the project tree.
    pub fn symbol(self) -> Symbol {
        match self {
            FileKind::Basic => Symbol::BasicFile,
            FileKind::Assembly => Symbol::AsmFile,
            FileKind::Sprites => Symbol::SpritesFile,
            FileKind::Font => Symbol::FontFile,
            FileKind::Bitmap => Symbol::BitmapFile,
            FileKind::Music => Symbol::MusicFile,
        }
    }

    fn stem(self) -> &'static str {
        match self {
            FileKind::Basic | FileKind::Assembly => "program",
            FileKind::Sprites => "sprites",
            FileKind::Font => "font",
            FileKind::Bitmap => "bitmap",
            FileKind::Music => "music",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            FileKind::Basic => "bas",
            FileKind::Assembly => "asm",
            FileKind::Sprites => assets::sprites::EXTENSION,
            FileKind::Font => assets::font::EXTENSION,
            FileKind::Bitmap => assets::bitmap::EXTENSION,
            FileKind::Music => assets::music::EXTENSION,
        }
    }

    /// First free name in `dir`: `sprites.sprites`, `sprites2.sprites`…
    pub fn free_name(self, dir: &Path) -> String {
        let (stem, ext) = (self.stem(), self.extension());
        let mut name = format!("{stem}.{ext}");
        let mut i = 2;
        while dir.join(&name).exists() {
            name = format!("{stem}{i}.{ext}");
            i += 1;
        }
        name
    }

    /// `name` with the extension of this kind, added when it has none that
    /// suits (`.s` and `.inc` are assembly too).
    pub fn complete(self, name: &str) -> String {
        let name = name.trim();
        let path = Path::new(name);
        let suits = match self {
            FileKind::Basic => Language::from_path(path) == Language::Basic,
            FileKind::Assembly => Language::from_path(path) == Language::KickAss,
            _ => path.extension().is_some_and(|e| e == self.extension()),
        };
        if suits {
            name.to_owned()
        } else {
            format!("{}.{}", name.trim_end_matches('.'), self.extension())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_the_extension_of_their_kind() {
        assert_eq!(FileKind::Assembly.complete(" irq "), "irq.asm");
        assert_eq!(FileKind::Assembly.complete("irq.inc"), "irq.inc");
        assert_eq!(FileKind::Basic.complete("menu.v2"), "menu.v2.bas");
        assert_eq!(FileKind::Font.complete("title."), "title.font");
        assert_eq!(FileKind::Music.complete("tune.sid"), "tune.sid.music");
    }

    #[test]
    fn default_names_suit_and_avoid_existing_files() {
        let dir = std::env::temp_dir().join(format!("ks-new-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for kind in FileKind::ALL {
            let first = kind.free_name(&dir);
            assert_eq!(kind.complete(&first), first);
            std::fs::write(dir.join(&first), "").unwrap();
            let second = kind.free_name(&dir);
            assert_eq!(second, format!("{}2.{}", kind.stem(), kind.extension()));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
