//! Save storage: one versioned JSON progress slot per game, in files on native targets and in
//! the page's local storage in a browser.
//!
//! Games own their snapshots and restore logic. This module only stores them; it does not
//! serialize a running scene or schedule autosaves.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

const FORMAT_VERSION: u32 = 1;
/// How many different unreadable saves are kept; after that the last one is replaced.
const UNREADABLE_COPIES: u32 = 5;

/// Errors never cause a save to be deleted or silently replaced with a new game.
#[derive(Debug)]
pub enum SaveError {
    InvalidGameId,
    DirectoryUnavailable,
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    FormatVersion {
        expected: u32,
        found: u32,
    },
    SchemaVersion {
        expected: u32,
        found: u32,
    },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGameId => write!(f, "game id must start with an ASCII letter or digit and contain only ASCII letters, digits, '.', '_' or '-'"),
            Self::DirectoryUnavailable => write!(f, "no place to save: the application data directory or the browser's storage is unavailable"),
            Self::Io { path, source } => write!(f, "save I/O at {}: {source}", path.display()),
            Self::Json { path, source } => write!(f, "save JSON at {}: {source}", path.display()),
            Self::FormatVersion { expected, found } => write!(f, "save format version {found}; expected {expected}"),
            Self::SchemaVersion { expected, found } => write!(f, "game save schema version {found}; expected {expected}"),
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Json { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// A recovered backup is reported so the game can tell the player.
#[derive(Debug)]
pub struct LoadedSave<T> {
    pub data: T,
    pub recovered_from_backup: bool,
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    format_version: u32,
    schema_version: u32,
    data: T,
}

/// A synchronous, single-writer store. Keep one writer per game save directory.
///
/// Files are `progress.json` and `progress.backup.json`, and `progress.unreadable-N.json` for
/// saves that could not be read when they were about to be replaced. A successful save syncs
/// its temporary file before replacing the primary. This protects against interrupted
/// writes, but is not a guarantee against hardware failure or loss of power.
///
/// In a browser each file is one local storage entry, with the same path as its key.
#[derive(Debug)]
pub struct SaveStore {
    directory: PathBuf,
}

impl SaveStore {
    /// Select the OS application data directory without creating files:
    /// macOS: `$HOME/Library/Application Support/<game_id>`;
    /// Windows: `%APPDATA%/<game_id>`;
    /// Linux: `$XDG_DATA_HOME/<game_id>` or `$HOME/.local/share/<game_id>`;
    /// browser: local storage keys that start with `<game_id>/`.
    ///
    /// The id is a single safe path component. Reuse it across game updates.
    pub fn new(game_id: &str) -> Result<Self, SaveError> {
        validate_id(game_id)?;
        Ok(Self::from_directory(disk::root()?.join(game_id)))
    }

    /// Use an explicit game-specific directory (also useful for tests and portable builds).
    /// No filesystem access occurs until save, load or delete. In a browser this is the start
    /// of the local storage keys.
    pub fn from_directory(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Write a snapshot, preserving the previous readable snapshot as a backup.
    ///
    /// The new snapshot must decode as `T`. An existing file that does not is copied to
    /// `progress.unreadable-N.json` before it is replaced, and an unreadable primary never
    /// replaces the backup. Incompatible versions and I/O errors stop the write. The game must explicitly migrate or delete an old save.
    pub fn save<T: Serialize + DeserializeOwned>(
        &self,
        data: &T,
        schema_version: u32,
    ) -> Result<(), SaveError> {
        let primary = self.primary();
        let bytes = serde_json::to_vec_pretty(&Envelope {
            format_version: FORMAT_VERSION,
            schema_version,
            data,
        })
        .map_err(|source| SaveError::Json {
            path: primary.clone(),
            source,
        })?;
        // Reject snapshots that serialize but cannot be restored (for example NaN -> null).
        decode::<T>(&bytes, &primary, schema_version)?;
        let previous = match read::<T>(&primary, schema_version) {
            Ok(Some((_, bytes))) => Some(bytes),
            Ok(None) | Err(SaveError::Json { .. }) => None,
            Err(error) => return Err(error),
        };
        // Even if the primary is absent or damaged, do not overwrite an incompatible
        // backup: it may be the only remaining copy of another version's progress.
        if previous.is_none() {
            match read::<T>(&self.backup(), schema_version) {
                Ok(_) | Err(SaveError::Json { .. }) => {}
                Err(error) => return Err(error),
            }
        }
        disk::prepare(&self.directory).map_err(|source| SaveError::Io {
            path: self.directory.clone(),
            source,
        })?;
        if let Some(previous) = previous {
            self.keep_unreadable::<T>(&self.backup(), schema_version)?;
            replace(&self.backup(), &previous)?;
        } else {
            self.keep_unreadable::<T>(&primary, schema_version)?;
        }
        replace(&primary, &bytes)
    }

    /// Copy a file that is about to be replaced but cannot be read. It may be damaged, but it
    /// may also be good progress whose fields changed without a new schema version.
    fn keep_unreadable<T: DeserializeOwned>(
        &self,
        path: &Path,
        schema_version: u32,
    ) -> Result<(), SaveError> {
        if !matches!(read::<T>(path, schema_version), Err(SaveError::Json { .. })) {
            return Ok(());
        }
        let Some(bytes) = read_bytes(path)?.filter(|bytes| !bytes.is_empty()) else {
            return Ok(());
        };
        for n in 1..=UNREADABLE_COPIES {
            match read_bytes(&self.unreadable(n))? {
                Some(kept) if kept == bytes => return Ok(()),
                Some(_) if n < UNREADABLE_COPIES => {}
                _ => return replace(&self.unreadable(n), &bytes),
            }
        }
        Ok(())
    }

    /// Load the primary, or recover from a backup if the primary is missing or damaged.
    /// Returns `None` only when neither file exists. Version mismatches and permission
    /// errors are returned directly; they never silently roll progress back.
    pub fn load<T: DeserializeOwned>(
        &self,
        schema_version: u32,
    ) -> Result<Option<LoadedSave<T>>, SaveError> {
        let primary = match read::<T>(&self.primary(), schema_version) {
            Ok(Some((data, _))) => {
                return Ok(Some(LoadedSave {
                    data,
                    recovered_from_backup: false,
                }))
            }
            Ok(None) => None,
            Err(error @ SaveError::Json { .. }) => Some(error),
            Err(error) => return Err(error),
        };
        match read::<T>(&self.backup(), schema_version)? {
            Some((data, _)) => Ok(Some(LoadedSave {
                data,
                recovered_from_backup: true,
            })),
            None => match primary {
                Some(error) => Err(error),
                None => Ok(None),
            },
        }
    }

    /// Explicitly erase the slot: both files and any unreadable copies. A missing file is
    /// harmless. If deletion fails, report it; the caller must not treat an unsuccessful
    /// delete as a fresh start. The primary is removed last so a failed delete cannot
    /// resurrect the backup.
    pub fn delete(&self) -> Result<(), SaveError> {
        let unreadable = (1..=UNREADABLE_COPIES).map(|n| self.unreadable(n));
        for path in unreadable.chain([self.backup(), self.primary()]) {
            match disk::remove(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(SaveError::Io { path, source }),
            }
        }
        Ok(())
    }

    fn primary(&self) -> PathBuf {
        self.directory.join("progress.json")
    }
    fn backup(&self) -> PathBuf {
        self.directory.join("progress.backup.json")
    }
    fn unreadable(&self, n: u32) -> PathBuf {
        self.directory.join(format!("progress.unreadable-{n}.json"))
    }
}

fn validate_id(id: &str) -> Result<(), SaveError> {
    if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(SaveError::InvalidGameId);
    }
    Ok(())
}

fn decode<T: DeserializeOwned>(
    bytes: &[u8],
    path: &Path,
    schema_version: u32,
) -> Result<T, SaveError> {
    let json = |source| SaveError::Json {
        path: path.to_owned(),
        source,
    };
    // Read versions before interpreting game fields, including for newer schemas.
    let envelope: Envelope<serde_json::Value> = serde_json::from_slice(bytes).map_err(json)?;
    if envelope.format_version != FORMAT_VERSION {
        return Err(SaveError::FormatVersion {
            expected: FORMAT_VERSION,
            found: envelope.format_version,
        });
    }
    if envelope.schema_version != schema_version {
        return Err(SaveError::SchemaVersion {
            expected: schema_version,
            found: envelope.schema_version,
        });
    }
    serde_json::from_value(envelope.data).map_err(json)
}

fn read<T: DeserializeOwned>(
    path: &Path,
    schema_version: u32,
) -> Result<Option<(T, Vec<u8>)>, SaveError> {
    match read_bytes(path)? {
        Some(bytes) => Ok(Some((decode(&bytes, path, schema_version)?, bytes))),
        None => Ok(None),
    }
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, SaveError> {
    match disk::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(SaveError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

fn replace(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    disk::replace(path, bytes).map_err(|source| SaveError::Io {
        path: path.to_owned(),
        source,
    })
}

/// Where the bytes go on a native target: files.
#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::SaveError;
    use std::{
        env, fs,
        io::{self, Write},
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    fn absolute_env(name: &str) -> Option<PathBuf> {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }

    pub fn root() -> Result<PathBuf, SaveError> {
        #[cfg(target_os = "macos")]
        let root = absolute_env("HOME").map(|p| p.join("Library/Application Support"));
        #[cfg(target_os = "windows")]
        let root = absolute_env("APPDATA");
        #[cfg(target_os = "linux")]
        let root = absolute_env("XDG_DATA_HOME")
            .or_else(|| absolute_env("HOME").map(|p| p.join(".local/share")));
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        let root: Option<PathBuf> = None;
        root.ok_or(SaveError::DirectoryUnavailable)
    }

    pub fn prepare(directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)
    }

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    pub fn remove(path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    // Each temporary file is created exclusively in the destination directory. Stale files
    // from an interrupted run are never loaded. Drop removes this run's temp on error.
    struct Temporary(PathBuf);
    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let (temporary, mut file) = loop {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let temp = path.with_extension(format!("tmp-{}-{id}", std::process::id()));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => break (Temporary(temp), file),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary.0, path)
    }
}

/// Where the bytes go in a browser: the page's local storage, one entry per file. An entry is
/// replaced whole or not at all, so no temporary is needed.
#[cfg(target_arch = "wasm32")]
mod disk {
    use super::SaveError;
    use std::{
        io,
        path::{Path, PathBuf},
    };
    use wasm_bindgen::JsValue;

    fn error(value: JsValue) -> io::Error {
        // shown as "JsValue(Name: message", with the stack on the lines after it
        let text = format!("{value:?}");
        let line = text.lines().next().unwrap_or_default();
        io::Error::other(format!("browser storage: {}", line.trim_start_matches("JsValue(")))
    }

    /// Asking for it throws when the visitor has blocked site data.
    fn storage() -> io::Result<web_sys::Storage> {
        web_sys::window()
            .ok_or_else(|| io::Error::other("browser storage: no window"))?
            .local_storage()
            .map_err(error)?
            .ok_or_else(|| io::Error::other("browser storage is unavailable"))
    }

    fn key(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    pub fn root() -> Result<PathBuf, SaveError> {
        storage()
            .map(|_| PathBuf::new())
            .map_err(|_| SaveError::DirectoryUnavailable)
    }

    pub fn prepare(_directory: &Path) -> io::Result<()> {
        Ok(())
    }

    pub fn read(path: &Path) -> io::Result<Vec<u8>> {
        match storage()?.get_item(&key(path)).map_err(error)? {
            Some(text) => Ok(text.into_bytes()),
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }

    pub fn remove(path: &Path) -> io::Result<()> {
        storage()?.remove_item(&key(path)).map_err(error)
    }

    pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
        // what is written is always text: new JSON, or what was read from here before
        let text = std::str::from_utf8(bytes).map_err(io::Error::other)?;
        storage()?.set_item(&key(path), text).map_err(error)
    }
}
