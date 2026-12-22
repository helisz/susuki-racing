#![cfg(not(target_arch = "wasm32"))]

use serde::{Deserialize, Serialize};
use susuki::save::{SaveError, SaveStore};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct TestDirectory(PathBuf);
impl TestDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "susuki-save-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn store(&self) -> SaveStore {
        SaveStore::from_directory(self.0.join("game"))
    }
}
impl Drop for TestDirectory {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Progress {
    area: String,
    position: [f32; 2],
    collected: Vec<String>,
}
fn progress(n: u32) -> Progress {
    Progress {
        area: format!("cove-{n}"),
        position: [1.5, -2.0],
        collected: vec!["shell".into()],
    }
}
fn primary(store: &SaveStore) -> PathBuf {
    store.directory().join("progress.json")
}
fn backup(store: &SaveStore) -> PathBuf {
    store.directory().join("progress.backup.json")
}
fn change_json(path: &std::path::Path, field: &str, value: serde_json::Value) {
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    data[field] = value;
    fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
}

#[test]
fn missing_slot_and_delete_do_not_create_a_directory() {
    let dir = TestDirectory::new();
    let store = dir.store();
    assert!(store.load::<Progress>(1).unwrap().is_none());
    store.delete().unwrap();
    assert!(!store.directory().exists());
}

#[test]
fn snapshot_round_trip_survives_a_new_store() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 7).unwrap();
    let reopened = SaveStore::from_directory(store.directory());
    let loaded = reopened.load::<Progress>(7).unwrap().unwrap();
    assert_eq!(loaded.data, progress(1));
    assert!(!loaded.recovered_from_backup);
    let file: serde_json::Value =
        serde_json::from_slice(&fs::read(primary(&store)).unwrap()).unwrap();
    assert_eq!(file["format_version"], 1);
    assert_eq!(file["schema_version"], 7);
}

#[test]
fn successive_saves_replace_primary_and_keep_previous_snapshot() {
    let dir = TestDirectory::new();
    let store = dir.store();
    for n in 1..=3 {
        store.save(&progress(n), 1).unwrap();
    }
    assert_eq!(
        store.load::<Progress>(1).unwrap().unwrap().data,
        progress(3)
    );
    fs::write(primary(&store), b"interrupted JSON").unwrap();
    let recovered = store.load::<Progress>(1).unwrap().unwrap();
    assert_eq!(recovered.data, progress(2));
    assert!(recovered.recovered_from_backup);
}

#[test]
fn missing_primary_can_recover_backup() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    fs::remove_file(primary(&store)).unwrap();
    let recovered = store.load::<Progress>(1).unwrap().unwrap();
    assert!(recovered.recovered_from_backup);
    assert_eq!(recovered.data, progress(1));
}

#[test]
fn recovery_does_not_destroy_or_silently_repair_files() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    fs::write(primary(&store), b"broken").unwrap();
    assert!(
        store
            .load::<Progress>(1)
            .unwrap()
            .unwrap()
            .recovered_from_backup
    );
    assert_eq!(fs::read(primary(&store)).unwrap(), b"broken");
    store.save(&progress(3), 1).unwrap();
    assert_eq!(
        store.load::<Progress>(1).unwrap().unwrap().data,
        progress(3)
    );
    fs::write(primary(&store), b"broken again").unwrap();
    assert_eq!(
        store.load::<Progress>(1).unwrap().unwrap().data,
        progress(1)
    );
}

#[test]
fn corrupt_only_save_is_an_error_not_a_new_game() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    fs::write(primary(&store), b"{").unwrap();
    assert!(matches!(
        store.load::<Progress>(1),
        Err(SaveError::Json { .. })
    ));
}

#[test]
fn two_corrupt_files_are_reported() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    fs::write(primary(&store), b"{").unwrap();
    fs::write(backup(&store), b"{").unwrap();
    assert!(matches!(
        store.load::<Progress>(1),
        Err(SaveError::Json { .. })
    ));
}

#[test]
fn wrong_game_fields_recover_previous_snapshot() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    change_json(&primary(&store), "data", serde_json::json!({"area": 42}));
    let loaded = store.load::<Progress>(1).unwrap().unwrap();
    assert!(loaded.recovered_from_backup);
    assert_eq!(loaded.data, progress(1));
}

#[test]
fn schema_mismatch_does_not_fall_back_or_overwrite() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    change_json(&primary(&store), "schema_version", serde_json::json!(2));
    change_json(
        &primary(&store),
        "data",
        serde_json::json!({"new_fields": true}),
    );
    let before = fs::read(primary(&store)).unwrap();
    let before_backup = fs::read(backup(&store)).unwrap();
    assert!(matches!(
        store.load::<Progress>(1),
        Err(SaveError::SchemaVersion {
            expected: 1,
            found: 2
        })
    ));
    assert!(matches!(
        store.save(&progress(3), 1),
        Err(SaveError::SchemaVersion { .. })
    ));
    assert_eq!(fs::read(primary(&store)).unwrap(), before);
    assert_eq!(fs::read(backup(&store)).unwrap(), before_backup);
}

#[test]
fn unknown_envelope_version_is_preserved() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    change_json(&primary(&store), "format_version", serde_json::json!(99));
    assert!(matches!(
        store.load::<Progress>(1),
        Err(SaveError::FormatVersion {
            expected: 1,
            found: 99
        })
    ));
    assert!(matches!(
        store.save(&progress(2), 1),
        Err(SaveError::FormatVersion { .. })
    ));
}

#[test]
fn incompatible_backup_is_preserved_when_primary_is_damaged_or_missing() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    change_json(&backup(&store), "schema_version", serde_json::json!(2));
    let before = fs::read(backup(&store)).unwrap();
    for damaged in [true, false] {
        if damaged {
            fs::write(primary(&store), b"{").unwrap();
        } else {
            fs::remove_file(primary(&store)).unwrap();
        }
        assert!(matches!(
            store.save(&progress(3), 1),
            Err(SaveError::SchemaVersion { .. })
        ));
        assert!(matches!(
            store.load::<Progress>(1),
            Err(SaveError::SchemaVersion { .. })
        ));
        assert_eq!(fs::read(backup(&store)).unwrap(), before);
    }
}

#[test]
fn io_error_is_reported_without_fallback_or_changes() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    let before = fs::read(backup(&store)).unwrap();
    fs::remove_file(primary(&store)).unwrap();
    fs::create_dir(primary(&store)).unwrap();
    assert!(matches!(
        store.load::<Progress>(1),
        Err(SaveError::Io { .. })
    ));
    assert!(matches!(
        store.save(&progress(3), 1),
        Err(SaveError::Io { .. })
    ));
    assert_eq!(fs::read(backup(&store)).unwrap(), before);
}

#[test]
fn failed_backup_write_preserves_primary_and_cleans_temporary_file() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    fs::create_dir(backup(&store)).unwrap();
    let before = fs::read(primary(&store)).unwrap();
    assert!(matches!(
        store.save(&progress(2), 1),
        Err(SaveError::Io { .. })
    ));
    assert_eq!(fs::read(primary(&store)).unwrap(), before);
    assert_eq!(fs::read_dir(store.directory()).unwrap().count(), 2);
}

#[test]
fn delete_removes_both_copies_and_can_be_repeated() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    store.delete().unwrap();
    store.delete().unwrap();
    assert!(store.load::<Progress>(1).unwrap().is_none());
    assert_eq!(fs::read_dir(store.directory()).unwrap().count(), 0);
}

#[test]
fn delete_failure_is_reported() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    fs::create_dir(backup(&store)).unwrap();
    assert!(matches!(store.delete(), Err(SaveError::Io { .. })));
    assert!(primary(&store).exists());
}

#[test]
fn unrestoreable_new_snapshot_leaves_existing_save_untouched() {
    #[derive(Serialize, Deserialize)]
    struct FloatSave {
        value: f64,
    }
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&FloatSave { value: 1.0 }, 1).unwrap();
    let before = fs::read(primary(&store)).unwrap();
    assert!(matches!(
        store.save(&FloatSave { value: f64::NAN }, 1),
        Err(SaveError::Json { .. })
    ));
    assert_eq!(fs::read(primary(&store)).unwrap(), before);
    assert!(!backup(&store).exists());
}

#[test]
fn rejects_path_components_as_game_ids() {
    for id in [
        "",
        ".",
        "..",
        "../game",
        "/game",
        "C:\\game",
        "game/name",
        "game\\name",
        ".hidden",
    ] {
        assert!(
            matches!(SaveStore::new(id), Err(SaveError::InvalidGameId)),
            "{id}"
        );
    }
    assert!(SaveStore::new("com.baylel.My-Game_1").is_ok());
}

#[test]
fn stale_temporary_files_are_ignored() {
    let dir = TestDirectory::new();
    let store = dir.store();
    fs::create_dir_all(store.directory()).unwrap();
    fs::write(store.directory().join("progress.tmp-abandoned"), b"{").unwrap();
    assert!(store.load::<Progress>(1).unwrap().is_none());
    store.save(&progress(1), 1).unwrap();
    assert_eq!(
        store.load::<Progress>(1).unwrap().unwrap().data,
        progress(1)
    );
}

fn unreadable(store: &SaveStore, n: u32) -> PathBuf {
    store
        .directory()
        .join(format!("progress.unreadable-{n}.json"))
}

#[test]
fn changed_fields_without_a_new_schema_do_not_lose_progress() {
    #[derive(Serialize, Deserialize)]
    struct Renamed {
        zone: String,
    }
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    store.save(&progress(2), 1).unwrap();
    let (newest, older) = (
        fs::read(primary(&store)).unwrap(),
        fs::read(backup(&store)).unwrap(),
    );
    let new = Renamed { zone: "cove".into() };
    store.save(&new, 1).unwrap();
    assert_eq!(fs::read(unreadable(&store, 1)).unwrap(), newest);
    assert_eq!(fs::read(backup(&store)).unwrap(), older);
    // the second save needs the backup's place
    store.save(&new, 1).unwrap();
    assert_eq!(fs::read(unreadable(&store, 2)).unwrap(), older);
    store.save(&new, 1).unwrap();
    assert!(!unreadable(&store, 3).exists());
}

#[test]
fn unreadable_copies_are_limited_and_not_repeated() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    for n in [1, 1, 2, 3, 4, 5, 6, 7] {
        fs::write(primary(&store), format!("broken {n}")).unwrap();
        store.save(&progress(n), 1).unwrap();
    }
    for (n, text) in [(1, 1), (2, 2), (3, 3), (4, 4), (5, 7)] {
        assert_eq!(
            fs::read_to_string(unreadable(&store, n)).unwrap(),
            format!("broken {text}")
        );
    }
    assert!(!unreadable(&store, 6).exists());
    store.delete().unwrap();
    assert_eq!(fs::read_dir(store.directory()).unwrap().count(), 0);
}

#[test]
fn a_copy_that_cannot_be_written_stops_the_save() {
    let dir = TestDirectory::new();
    let store = dir.store();
    store.save(&progress(1), 1).unwrap();
    fs::write(primary(&store), b"broken").unwrap();
    fs::create_dir(unreadable(&store, 1)).unwrap();
    assert!(matches!(
        store.save(&progress(2), 1),
        Err(SaveError::Io { .. })
    ));
    assert_eq!(fs::read(primary(&store)).unwrap(), b"broken");
}
