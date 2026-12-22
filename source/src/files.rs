//! Where the engine reads its files from: the disk, or a pack held in memory. A browser has no disk, so a browser
//! build carries its assets and levels as one pack (`write_pack` makes it, `mount` opens it) and everything that
//! loads through `read` works the same in both.
//!
//! A pack is: the number of files (u32), then for each its name's length (u32), its name with `/` between folders,
//! its length (u32) and its bytes. All numbers little-endian.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

fn mounted() -> &'static RwLock<Option<HashMap<String, Vec<u8>>>> {
    static PACK: OnceLock<RwLock<Option<HashMap<String, Vec<u8>>>>> = OnceLock::new();
    PACK.get_or_init(|| RwLock::new(None))
}

/// A path as a pack names it: `/` between folders, no `./` in front.
fn name(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    s.trim_start_matches("./").to_string()
}

/// From now on every `read` comes from this pack and never from the disk.
pub fn mount(pack: &[u8]) -> Result<(), String> {
    let short = || "the pack is cut short".to_string();
    let mut at = 0usize;
    let number = |at: &mut usize| -> Result<usize, String> {
        let b = pack.get(*at..*at + 4).ok_or_else(short)?;
        *at += 4;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    let mut files = HashMap::new();
    for _ in 0..number(&mut at)? {
        let n = number(&mut at)?;
        let file = String::from_utf8(pack.get(at..at + n).ok_or_else(short)?.to_vec()).map_err(|e| e.to_string())?;
        at += n;
        let n = number(&mut at)?;
        files.insert(file, pack.get(at..at + n).ok_or_else(short)?.to_vec());
        at += n;
    }
    *mounted().write().map_err(|e| e.to_string())? = Some(files);
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    if let Some(files) = mounted().read().map_err(|e| e.to_string())?.as_ref() {
        return files.get(&name(path)).cloned().ok_or_else(|| format!("{}: not in the pack", path.display()));
    }
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn read_text(path: &Path) -> Result<String, String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn is_file(path: &Path) -> bool {
    match mounted().read().ok().as_ref().and_then(|m| m.as_ref()) {
        Some(files) => files.contains_key(&name(path)),
        None => path.is_file(),
    }
}

/// Writes every file under the folders (and every file) in `from` into one pack at `to`, each under the path it
/// was found by. Returns how many files went in.
pub fn write_pack(from: &[&Path], to: &Path) -> Result<usize, String> {
    fn gather(path: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
        if path.is_dir() {
            let mut inside: Vec<_> = std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            inside.sort();
            for p in inside {
                gather(&p, out)?;
            }
        } else if path.is_file() {
            out.push(path.to_path_buf());
        }
        Ok(())
    }
    let mut files = Vec::new();
    for path in from {
        gather(path, &mut files)?;
    }
    let mut pack = (files.len() as u32).to_le_bytes().to_vec();
    for path in &files {
        let (file, bytes) = (name(path), std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?);
        pack.extend((file.len() as u32).to_le_bytes());
        pack.extend(file.as_bytes());
        pack.extend((bytes.len() as u32).to_le_bytes());
        pack.extend(bytes);
    }
    if let Some(dir) = to.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(to, pack).map_err(|e| format!("{}: {e}", to.display()))?;
    Ok(files.len())
}
