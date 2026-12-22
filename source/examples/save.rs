//! Run with `cargo run --example save`. No graphics required. Built for a browser, it writes to the console.
//! Each invocation loads the previous launch count, increments it, and saves again.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let result = play();
    // a native program prints the error it ends with; a page would say nothing
    #[cfg(target_arch = "wasm32")]
    if let Err(error) = &result {
        say(&format!("Could not save: {error}"));
    }
    result
}

fn play() -> Result<(), Box<dyn std::error::Error>> {
    use serde::{Deserialize, Serialize};
    use susuki::save::SaveStore;

    #[derive(Default, Serialize, Deserialize)]
    struct Progress {
        launches: u32,
    }

    let store = SaveStore::new("SusukiSaveExample")?;
    let mut progress = match store.load::<Progress>(1)? {
        Some(loaded) => {
            if loaded.recovered_from_backup {
                say("Recovered the previous save from backup.");
            }
            loaded.data
        }
        None => Progress::default(),
    };
    progress.launches += 1;
    store.save(&progress, 1)?;
    say(&format!(
        "Launch {}. Saved in {}",
        progress.launches,
        store.directory().display()
    ));
    Ok(())
}

fn say(text: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    println!("{text}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&text.into());
}
