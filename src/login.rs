//! A saved iCloud login from a file (PowerShell's Export-Clixml). The file is only read, never changed.
use crate::events::{self, Account, Kind};
use std::path::Path;

/// Text saved by Windows programs: UTF-16 LE or UTF-8, with or without BOM
fn decode(b: &[u8]) -> String {
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return String::from_utf16_lossy(&rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
    }
    String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).into_owned()
}

/// (login, encrypted password) from an Export-Clixml file
fn credential(xml: &str) -> Option<(String, Vec<u8>)> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let prop = |n: &str| doc.descendants().find(|x| x.attribute("N") == Some(n)).and_then(|x| x.text()).map(str::trim);
    let hex = prop("Password")?;
    let blob = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect::<Option<Vec<_>>>()?;
    Some((prop("UserName")?.to_string(), blob))
}

/// (login, password). The file works only on the Windows account that saved it.
fn read(file: &Path) -> Option<(String, String)> {
    // a login is small; a big file is something else
    if std::fs::metadata(file).ok()?.len() > 100_000 {
        return None;
    }
    let (user, blob) = credential(&decode(&std::fs::read(file).ok()?))?;
    let b = events::crypt(&blob, false)?;
    let password = String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok()?;
    Some((user, password)).filter(|(u, p)| !u.is_empty() && !p.is_empty())
}

/// Connects the iCloud account from the file
pub fn connect(file: &str, name: String) -> Result<(), String> {
    let (user, password) = read(Path::new(file)).ok_or("W tym pliku nie ma logowania, które da się odczytać na tym komputerze")?;
    let a = Account { id: String::new(), kind: Kind::Icloud, name, color: String::new(), server: String::new(), user, file: String::new(), all: false };
    if events::has(&a, "") {
        return Err("To konto iCloud jest już podpięte".into());
    }
    events::connect(a, &password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_from_a_file() {
        let secret: Vec<u8> = "hasło-próbne".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let hex: String = events::crypt(&secret, true).unwrap().iter().map(|b| format!("{b:02x}")).collect();
        let xml = format!("<Objs xmlns=\"x\"><Obj><Props><S N=\"UserName\">a@b.pl</S><SS N=\"Password\">{hex}</SS></Props></Obj></Objs>");
        let f = std::env::temp_dir().join(format!("docko-login-{}.xml", std::process::id()));
        std::fs::write(&f, [0xFF, 0xFE].into_iter().chain(xml.encode_utf16().flat_map(u16::to_le_bytes)).collect::<Vec<u8>>()).unwrap();
        let r = read(&f);
        std::fs::write(&f, xml.replace(&hex[..8], "00000000")).unwrap();
        let bad = read(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(r, Some(("a@b.pl".into(), "hasło-próbne".into())));
        assert_eq!(bad, None);
    }
}
