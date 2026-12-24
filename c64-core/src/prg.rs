//! PRG files: a two-byte load address followed by the data.

use c64_i18n::tr;

/// Splits a PRG into (load address, data).
pub fn parse(bytes: &[u8]) -> Result<(u16, &[u8]), String> {
    if bytes.len() < 3 {
        return Err(tr!("PRG file too short.").into());
    }
    let addr = u16::from_le_bytes([bytes[0], bytes[1]]);
    let data = &bytes[2..];
    if addr as usize + data.len() > 0x10000 {
        return Err(tr!(
            "The PRG goes past the end of memory ({addr} + {len} bytes).",
            addr = format!("${addr:04X}"),
            len = data.len()
        ));
    }
    Ok((addr, data))
}

/// Looks for a BASIC "SYS nnnn" line at the start of the program (KickAss
/// `BasicUpstart` stub) and returns the called address.
pub fn find_sys_address(mem: &[u8], basic_start: u16) -> Option<u16> {
    const TOKEN_SYS: u8 = 0x9e;
    let start = basic_start as usize;
    // Pointer to the next line (2 bytes), line number (2 bytes).
    let line = mem.get(start + 4..start + 64)?;
    let rest = line.strip_prefix(&[TOKEN_SYS])?;
    let digits: String = rest
        .iter()
        .skip_while(|b| **b == b' ' || **b == b'(')
        .take_while(|b| b.is_ascii_digit())
        .map(|b| *b as char)
        .collect();
    digits
        .parse::<u32>()
        .ok()
        .and_then(|n| u16::try_from(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_prg() {
        let (addr, data) = parse(&[0x01, 0x08, 0xaa, 0xbb]).unwrap();
        assert_eq!(addr, 0x0801);
        assert_eq!(data, &[0xaa, 0xbb]);
        assert!(parse(&[0x01]).is_err());
        assert!(parse(&[0xff, 0xff, 1, 2]).is_err());
    }

    #[test]
    fn sys_line() {
        // 10 SYS2064 (stub produced by BasicUpstart2)
        let mut mem = vec![0u8; 0x10000];
        let stub = [
            0x0c, 0x08, 0x0a, 0x00, 0x9e, b'2', b'0', b'6', b'4', 0, 0, 0,
        ];
        mem[0x0801..0x0801 + stub.len()].copy_from_slice(&stub);
        assert_eq!(find_sys_address(&mem, 0x0801), Some(2064));
        mem[0x0805] = 0x99; // PRINT
        assert_eq!(find_sys_address(&mem, 0x0801), None);
    }
}
