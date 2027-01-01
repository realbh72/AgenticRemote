use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};

/// Milliseconds since 1970.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0; N];
    getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    Ok(b)
}

/// Shorten long text and say how much is missing, so nothing is hidden silently.
pub fn cut(s: &str, max: usize) -> String {
    let total = s.chars().count();
    if total <= max {
        return s.into();
    }
    let kept: String = s.chars().take(max).collect();
    format!("{kept}\n[{} more characters not shown]", total - max)
}

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_data_dir() -> PathBuf {
    let from = |v: &str| std::env::var_os(v).map(PathBuf::from);
    if cfg!(windows) {
        from("LOCALAPPDATA")
            .unwrap_or_else(home)
            .join("AgenticRemote")
    } else {
        from("XDG_DATA_HOME")
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home().join(".local/share"))
            .join("agenticremote")
    }
}

/// Create a folder that only this user can open.
pub fn private_dir(p: &Path) -> Result<()> {
    std::fs::create_dir_all(p).with_context(|| format!("could not create {}", p.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A file name that is safe on Linux and Windows and cannot leave its folder.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Long names keep their extension.
    while clean.len() > 180 {
        let middle = clean.char_indices().nth(clean.chars().count() / 2);
        clean.remove(middle.map_or(0, |(i, _)| i));
    }
    let clean = clean.trim_matches([' ', '.', '-']);
    let stem = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    match (clean.is_empty(), reserved) {
        (true, _) => "file".into(),
        (_, true) => format!("file-{clean}"),
        _ => clean.into(),
    }
}

/// A path in `dir` that does not exist yet.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut p = dir.join(name);
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_their_folder() {
        for (given, want) in [
            ("../../.bashrc", "bashrc"),
            ("C:\\Windows\\evil.exe", "evil.exe"),
            ("Café invoice £5.pdf", "Café invoice £5.pdf"),
            ("a\nb\0c.txt", "a_b_c.txt"),
            ("x.txt:Zone.Identifier", "x.txt_Zone.Identifier"),
            ("..", "file"),
            ("", "file"),
            ("nul.txt", "file-nul.txt"),
            ("-rf", "rf"),
        ] {
            assert_eq!(safe_name(given), want, "{given:?}");
        }
        let long = safe_name(&format!("{}.pdf", "é".repeat(400)));
        assert!(long.len() <= 180 && long.ends_with(".pdf"));
    }

    #[test]
    fn cutting_says_so() {
        assert_eq!(cut("héllo", 5), "héllo");
        assert_eq!(cut("héllo", 2), "hé\n[3 more characters not shown]");
    }
}
