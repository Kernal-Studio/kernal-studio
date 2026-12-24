//! Groups of icons of the toolbar, each one shown or hidden in Settings >
//! Appearance > Toolbar. `c64.toml` stores the exceptions: `[ide]
//! toolbar_hidden` lists the hidden groups among those shown by default (so
//! that a group added later is shown), `toolbar_shown` the shown groups
//! among those hidden by default (decision 0041).

use c64_i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolbarGroup {
    Files,
    Build,
    Emulation,
    Stepping,
    Drive,
    Datasette,
    Cartridge,
    Video,
}

impl ToolbarGroup {
    /// In the order of the toolbar.
    pub const ALL: [ToolbarGroup; 8] = [
        ToolbarGroup::Files,
        ToolbarGroup::Build,
        ToolbarGroup::Emulation,
        ToolbarGroup::Video,
        ToolbarGroup::Drive,
        ToolbarGroup::Datasette,
        ToolbarGroup::Cartridge,
        ToolbarGroup::Stepping,
    ];

    /// Name in `c64.toml`.
    pub fn key(self) -> &'static str {
        match self {
            ToolbarGroup::Files => "files",
            ToolbarGroup::Build => "build",
            ToolbarGroup::Emulation => "emulation",
            ToolbarGroup::Stepping => "stepping",
            ToolbarGroup::Drive => "drive",
            ToolbarGroup::Datasette => "datasette",
            ToolbarGroup::Cartridge => "cartridge",
            ToolbarGroup::Video => "video",
        }
    }

    /// Shown when `c64.toml` does not say otherwise.
    pub fn shown_by_default(self) -> bool {
        self != ToolbarGroup::Video
    }

    #[cfg(test)]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.key() == key)
    }

    pub fn title(self) -> &'static str {
        match self {
            ToolbarGroup::Files => tr!("Files"),
            ToolbarGroup::Build => tr!("Build"),
            ToolbarGroup::Emulation => tr!("Emulation"),
            ToolbarGroup::Stepping => tr!("Step by step"),
            ToolbarGroup::Drive => tr!("Drive 8"),
            ToolbarGroup::Datasette => tr!("Datasette"),
            ToolbarGroup::Cartridge => tr!("Cartridge"),
            ToolbarGroup::Video => tr!("Video standard"),
        }
    }

    /// What the group holds.
    pub fn description(self) -> &'static str {
        match self {
            ToolbarGroup::Files => tr!("Open a project, new file, save, save all"),
            ToolbarGroup::Build => tr!("Build, build and run (with a project open)"),
            ToolbarGroup::Emulation => tr!("Run or pause, stop, restart the C64"),
            ToolbarGroup::Stepping => {
                tr!(
                    "Step over, step into, step out, run to cursor (while a program is \
                     running)"
                )
            }
            ToolbarGroup::Drive => {
                tr!("Switch on or off, insert, eject, save the disk (requires the 1541 ROM)")
            }
            ToolbarGroup::Datasette => tr!("Insert a tape, PLAY, RECORD, STOP, rewind"),
            ToolbarGroup::Cartridge => tr!("Plug in or remove a cartridge"),
            ToolbarGroup::Video => {
                tr!("Switch the C64 between PAL and NTSC")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for g in ToolbarGroup::ALL {
            assert_eq!(ToolbarGroup::from_key(g.key()), Some(g));
        }
        assert_eq!(ToolbarGroup::from_key("nothing"), None);
    }
}
