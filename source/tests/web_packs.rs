//! Two packs loaded from one pack file, as a browser build has them (`app::web_with`): the folders are written into
//! a file with `files::write_pack`, the file is mounted, and loading gives what it gives from the disk.
//!
//! This test is alone in its file because a mounted pack takes the place of the disk for the whole process.

use std::path::{Path, PathBuf};
use susuki::{assets, files};

#[test]
fn two_packs_load_from_one_pack_file() {
    let dirs = [Path::new("assets"), Path::new("examples/lamplighter/assets")];
    let disk = assets::load_packs(&dirs, None).unwrap();

    // what `--pack` writes for a game that starts with `main_with`: of every pack its objects, sheets and sprites
    let from: Vec<PathBuf> = dirs.iter().flat_map(|d| [d.join("objects.json"), d.join("sheets"), d.join("sprites")]).collect();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("two-packs.pack");
    let count = files::write_pack(&from.iter().map(|p| p.as_path()).collect::<Vec<_>>(), &file).unwrap();
    assert!(count > 200, "{count} files packed");
    files::mount(&std::fs::read(&file).unwrap()).unwrap();
    assert!(!files::is_file(Path::new("Cargo.toml")), "from here on nothing is read from the disk");

    let packed = assets::load_packs(&dirs, None).unwrap();
    assert!(packed.defs.iter().map(|d| (&d.id, d.pack)).eq(disk.defs.iter().map(|d| (&d.id, d.pack))));
    assert_eq!(packed.def("lantern-out"), disk.def("lantern-out"));
    assert!(packed.def("lantern-out").unwrap() > packed.def("lantern").unwrap());
    assert!(packed.atlas_h == disk.atlas_h && packed.atlas == disk.atlas, "the same atlas, pixel for pixel");
    assert!(packed.sprites.atlas == disk.sprites.atlas && packed.sprites.sheets.len() == disk.sprites.sheets.len() && !packed.sprites.sheets.is_empty());
    assert_eq!(packed.blinks.len(), disk.blinks.len());
}
