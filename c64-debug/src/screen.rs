//! Conversion of C64 screen codes to Unicode characters, for a text preview
//! of screen memory (the real rendering goes through the VIC-II and CHARGEN).

/// Approximate character for a screen code of the upper case/graphics set,
/// and the reverse video flag (bit 7).
pub fn screen_code_to_char(code: u8) -> (char, bool) {
    let reverse = code & 0x80 != 0;
    let c = match code & 0x7f {
        0x00 => '@',
        c @ 0x01..=0x1a => (b'A' + c - 1) as char,
        0x1b => '[',
        0x1c => '£',
        0x1d => ']',
        0x1e => '↑',
        0x1f => '←',
        c @ 0x20..=0x3f => c as char,
        0x40 => '─',
        0x5b => '┼',
        0x5d => '│',
        0x60 => ' ',
        0x66 => '▒',
        // Other graphics characters: a generic symbol.
        _ => '▪',
    };
    (c, reverse)
}

/// Screen code of the character printed for a PETSCII code (upper case and
/// graphics set), `None` for a control code (`$00-$1F`, `$80-$9F`).
pub fn petscii_to_screen_code(code: u8) -> Option<u8> {
    match code {
        0x20..=0x3f => Some(code),
        0x40..=0x5f => Some(code - 0x40),
        0x60..=0x7f => Some(code - 0x20),
        0xa0..=0xbf => Some(code - 0x40),
        0xc0..=0xfe => Some(code - 0x80),
        0xff => Some(0x5e),
        _ => None,
    }
}

/// The 16 C64 colours: Colodore, computed by Philip Timmermann from the signals of the VIC-II
/// (colodore.com). Close to what VICE shows (decision 0024).
pub const PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00], // black
    [0xff, 0xff, 0xff], // white
    [0x96, 0x28, 0x2e], // red
    [0x5b, 0xd6, 0xce], // cyan
    [0x9f, 0x2d, 0xad], // purple
    [0x41, 0xb9, 0x36], // green
    [0x27, 0x24, 0xc4], // blue
    [0xef, 0xf3, 0x47], // yellow
    [0x9f, 0x48, 0x15], // orange
    [0x5e, 0x35, 0x00], // brown
    [0xda, 0x5f, 0x66], // light red
    [0x47, 0x47, 0x47], // dark grey
    [0x78, 0x78, 0x78], // grey
    [0x91, 0xff, 0x84], // light green
    [0x68, 0x64, 0xff], // light blue
    [0xae, 0xae, 0xae], // light grey
];

/// Simplified colours found in many tools, and in the pictures the IDE saved before it took
/// [`PALETTE`].
const SIMPLE_PALETTE: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00], // black
    [0xff, 0xff, 0xff], // white
    [0x88, 0x00, 0x00], // red
    [0xaa, 0xff, 0xee], // cyan
    [0xcc, 0x44, 0xcc], // purple
    [0x00, 0xcc, 0x55], // green
    [0x00, 0x00, 0xaa], // blue
    [0xee, 0xee, 0x77], // yellow
    [0xdd, 0x88, 0x55], // orange
    [0x66, 0x44, 0x00], // brown
    [0xff, 0x77, 0x77], // light red
    [0x33, 0x33, 0x33], // dark grey
    [0x77, 0x77, 0x77], // grey
    [0xaa, 0xff, 0x66], // light green
    [0x00, 0x88, 0xff], // light blue
    [0xbb, 0xbb, 0xbb], // light grey
];

/// Colour of [`PALETTE`] for one that is exactly in the simplified table, any other unchanged:
/// a picture saved with that table keeps its C64 colours, where the nearest one of the palette
/// may be another (its cyan is nearer to white).
pub fn from_simple_palette(rgb: [u8; 3]) -> [u8; 3] {
    let index = SIMPLE_PALETTE.iter().position(|&c| c == rgb);
    index.map_or(rgb, |i| PALETTE[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_reverse() {
        assert_eq!(screen_code_to_char(0x12), ('R', false));
        assert_eq!(screen_code_to_char(0x2e), ('.', false));
        assert_eq!(screen_code_to_char(0xa0), (' ', true));
        assert_eq!(screen_code_to_char(0x00), ('@', false));
    }

    #[test]
    fn petscii_codes() {
        assert_eq!(petscii_to_screen_code(b'A'), Some(0x01));
        assert_eq!(petscii_to_screen_code(b'@'), Some(0x00));
        assert_eq!(petscii_to_screen_code(b'1'), Some(0x31));
        assert_eq!(petscii_to_screen_code(0x60), Some(0x40));
        assert_eq!(petscii_to_screen_code(0xa0), Some(0x60));
        assert_eq!(petscii_to_screen_code(0xc1), Some(0x41));
        assert_eq!(petscii_to_screen_code(0xff), Some(0x5e));
        assert_eq!(petscii_to_screen_code(0x0d), None);
        assert_eq!(petscii_to_screen_code(0x93), None);
    }
}
