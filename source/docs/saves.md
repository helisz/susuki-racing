# Saves

Games can store game-defined snapshots with `susuki::save::SaveStore`.
The store uses Serde and JSON and adds no dependencies. It is separate from `level`,
which stores authored scene layouts rather than a player's progress.

## Use it from a game

```rust,no_run
use serde::{Deserialize, Serialize};
use susuki::save::{SaveError, SaveStore};

#[derive(Serialize, Deserialize)]
struct Progress {
    area: String,
    position: [f32; 2],
    collected: Vec<String>, // Stable identifiers chosen by the game.
}

fn example() -> Result<(), SaveError> {
    const SCHEMA: u32 = 1;
    let saves = SaveStore::new("com.baylel.MyGame")?;

    if let Some(loaded) = saves.load::<Progress>(SCHEMA)? {
        if loaded.recovered_from_backup {
            // Tell the player that an earlier snapshot was recovered.
        }
        // Load the area, validate the snapshot against the current world, then
        // apply loaded.data to the game. GPU resources are rebuilt normally.
    }

    let snapshot = Progress {
        area: "north-cove".into(),
        position: [10.0, 20.0],
        collected: vec!["shell-01".into()],
    };
    saves.save(&snapshot, SCHEMA)?;
    Ok(())
}
```

Run `cargo run --example save` for a small console example: each launch restores
and increments a launch counter. It uses its own `SusukiSaveExample` directory.

The game chooses when to save: checkpoints, a timer, focus loss or an explicit
menu action. Do not rely on a normal shutdown occurring. Calls are synchronous;
for large snapshots, serialize/write away from the frame loop with one coordinated
writer. This version has no background worker or autosave scheduler.

## In a browser

The same calls work in a browser build. Each file is one entry in the page's local storage, and its
key is the path: `com.baylel.MyGame/progress.json`. What to know:

- Entries belong to the site's address. Games on one address share the storage, so give each its own
  game id. Moving a game to another address leaves its saves behind.
- Browsers allow about 5 MB for a site, and the backup counts too. A full store fails the save with
  `SaveError::Io` and leaves the earlier progress as it was.
- `SaveStore::new` returns `SaveError::DirectoryUnavailable` when the visitor has blocked site data.
  Let the game run without saving then.
- Progress goes when the visitor clears site data or closes a private window, and the browser may
  clear it by itself on a site that is not visited for a while.
- Two tabs of one game share a slot, and the last to save wins.
- Save at checkpoints. A closed tab gives a game no reliable last moment to save in.

## Default locations

`SaveStore::new(game_id)` selects a directory without creating it. The first save
creates it. Keep the game id stable between releases; it must start with an ASCII
letter or digit and otherwise contain only ASCII letters, digits, `.`, `_` or `-`.
Do not use platform-reserved filenames (for example `CON` on Windows).

| Platform | Game directory |
| --- | --- |
| macOS | `$HOME/Library/Application Support/<game_id>` |
| Windows | `%APPDATA%/<game_id>` |
| Linux | `$XDG_DATA_HOME/<game_id>`, or `$HOME/.local/share/<game_id>` |
| Browser | local storage keys under `<game_id>/` |

Relative or empty environment paths are ignored. Missing required environment
values return `SaveError::DirectoryUnavailable`; other native operating systems
also require an explicit directory. Use `SaveStore::from_directory(path)` for a
portable build, a platform-provided path, or isolated tests. `directory()` exposes
the selected directory. An explicit directory belongs to one game and one slot.

## Slot, format and recovery

There is one slot: `progress.json`, with the previous readable snapshot in
`progress.backup.json`. Each JSON file contains:

```json
{
  "format_version": 1,
  "schema_version": 1,
  "data": { "area": "north-cove", "position": [10.0, 20.0], "collected": [] }
}
```

`format_version` belongs to the engine; `schema_version` belongs to the game.
`save` requires `Serialize + DeserializeOwned` and verifies that the new JSON can
be read back as the same type before touching files. Games still validate semantic
rules (bounds, ids, legal progress): JSON deserialization alone cannot check them.

A save writes a unique temporary file in the same directory, syncs and closes it,
then renames it over the destination. A readable primary is backed up before the
new primary is installed. A failed backup write stops the save and preserves the
primary. A damaged primary never replaces a readable backup. Temporary files left
by a terminated process are ignored; normal error paths clean up their own files.

`load` returns `Ok(None)` only if both primary and backup are absent. A missing,
malformed or type-invalid primary can recover the backup, reported through
`LoadedSave::recovered_from_backup`. Loading does not rewrite either file. If no
readable copy exists, return an error to the player instead of silently starting
a new game. After recovery, the game can save its restored snapshot normally.

I/O failures and unsupported format/schema versions are returned directly, without
falling back to older progress. Saves also refuse to replace an incompatible
primary, or an incompatible backup when it is the only potential recovery copy.
An error never means the game should automatically erase progress.

`delete()` explicitly removes the unreadable copies, the backup and the primary. Missing files are harmless;
other errors are reported. Deletion is not a transaction: if removal fails partway,
report failure and retry rather than assuming a fresh slot.

### Saves that cannot be read

Before a save replaces a primary or backup that cannot be read as the game's type, it copies that
file to `progress.unreadable-1.json` (up to `-5`; after that the fifth is replaced). The usual cause
is not damage: it is a release that changed the fields without raising the schema number, which makes
good progress look broken. The copy lets a fixed release, or a person, get it back. The store never
loads these copies itself. If a copy cannot be written, the save stops and changes nothing.

## Updating a game's schema

Increment the schema number for incompatible changes. This first version detects
mismatches; it does not run migrations. To migrate, explicitly load the supported
older schema into its old Rust type, convert and validate it, then preserve/export
the old files before deleting the old slot and saving the new schema. Do not catch
all load errors and overwrite the slot with a default snapshot.

## Boundaries

The store is single-writer: coordinate all writes, loads and deletes, including
across processes. There is no process lock or concurrent-writer guarantee. The
same-directory rename protects against partial writes under normal local
filesystem semantics; it does not promise durability through power loss, guarantee
network/cloud filesystem behavior, or detect a valid JSON file whose values were
manually changed. There is no checksum, encryption or anti-cheat mechanism.

No example game saves anything yet.
