//! Recognizes the ROM files by their contents (decision 0005): their size
//! alone does not tell a KERNAL from a BASIC. Only checksums are stored here,
//! taken from the ROM files that come with VICE.

use sha2::{Digest, Sha256};

/// What the contents of a file say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    /// A known ROM, in its place: its name.
    Expected(&'static str),
    /// A known ROM which belongs to another setting: its name.
    Misplaced(&'static str),
    /// Not in the list: modified ROM (JiffyDOS, translation…) or damaged file.
    Unknown,
}

/// SHA-256, key of `[roms]` the ROM is made for (empty: not emulated) and name.
const KNOWN: &[(&str, &str, &str)] = &[
    (
        "f585600a2e47d0224459e878184d3f4cce2665bfcce65e61732530c6d89c4269",
        "kernal",
        "C64 KERNAL 901227-01",
    ),
    (
        "675cf19a3e04bf68e41cc7a9010b353e51845ed9069db65496c52b79f1e1385f",
        "kernal",
        "C64 KERNAL 901227-02",
    ),
    (
        "83c60d47047d7beab8e5b7bf6f67f80daa088b7a6a27de0d7e016f6484042721",
        "kernal",
        "C64 KERNAL 901227-03",
    ),
    (
        "b2b430a134514af11f3ed64c0929fc5241d8436ba7b12514ec02d1b2cb2fd533",
        "kernal",
        "C64 KERNAL 901246-01",
    ),
    (
        "48af48070ec9adda79ae7f65b772c422062eb12e69214a7cf788e6947a3b4117",
        "kernal",
        "C64 KERNAL 906145-02",
    ),
    (
        "81ad3a08920f2782ab031bb3ae02789d1f5f216c3d24d262e752a2b13e9faf73",
        "kernal",
        "C64 KERNAL 251104-04",
    ),
    (
        "0a644f5e7f6ef8cb67b07e7a80f3f9a35584d9b131294c64f6e747a7e5c8a789",
        "kernal",
        "C64 KERNAL 390852-01",
    ),
    (
        "89878cea0a268734696de11c4bae593eaaa506465d2029d619c0e0cbccdfa62d",
        "basic",
        "C64 BASIC 901226-01",
    ),
    (
        "fd0d53b8480e86163ac98998976c72cc58d5dd8eb824ed7b829774e74213b420",
        "chargen",
        "C64 CHARGEN 901225-01",
    ),
    (
        "0f4a5b0f9ec0d86639ba316053e330fdd849692623a41f8de4a420fcd47c55ee",
        "chargen",
        "C64 CHARGEN 906143-02",
    ),
    (
        "d1d45afb46fd4e2b48d93ca367b889d75654a3b7acf73044e51f6d880c09369e",
        "drive1541",
        "1541 DOS 325302-01 + 901229-05",
    ),
    (
        "326c289c38753323d7e8167897447cf61ef35189d82eb8d75210ece949adda7c",
        "drive1541",
        "1541-II DOS 251968-03",
    ),
    (
        "a966e3ff6fd2db7b8f6d57e4d105c589a92e88a6705201215604ac864cc3c27f",
        "",
        "1540 DOS 325302-01 + 325303-01",
    ),
    (
        "af4e1175ec8afa6853d8d5dfa5af5b7fd3bcacc03c8a67d0e067f020ac0b423c",
        "",
        "2031 DOS 901484-03 + 901484-05",
    ),
    (
        "187554776846349896cca6b1fd23e327606d11046d4ca56c895607d798f7d84f",
        "dos1551",
        "1551 DOS 318008-01",
    ),
    (
        "a068438e6276a5a3d54cb3f0d0da74c0885b839ae501e09318885130bdbcee9f",
        "c128_kernal",
        "C128 KERNAL 315078-03",
    ),
    (
        "64ed21ad31da2840aa90eab70c6ed4731f63268a1b3c5cf85273e28d6cfa6d4d",
        "c128_kernal",
        "C128 KERNAL 318020-05",
    ),
    (
        "2222e29cd47ff5d1fdb7c2647d52400b619a0a4acbc6060ae1131afc0b3466dd",
        "c128_kernal",
        "C128 KERNAL 318034-01",
    ),
    (
        "7f3c16d39f29e99bab4036537cbc8681f71042bc001dffb5a856e8990b25aeaf",
        "c128_kernal",
        "C128 KERNAL 325172-01",
    ),
    (
        "a7fce9cbd6fd3b6eb789f27ff7235433724e1ed0a9bdd5509bdfc8e1e62204da",
        "c128_kernal",
        "C128 KERNAL (FI)",
    ),
    (
        "0f9148ceabe738ec38757df6efd41b063fbb3fc3e111b4c508aeacddd1e59e21",
        "c128_kernal",
        "C128 KERNAL (FR)",
    ),
    (
        "3c7a629a3bb9a3957825b38f6af6e84204737dd11e42ffaca3d465c511e6cd56",
        "c128_kernal",
        "C128 KERNAL (IT)",
    ),
    (
        "1a5dbdf241e1ce1719381b802dbf9b2cd14b56c02d312bceec8fe1fc566d16ec",
        "c128_kernal",
        "C128 KERNAL (NO)",
    ),
    (
        "ccb0d516219f12857fef3ae7409fff072e47b9480d7eafb5eea7e0b188c958f5",
        "c128_basic_lo",
        "C128 BASIC LO 318018-04",
    ),
    (
        "121b7c7f15f9b72e83f293f8fb3c4686730ee02359cea71d18a72c6f489cd2d7",
        "c128_basic_hi",
        "C128 BASIC HI 318019-04",
    ),
    (
        "7a6aff617e4f10323263ed48805ee7e3bce61b02c5ed409ccd8b6bb47b924dde",
        "c128_chargen",
        "C128 CHARGEN 315079-01",
    ),
    (
        "3e391b216ed62fea0ad1cfdbaba388381fcd316e87b0503372fad5e1175f361d",
        "c128_chargen",
        "C128 CHARGEN 325078-02",
    ),
    (
        "718bebcc2617817935be241deaba1fff27750f2ec3339f279a12345aef36ddea",
        "c128_chargen",
        "C128 CHARGEN 325167-02",
    ),
    (
        "89d11aa6fced573bb7de07ff711c5216a013b0d89d7bdceef5b28ffb12ca9dae",
        "c128_chargen",
        "C128 CHARGEN 325173-01D",
    ),
    (
        "ff702f8aa9c2a024d54a6f955c0b2889d884352d8b0f1fcc726100236fefbd32",
        "c128_chargen",
        "C128 CHARGEN 325181-01",
    ),
    (
        "f08d8f525b44f5cbb3f5776739fcdff737886e1813f1eb7a20aedb128db1d4a8",
        "c128_chargen",
        "C128 CHARGEN 390059-01",
    ),
    (
        "8e2cb1db9aa8083bd296a0484bf7580a96934bd9c911cb0b32f33ca4bd6c2884",
        "plus4_kernal",
        "Plus/4 KERNAL 318004-01",
    ),
    (
        "1f07270c43fc84d1556978e5bb3a6b08aa7b1253f2e46d1a452c89c972ae506b",
        "plus4_kernal",
        "Plus/4 KERNAL 318004-05",
    ),
    (
        "5c094751e8bbac217726e25e0864769aacb76f606f2ab807e10d420a5209aaf3",
        "plus4_kernal_ntsc",
        "Plus/4 KERNAL NTSC 318005-05",
    ),
    (
        "cbf0c4dec44e3e203beaf09690e5c7f859b0eca164e789884161c8cb0e596567",
        "plus4_basic",
        "Plus/4 BASIC 318006-01",
    ),
    (
        "628eb4b01b8701e6fc5bd4b7e9e6573deae47e0b0f8b150b4022596501d5131d",
        "plus4_function_lo",
        "3-PLUS-1 LO 317053-01",
    ),
    (
        "2e83bfdfd93a2d9e8adfe4bb302869a30eac12015f6b41302c9d1ed3bb83de16",
        "plus4_function_hi",
        "3-PLUS-1 HI 317054-01",
    ),
];

/// Identifies the contents of the file set for `key` of `[roms]`.
pub fn identify(key: &str, data: &[u8]) -> Identity {
    let sum: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    lookup(key, &sum)
}

fn lookup(key: &str, sum: &str) -> Identity {
    match KNOWN.iter().find(|(known, ..)| *known == sum) {
        Some((_, place, name)) if *place == key => Identity::Expected(name),
        Some((_, _, name)) => Identity::Misplaced(name),
        None => Identity::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, Check};

    const KERNAL: &str = "83c60d47047d7beab8e5b7bf6f67f80daa088b7a6a27de0d7e016f6484042721";

    #[test]
    fn the_place_of_a_known_rom_matters() {
        let name = "C64 KERNAL 901227-03";
        assert_eq!(lookup("kernal", KERNAL), Identity::Expected(name));
        assert_eq!(lookup("basic", KERNAL), Identity::Misplaced(name));
        assert_eq!(identify("kernal", &[0; 8192]), Identity::Unknown);
    }

    #[test]
    fn the_list_is_well_formed_and_covers_every_rom_setting() {
        for (i, (sum, key, name)) in KNOWN.iter().enumerate() {
            assert!(
                sum.len() == 64
                    && sum
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "{name}"
            );
            assert!(KNOWN[..i].iter().all(|k| k.0 != *sum), "{name} twice");
            assert!(
                key.is_empty() || config::fields().any(|f| f.section == "roms" && f.key == *key),
                "{name}: no setting {key}"
            );
        }
        for f in config::fields().filter(|f| f.section == "roms") {
            assert!(KNOWN.iter().any(|k| k.1 == f.key), "no ROM for {}", f.key);
        }
    }

    /// With the ROMs of the developer: recognized, and the KERNAL set as the
    /// BASIC (same size) gives a warning.
    #[test]
    fn real_roms_are_recognized() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../c64.toml");
        let values = config::read_fields(&path).unwrap_or_default();
        let find = |key| {
            config::fields()
                .zip(&values)
                .find(|(f, v)| f.key == key && std::path::Path::new(v).is_file())
        };
        let (Some((_, kernal)), Some((basic, _))) = (find("kernal"), find("basic")) else {
            eprintln!("SKIPPED: ROMs not configured in c64.toml.");
            return;
        };
        let data = std::fs::read(kernal).unwrap();
        if identify("kernal", &data) == Identity::Unknown {
            eprintln!("SKIPPED: the KERNAL of c64.toml is not an original one.");
            return;
        }
        assert!(matches!(config::check(basic, kernal), Check::Warning(_)));
    }
}
