//! What a plugin says about itself right after it starts, kept so the program
//! list can show it without starting it (see [`super::ProcessProvider::open_asleep`]).
//!
//! One file, `app_cache_dir()/plugins.json`, which can be deleted at any time. What it
//! says of a plugin counts only while the plugin is the same program, with the same
//! `plugin.json`, in the same language ([`Stamp`]). Without it the plugin is started once
//! to ask.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sicompass_sdk::plugin_ipc::Descriptor;

/// The plugin as it is right after it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub descriptor: Descriptor,
    /// The plugin's answer to `AllowsScrollPrefetch`.
    pub scroll_prefetch: bool,
    /// The checked image of a `DashboardKind::Image` plugin.
    pub dashboard_image: Option<String>,
    /// Where `init` put it.
    pub start_path: String,
    /// Its commands there. The app reads from them which view a program shows
    /// (`handlers::browse_then_view_is_open`), so "none" would be a wrong answer.
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct FileStamp {
    /// Where the file really is. In a Nix store every file has the same time, and the
    /// path is what differs between two versions.
    path: PathBuf,
    size: u64,
    /// Nanoseconds since 1970.
    modified: u64,
}

impl FileStamp {
    fn of(path: &Path) -> Option<Self> {
        let path = path.canonicalize().ok()?;
        let meta = path.metadata().ok()?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|d| u64::try_from(d.as_nanos()).ok())
            .unwrap_or_default();
        Some(FileStamp {
            path,
            size: meta.len(),
            modified,
        })
    }
}

/// What a snapshot was taken of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Stamp {
    program: FileStamp,
    manifest: FileStamp,
    /// The folder as the app knows it, which a dashboard image's path starts with.
    dir: PathBuf,
    locale: String,
    protocol: String,
}

impl Stamp {
    /// `None` when the program or its `plugin.json` is not there.
    pub fn of(exe: &Path, plugin_dir: &Path) -> Option<Self> {
        Some(Stamp {
            program: FileStamp::of(exe)?,
            manifest: FileStamp::of(&plugin_dir.join("plugin.json"))?,
            dir: plugin_dir.to_path_buf(),
            locale: sicompass_sdk::localize::current_locale(),
            protocol: sicompass_sdk::plugin_abi::PROTOCOL_VERSION.to_owned(),
        })
    }

    /// One entry for each plugin in each language, so going back to a language starts
    /// nothing.
    fn key(&self, name: &str) -> String {
        format!("{name} {}", self.locale)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    stamp: Stamp,
    snapshot: Snapshot,
}

type Entries = BTreeMap<String, Entry>;

/// The file as last read or written, so a tab does not read it once for every plugin.
static KNOWN: Mutex<Option<(PathBuf, Entries)>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    sicompass_sdk::platform::app_cache_dir().map(|d| d.join("plugins.json"))
}

/// Nothing when it is not there or cannot be read: an older sicompass may have
/// written it.
fn read(path: &Path) -> Entries {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// What `name` said of itself when it was `stamp`.
pub(super) fn load(name: &str, stamp: &Stamp) -> Option<Snapshot> {
    let path = file()?;
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.as_ref().is_none_or(|(p, _)| *p != path) {
        *known = Some((path.clone(), read(&path)));
    }
    let (_, entries) = known.as_ref()?;
    entries
        .get(&stamp.key(name))
        .filter(|e| e.stamp == *stamp)
        .map(|e| e.snapshot.clone())
}

/// Keep what `name` says of itself. Nothing is written when it is what was known, and a
/// file that cannot be written only means that the plugin is asked again.
pub(super) fn save(name: &str, stamp: Stamp, snapshot: Snapshot) {
    if load(name, &stamp).as_ref() == Some(&snapshot) {
        return;
    }
    let Some(path) = file() else { return };
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    // Read again: another sicompass (the superkey) may have added to it.
    let mut entries = read(&path);
    entries.insert(stamp.key(name), Entry { stamp, snapshot });
    if let Err(e) = write(&path, &entries) {
        tracing::warn!(target: "plugin", "cannot write {}: {e}", path.display());
    }
    *known = Some((path, entries));
}

/// Whole or not at all, because another sicompass may be reading it.
fn write(path: &Path, entries: &Entries) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!("json.{}", std::process::id()));
    std::fs::write(&part, serde_json::to_vec_pretty(entries)?)?;
    std::fs::rename(&part, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}
