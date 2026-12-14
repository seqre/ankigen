//! Watch card sources for changes, for `ankigen preview --serve`.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use notify_debouncer_mini::notify::RecursiveMode;
use notify_debouncer_mini::{DebouncedEventBatch, new_debouncer};

use crate::error::{AnkigenError, Result};
use crate::pipeline::{has_card_ext, is_media_ext};

/// Editors save in bursts (write a temp file, rename it over, touch it); one
/// change is reported once they settle.
const SETTLE: Duration = Duration::from_millis(150);

/// Call `on_change` whenever a card or media file under `paths` changes. Runs
/// until the watcher fails.
pub fn watch(paths: &[PathBuf], mut on_change: impl FnMut()) -> Result<()> {
    let fail = |e: notify_debouncer_mini::notify::Error| AnkigenError::Io(format!("watching: {e}"));
    let (tx, rx) = mpsc::channel();
    let mut debouncer = new_debouncer(SETTLE, tx).map_err(fail)?;
    for path in paths {
        // A file is watched through its directory: saving often replaces the
        // file, which would end a watch on the file itself.
        let (target, mode) = if path.is_dir() {
            (path.as_path(), RecursiveMode::Recursive)
        } else {
            let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
            (dir.unwrap_or(Path::new(".")), RecursiveMode::NonRecursive)
        };
        debouncer.watcher().watch(target, mode).map_err(fail)?;
    }
    for batch in rx {
        match batch {
            Ok(DebouncedEventBatch::Events(events)) => {
                if events.iter().any(|e| relevant(&e.path)) {
                    on_change();
                }
            }
            // Events were missed: re-read everything.
            Ok(_) => on_change(),
            Err(e) => eprintln!("watching: {e}"),
        }
    }
    Ok(())
}

fn relevant(path: &Path) -> bool {
    has_card_ext(path) || is_media_ext(path)
}
