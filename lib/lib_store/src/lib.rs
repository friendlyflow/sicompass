//! The Store: the built-in program that installs, updates and removes plugins.
//!
//! It is always present, like Settings and the tutorial, and it is not a plugin
//! itself because it is what installs plugins. Its list comes from the signed
//! store list ([`source`]), and each plugin's version, access and service from
//! that plugin's signed `release.json` ([`install`]). The design is
//! `docs/plugin-platform.md` §8 and §9.
//!
//! Network work runs as one job at a time on a worker thread and is picked up
//! in [`Provider::tick`]. Loading fetches the offers' releases side by side.
//! The list downloaded last time is shown at once meanwhile ([`cache`]).
//!
//! Pressing Install or Update is the approval: the entry lists the access the
//! release asks for, and only that exact release is installed. The Store
//! records the approval in `settings.json` itself ([`approvals`]), so it works
//! the same whichever process runs it: the app, or the desicompass superkey,
//! which shows the Store in a session. The app follows the plugins folder and
//! the approvals, and loads or unloads the plugin with no restart. In the app
//! the apply callback (the queue Settings uses, as the SDK boundary forbids a
//! direct call) also says so at once: `pluginInstalled`, `pluginUpdated` or
//! `pluginRemoved`, with the plugin's name as the value.
//!
//! Plugins installed by hand are listed too. One with an `updateUrl` and a
//! `pubkey` in its `plugin.json` updates here in the same release format,
//! trusting the key it was installed with. After an uninstall the entry offers,
//! separately and never by default, to move the plugin's data folder to the
//! trash, which the Store does itself ([`data_trash`]).

pub mod approvals;
pub mod cache;
pub mod data_trash;
pub mod http;
pub mod install;
pub mod payments;
pub mod publish;
pub mod service_switches;
pub mod source;
pub mod tiers;
pub mod updates;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc;

use sicompass_sdk::ffon::FfonElement;
use sicompass_sdk::localize;
use sicompass_sdk::package::ReleaseInfo;
use sicompass_sdk::provider::Provider;
use sicompass_sdk::store::StoreEntry;
use sicompass_sdk::tags;

use crate::http::Fetch;
use crate::install::{Installed, PluginOrigin, Source};
use crate::source::Loaded;

/// Register this crate's translation bundles with the SDK localizer.
/// Idempotent.
pub fn register_translations() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let _ = localize::register_bundle("en-US", include_str!("../locales/en-US.ftl"));
        let _ = localize::register_bundle("nl-BE", include_str!("../locales/nl-BE.ftl"));
        let _ = localize::register_bundle("fr-BE", include_str!("../locales/fr-BE.ftl"));
        let _ = localize::register_bundle("de-BE", include_str!("../locales/de-BE.ftl"));
    });
}

pub use data_trash::_set_test_no_trash;

/// The apply-callback keys the app reacts to. The value is the plugin name.
pub const PLUGIN_INSTALLED: &str = "pluginInstalled";
pub const PLUGIN_UPDATED: &str = "pluginUpdated";
pub const PLUGIN_REMOVED: &str = "pluginRemoved";

/// The setting change the app sends every tab's Store when a plugin came, went or was
/// updated, whoever did that: the Store of another tab, an update, another process.
pub const PLUGINS_CHANGED: &str = "pluginsChanged";

/// The `settings.json` key where the Store records what the user approved, per
/// plugin ([`approvals`]; the app reads it as `plugin_manifest::APPROVALS_KEY`,
/// which a test keeps equal to this).
pub const APPROVALS_KEY: &str = "pluginApprovals";

type ApplyFn = Box<dyn Fn(&str, &str) + Send + 'static>;

/// A plugin the Store shows, with what its latest release says.
#[derive(Debug, Clone)]
struct Offer {
    name: String,
    /// Where its releases come from. `None` for a plugin installed by hand
    /// without an update address.
    source: Option<Source>,
    /// Its line in the store list, when it is listed there.
    entry: Option<StoreEntry>,
    release: Result<ReleaseInfo, String>,
}

impl Offer {
    fn from_source(fetch: &Fetch, source: Source, entry: Option<StoreEntry>) -> Self {
        Offer {
            name: source.name.clone(),
            release: install::fetch_release(fetch, &source),
            source: Some(source),
            entry,
        }
    }

    fn by_hand(fetch: &Fetch, m: &sicompass_sdk::plugin_manifest::PluginManifest) -> Self {
        match Source::by_hand(m) {
            Some(Ok(source)) => Offer::from_source(fetch, source, None),
            Some(Err(e)) => Offer {
                name: m.name.clone(),
                source: None,
                entry: None,
                release: Err(e),
            },
            None => Offer {
                name: m.name.clone(),
                source: None,
                entry: None,
                release: Err(String::new()),
            },
        }
    }
}

/// Where an offer's release comes from, before it is fetched.
enum OfferSource {
    Listed(StoreEntry),
    ByHand(Box<sicompass_sdk::plugin_manifest::PluginManifest>),
}

impl OfferSource {
    fn name(&self) -> &str {
        match self {
            OfferSource::Listed(entry) => &entry.name,
            OfferSource::ByHand(manifest) => &manifest.name,
        }
    }
}

/// The store list and every offer in it, plus the plugins in `plugins_dir`
/// that were installed by hand and the ones in `system_plugin_dirs`.
fn load_offers(
    fetch: &Fetch,
    store_url: &str,
    releases_url: &str,
    keys: &[&str],
    system_plugin_dirs: &[PathBuf],
    plugins_dir: Option<&std::path::Path>,
) -> (Result<Loaded, String>, Vec<Offer>) {
    let store = source::load(fetch, store_url, keys);
    let mut sources: Vec<OfferSource> = match &store {
        Ok(loaded) => loaded
            .store
            .plugins
            .iter()
            .map(|entry| OfferSource::Listed(entry.clone()))
            .collect(),
        Err(_) => Vec::new(),
    };
    // Everything else on this computer was installed by hand, or is provided
    // by its configuration.
    for (name, i) in install::installed_everywhere(system_plugin_dirs, plugins_dir) {
        if !sources.iter().any(|s| s.name() == name) {
            sources.push(OfferSource::ByHand(Box::new(i.manifest)));
        }
    }
    // Every offer is its own release to fetch and verify. One after another, a
    // dozen of them kept the list waiting for seconds.
    let offers = in_parallel(sources, |source| match source {
        OfferSource::Listed(entry) => {
            Offer::from_source(fetch, Source::listed(&entry, releases_url), Some(entry))
        }
        OfferSource::ByHand(manifest) => Offer::by_hand(fetch, &manifest),
    });
    (store, offers)
}

/// `f` over every item at once, a thread each, the results in the items' order.
fn in_parallel<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let f = &f;
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .into_iter()
            .map(|item| scope.spawn(move || f(item)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

enum Done {
    /// The list as it was last downloaded, shown while a fresh one loads.
    Kept { store: Loaded, offers: Vec<Offer> },
    Loaded {
        store: Result<Loaded, String>,
        offers: Vec<Offer>,
    },
    Installed {
        name: String,
        update: bool,
        result: Result<String, String>,
    },
}

enum Job {
    Loading,
    Installing(String),
}

/// The programs that came with sicompass until 0.2.0 and are plugins in the
/// store now, with the settings section each one had (its `displayName`).
const CAME_WITH_THE_APP: [(&str, &str); 10] = [
    ("filebrowser", "file browser"),
    ("texteditor", "text editor"),
    ("notes", "notes"),
    ("projectmanagement", "project management"),
    ("gitclient", "git client"),
    ("terminal", "terminal"),
    ("claude", "claude"),
    ("chatclient", "chat client"),
    ("emailclient", "email client"),
    ("webbrowser", "web browser"),
];

pub struct StoreProvider {
    current_path: String,
    fetch: Fetch,
    store_url: String,
    releases_url: String,
    trusted: Vec<String>,
    plugins_dir: Option<PathBuf>,
    /// The plugin folders this computer's configuration provides
    /// (`SICOMPASS_PLUGIN_PATH`). Their plugins are shown, never changed.
    system_plugin_dirs: Vec<PathBuf>,
    /// Where plugins keep their data (`app_data_dir()`), to offer the folder
    /// of an uninstalled one for the trash.
    data_dir: Option<PathBuf>,
    /// Where the last downloaded list is kept ([`cache`]). `None` keeps nothing.
    cache_dir: Option<PathBuf>,

    loaded: Option<Result<Loaded, String>>,
    offers: Vec<Offer>,
    job: Option<(Job, mpsc::Receiver<Done>)>,
    /// The last result per plugin, shown in its entry.
    notes: HashMap<String, String>,
    /// Uninstalled in this session: their entries offer the data folder.
    uninstalled: HashSet<String>,
    /// Data folders moved to the trash in this session.
    trash_asked: HashSet<String>,
    apply_fn: Option<ApplyFn>,
    announcement: Option<String>,
    refresh: bool,
    /// Counts up whenever what the Store shows may have changed, and `shown` is the count
    /// each level was last fetched at, by path. The app keeps the levels the user walked
    /// through and shows them again on Left without asking, so a level fetched before the
    /// last change is refreshed when the user comes back to it (`needs_refresh`).
    revision: u64,
    shown: HashMap<String, u64>,
    /// Store > tiers.
    tiers: tiers::Tiers,
    /// Store > publish.
    publish: publish::Publish,
}

impl Default for StoreProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl StoreProvider {
    pub fn new() -> Self {
        register_translations();
        StoreProvider {
            current_path: "/".to_owned(),
            fetch: http::http_fetch(),
            store_url: source::STORE_URL.to_owned(),
            releases_url: install::RELEASES_URL.to_owned(),
            trusted: source::TRUSTED_KEYS
                .iter()
                .map(|k| (*k).to_owned())
                .collect(),
            plugins_dir: sicompass_sdk::platform::plugins_dir(),
            system_plugin_dirs: sicompass_sdk::platform::system_plugin_dirs(),
            data_dir: sicompass_sdk::platform::app_data_dir(),
            // Never the developer's cache from a unit test.
            cache_dir: if cfg!(test) {
                None
            } else {
                sicompass_sdk::platform::app_cache_dir().map(|d| d.join("store"))
            },
            loaded: None,
            offers: Vec::new(),
            job: None,
            notes: HashMap::new(),
            uninstalled: HashSet::new(),
            trash_asked: HashSet::new(),
            apply_fn: None,
            announcement: None,
            refresh: false,
            revision: 0,
            shown: HashMap::new(),
            tiers: tiers::Tiers::new(http::http_fetch()),
            publish: publish::Publish::new(http::http_fetch()),
        }
    }

    /// Point the Store somewhere else: a test server, other keys, another
    /// plugins folder, and none provided by the configuration.
    pub fn with_sources(
        mut self,
        fetch: Fetch,
        store_url: &str,
        releases_url: &str,
        trusted: &[&str],
        plugins_dir: PathBuf,
    ) -> Self {
        self.fetch = fetch;
        self.store_url = store_url.to_owned();
        self.releases_url = releases_url.to_owned();
        self.trusted = trusted.iter().map(|k| (*k).to_owned()).collect();
        self.plugins_dir = Some(plugins_dir);
        self.system_plugin_dirs = Vec::new();
        self.cache_dir = None;
        self.tiers = tiers::Tiers::new(self.fetch.clone());
        self.publish = publish::Publish::new(self.fetch.clone());
        self
    }

    /// Keep the Store's settings (server URL, redeem tokens) in another
    /// `settings.json` (tests).
    pub fn with_settings_path(mut self, path: PathBuf) -> Self {
        self.tiers.set_settings_path(path);
        self
    }

    /// The tiers section, for tests.
    pub fn tiers_mut(&mut self) -> &mut tiers::Tiers {
        &mut self.tiers
    }

    /// The publish section, for tests.
    pub fn publish_mut(&mut self) -> &mut publish::Publish {
        &mut self.publish
    }

    /// Replace the publish section (tests: another tier, token and GitHub).
    pub fn with_publish(mut self, publish: publish::Publish) -> Self {
        self.publish = publish;
        self
    }

    /// Whether `segment` (the first one of a path) is the publish section.
    fn is_publish(segment: &str) -> bool {
        segment == localize::t("store-publish")
    }

    /// Whether `segment` (the first one of a path) is the tiers section.
    fn is_tiers(segment: &str) -> bool {
        segment == localize::t("store-tiers")
    }

    /// Tell the app about Store settings the tiers section changed.
    fn announce_tier_settings(&mut self) {
        for (k, v) in self.tiers.take_changed() {
            self.fire(&k, &v);
        }
    }

    /// Keep the last downloaded list in `dir` (tests; [`with_sources`] turns
    /// the cache off).
    ///
    /// [`with_sources`]: Self::with_sources
    pub fn with_cache_dir(mut self, dir: PathBuf) -> Self {
        self.cache_dir = Some(dir);
        self
    }

    /// Another plugins folder, and none provided by the configuration
    /// (tests that need installed plugins but no store server).
    pub fn with_plugins_dir(mut self, dir: PathBuf) -> Self {
        self.plugins_dir = Some(dir);
        self.system_plugin_dirs = Vec::new();
        self
    }

    /// The plugin folders this computer's configuration provides (tests).
    pub fn with_system_plugin_dirs(mut self, dirs: Vec<PathBuf>) -> Self {
        self.system_plugin_dirs = dirs;
        self
    }

    /// Point the data-folder check somewhere else (tests).
    pub fn with_data_dir(mut self, data_dir: PathBuf) -> Self {
        self.data_dir = Some(data_dir);
        self
    }

    /// Whether a load, install or update is running.
    pub fn is_working(&self) -> bool {
        self.job.is_some()
    }

    fn installed(&self) -> BTreeMap<String, Installed> {
        install::installed_everywhere(&self.system_plugin_dirs, self.plugins_dir.as_deref())
    }

    fn installed_manifests(&self) -> Vec<sicompass_sdk::plugin_manifest::PluginManifest> {
        self.installed().into_values().map(|i| i.manifest).collect()
    }

    /// Whether this computer's configuration provides `name`, which the Store
    /// then leaves alone: the app runs that copy whatever the Store installs.
    fn provided_by_system(&self, name: &str) -> bool {
        self.installed()
            .get(name)
            .is_some_and(|i| i.origin == PluginOrigin::System)
    }

    /// Refuse to change a plugin the configuration provides, saying so.
    fn refuse_system(&mut self, name: &str) -> bool {
        if !self.provided_by_system(name) {
            return false;
        }
        let mut args = localize::Args::new();
        args.set("name", name.to_owned());
        let line = localize::t_args("store-system-refused", &args);
        self.notes.insert(name.to_owned(), line.clone());
        self.announcement = Some(line);
        true
    }

    /// Whether the user approved this version of an installed plugin: the
    /// line recorded for it is the one its manifest asks for now. A plugin the
    /// Store installed is approved by that install. One copied in by hand is
    /// not, until the user presses approve.
    fn approved(&self, m: &sicompass_sdk::plugin_manifest::PluginManifest) -> bool {
        approvals::is_approved(self.tiers.settings_path(), m)
    }

    /// Where approvals are recorded, or why there is nowhere.
    fn approvals_path(&self) -> Result<PathBuf, String> {
        self.tiers
            .settings_path()
            .map(Path::to_path_buf)
            .ok_or_else(|| "no settings folder on this system".to_owned())
    }

    /// Something the Store shows changed: the level on screen now, and the others when
    /// the user gets there.
    fn changed(&mut self) {
        self.refresh = true;
        self.revision += 1;
    }

    /// Keep a list that was just loaded. Programs with data here but not installed come
    /// first, the ones the user is most likely looking for (stable, so the rest keep their
    /// order). Only here, and not at every fetch: an install or uninstall leaves each
    /// program on its row, where the cursor is.
    fn keep_offers(&mut self, offers: Vec<Offer>) {
        self.offers = offers;
        let waiting = self.waiting_data(&self.installed());
        self.offers.sort_by_key(|o| !waiting.contains(&o.name));
    }

    fn fire(&self, key: &str, value: &str) {
        if let Some(f) = &self.apply_fn {
            f(key, value);
        }
    }

    fn start_load(&mut self) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let fetch = self.fetch.clone();
        let store_url = self.store_url.clone();
        let releases_url = self.releases_url.clone();
        let trusted = self.trusted.clone();
        let plugins_dir = self.plugins_dir.clone();
        let system_plugin_dirs = self.system_plugin_dirs.clone();
        let cache_dir = self.cache_dir.clone();
        spawn("store:load", move || {
            let keys: Vec<&str> = trusted.iter().map(String::as_str).collect();
            let load = |fetch: &Fetch| {
                load_offers(
                    fetch,
                    &store_url,
                    &releases_url,
                    &keys,
                    &system_plugin_dirs,
                    plugins_dir.as_deref(),
                )
            };
            // What was downloaded last time, at once. Only a list that was
            // kept: the compiled-in fallback is no reason to show anything
            // before the network answers.
            let kept = cache_dir
                .clone()
                .and_then(|dir| match load(&cache::kept(dir)) {
                    (Ok(store), offers) if store.offline.is_none() => Some((store, offers)),
                    _ => None,
                });
            if let Some((store, offers)) = &kept {
                let _ = tx.send(Done::Kept {
                    store: store.clone(),
                    offers: offers.clone(),
                });
            }
            let fetch = match cache_dir {
                Some(dir) => cache::keeping(fetch, dir),
                None => fetch,
            };
            let (mut store, mut offers) = load(&fetch);
            // Offline, the kept list is still newer than the compiled one.
            let offline = match &store {
                Ok(loaded) => loaded.offline.clone(),
                Err(e) => Some(e.clone()),
            };
            if let (Some(why), Some((kept, kept_offers))) = (offline, kept) {
                store = Ok(Loaded {
                    store: kept.store,
                    offline: Some(why),
                });
                offers = kept_offers;
            }
            let _ = tx.send(Done::Loaded { store, offers });
        });
        self.job = Some((Job::Loading, rx));
    }

    /// Whether the store list is being loaded (or checked, when a kept copy
    /// is already shown).
    fn is_loading(&self) -> bool {
        matches!(self.job, Some((Job::Loading, _)))
    }

    fn start_install(&mut self, name: &str, update: bool) {
        if self.refuse_system(name) {
            return;
        }
        if self.job.is_some() {
            self.notes
                .insert(name.to_owned(), localize::t("store-busy"));
            return;
        }
        let Some(plugins_dir) = self.plugins_dir.clone() else {
            return;
        };
        let Some(offer) = self.offers.iter().find(|o| o.name == name) else {
            return;
        };
        let (Some(source), Ok(shown)) = (offer.source.clone(), offer.release.clone()) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let fetch = self.fetch.clone();
        let settings = self.approvals_path();
        let name = name.to_owned();
        let job_name = name.clone();
        spawn("store:install", move || {
            // Recorded here, not when the result is picked up: the plugin may
            // run as soon as it is approved, whether or not the Store is still
            // being ticked (a tab parked, a superkey closed).
            let result =
                install::install_and_approve(&fetch, &source, &shown, &plugins_dir, settings);
            let _ = tx.send(Done::Installed {
                name,
                update,
                result,
            });
        });
        self.notes.remove(&job_name);
        self.uninstalled.remove(&job_name);
        self.job = Some((Job::Installing(job_name), rx));
    }

    fn uninstall(&mut self, name: &str) {
        if self.refuse_system(name) {
            return;
        }
        let Some(plugins_dir) = self.plugins_dir.clone() else {
            return;
        };
        let Some(current) = self.installed().remove(name) else {
            return;
        };
        let mut args = localize::Args::new();
        args.set("name", name.to_owned());
        match install::uninstall(&plugins_dir, &current) {
            Ok(()) => {
                if let Err(e) = self
                    .approvals_path()
                    .and_then(|p| approvals::forget(&p, name))
                {
                    eprintln!("sicompass: store: {name}: approval not forgotten: {e}");
                }
                self.fire(PLUGIN_REMOVED, name);
                self.uninstalled.insert(name.to_owned());
                let line = localize::t_args("store-uninstalled", &args);
                self.notes.insert(name.to_owned(), line.clone());
                self.announcement = Some(line);
            }
            Err(e) => {
                args.set("err", e);
                let line = localize::t_args("store-failed", &args);
                self.notes.insert(name.to_owned(), line.clone());
                self.announcement = Some(line);
            }
        }
        self.changed();
    }

    /// The user approved a plugin copied in by hand, as it is now: record
    /// that, and the app starts it, as after an install.
    fn approve(&mut self, name: &str) {
        let Some(current) = self.installed().remove(name) else {
            return;
        };
        match self
            .approvals_path()
            .and_then(|p| approvals::record(&p, &current.manifest))
        {
            Ok(()) => self.fire(PLUGIN_INSTALLED, name),
            Err(e) => {
                let mut args = localize::Args::new();
                args.set("name", name.to_owned());
                args.set("err", e);
                let line = localize::t_args("store-failed", &args);
                self.notes.insert(name.to_owned(), line.clone());
                self.announcement = Some(line);
            }
        }
    }

    /// An uninstalled plugin's data folder, when there is one to offer. Never
    /// one a built-in program of the same name also uses.
    fn data_folder(&self, name: &str) -> Option<PathBuf> {
        let shared = sicompass_sdk::builtin_manifests().iter().any(|m| {
            m.name == name || m.display_name == name || m.display_name.replace(' ', "") == name
        });
        if shared || !self.uninstalled.contains(name) {
            return None;
        }
        self.data_dir.as_ref().map(|d| d.join(name))
    }

    /// Move an uninstalled plugin's data folder to the trash. Refused for a
    /// name that is not a plain plugin name, for a plugin that is installed
    /// again, and for a folder a built-in program also keeps its data in
    /// ([`Self::data_folder`]).
    fn trash_data(&mut self, name: &str) {
        let plain = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !plain || self.installed().contains_key(name) {
            return;
        }
        let Some(dir) = self.data_folder(name).filter(|d| d.is_dir()) else {
            return;
        };
        match data_trash::trash_delete(&dir) {
            Ok(()) => {
                self.trash_asked.insert(name.to_owned());
            }
            Err(e) => {
                let mut args = localize::Args::new();
                args.set("name", name.to_owned());
                args.set("err", e);
                let line = localize::t_args("store-failed", &args);
                self.notes.insert(name.to_owned(), line.clone());
                self.announcement = Some(line);
            }
        }
    }

    fn finish(&mut self, done: Done) {
        match done {
            Done::Kept { store, offers } => {
                remember_issuers(&store.store);
                self.keep_offers(offers);
                self.loaded = Some(Ok(store));
            }
            Done::Loaded { store, offers } => {
                if let Ok(loaded) = &store {
                    remember_issuers(&loaded.store);
                }
                self.keep_offers(offers);
                self.loaded = Some(store);
            }
            Done::Installed {
                name,
                update,
                result,
            } => {
                let mut args = localize::Args::new();
                args.set("name", name.clone());
                let line = match result {
                    Ok(version) => {
                        self.fire(
                            if update {
                                PLUGIN_UPDATED
                            } else {
                                PLUGIN_INSTALLED
                            },
                            &name,
                        );
                        args.set("version", version);
                        localize::t_args(
                            if update {
                                "store-updated"
                            } else {
                                "store-installed"
                            },
                            &args,
                        )
                    }
                    Err(e) => {
                        args.set("err", e);
                        localize::t_args("store-failed", &args)
                    }
                };
                self.notes.insert(name, line.clone());
                self.announcement = Some(line);
            }
        }
        self.changed();
    }

    // ---- The tree -----------------------------------------------------------

    fn segments(&self) -> Vec<&str> {
        self.current_path
            .split('/')
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Whether a program's data folder is here and holds anything. Never for a
    /// built-in's name: that folder is the built-in's own.
    fn has_data(&self, name: &str) -> bool {
        let builtin = sicompass_sdk::builtin_manifests().iter().any(|m| {
            m.name == name || m.display_name == name || m.display_name.replace(' ', "") == name
        });
        !builtin
            && self
                .data_dir
                .as_ref()
                .and_then(|d| std::fs::read_dir(d.join(name)).ok())
                .is_some_and(|mut entries| entries.next().is_some())
    }

    /// Whether the user had `name` when it came with the app: its settings
    /// section is still in `settings.json`. The file browser and the text
    /// editor keep no data folder, so this is how an upgrade finds them.
    fn used_before(&self, name: &str) -> bool {
        let Some((_, section)) = CAME_WITH_THE_APP.iter().find(|(n, _)| *n == name) else {
            return false;
        };
        self.tiers
            .settings_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .is_some_and(|v| v.get(*section).is_some())
    }

    /// Worth pointing out: listed, not installed, and the user's data or old
    /// settings for it are here.
    fn waiting(&self, name: &str) -> bool {
        self.has_data(name) || self.used_before(name)
    }

    /// Listed programs that are not installed but that the user evidently had.
    ///
    /// Mostly the programs that came with the app until 0.2.0, on a machine
    /// that used them: their plugin keeps its data in the same folder and its
    /// settings in the same section, so installing it picks up where the user
    /// left off. This is how the user learns where they went.
    fn waiting_data(&self, installed: &BTreeMap<String, Installed>) -> Vec<String> {
        self.offers
            .iter()
            .filter(|o| o.entry.is_some() && !installed.contains_key(&o.name))
            .filter(|o| self.waiting(&o.name))
            .map(|o| o.name.clone())
            .collect()
    }

    /// The names the store lists, without the network: the loaded list, or
    /// before it is loaded the copy compiled into this version (a hint only,
    /// so its signature is not the point here, and nothing is installed from
    /// it).
    fn listed_names(&self) -> Vec<String> {
        match &self.loaded {
            Some(Ok(l)) => l.store.plugins.iter().map(|e| e.name.clone()).collect(),
            _ => serde_json::from_slice::<sicompass_sdk::store::Store>(source::COMPILED_STORE)
                .map(|s| s.plugins.into_iter().map(|e| e.name).collect())
                .unwrap_or_default(),
        }
    }

    /// The top of the Store. A listed program with data here but not
    /// installed is said above everything else. Still no network: the root
    /// is what every tab shows.
    fn root(&self) -> Vec<FfonElement> {
        let mut out = Vec::new();
        let installed = self.installed();
        let waiting: Vec<String> = self
            .listed_names()
            .into_iter()
            .filter(|n| !installed.contains_key(n) && self.waiting(n))
            .collect();
        if !waiting.is_empty() {
            let mut args = localize::Args::new();
            args.set("names", tags::escape(&waiting.join(", ")));
            out.push(FfonElement::new_str(localize::t_args(
                "store-data-waiting-root",
                &args,
            )));
        }
        out.push(FfonElement::new_obj(localize::t("store-programs")));
        out.push(FfonElement::new_obj(localize::t("store-tiers")));
        out.push(FfonElement::new_obj(localize::t("store-publish")));
        out
    }

    fn programs(&mut self) -> Vec<FfonElement> {
        if self.loaded.is_none() {
            self.start_load();
            return vec![FfonElement::new_str(localize::t("store-loading"))];
        }
        let check_again = FfonElement::new_str(format!(
            "<button>refresh</button>{}",
            localize::t("store-check-again")
        ));
        let mut out = Vec::new();
        match &self.loaded {
            Some(Err(e)) => {
                let mut args = localize::Args::new();
                args.set("err", tags::escape(e));
                out.push(FfonElement::new_str(localize::t_args(
                    "store-load-failed",
                    &args,
                )));
            }
            Some(Ok(loaded)) if loaded.offline.is_some() => {
                out.push(FfonElement::new_str(localize::t("store-offline")));
            }
            _ => {}
        }
        let installed = self.installed();
        // A plugin installed by hand is shown while it is installed, and after
        // an uninstall for as long as its data folder is on offer.
        let shown: Vec<&Offer> = self
            .offers
            .iter()
            .filter(|o| {
                o.entry.is_some()
                    || installed.contains_key(&o.name)
                    || self.uninstalled.contains(&o.name)
            })
            .collect();
        if shown.is_empty() {
            out.push(FfonElement::new_str(localize::t("store-no-programs")));
        }
        for offer in shown {
            let mut obj = FfonElement::new_obj(self.offer_key(offer, &installed));
            for line in self.offer_lines(offer, installed.get(&offer.name)) {
                obj.as_obj_mut().unwrap().push(line);
            }
            out.push(obj);
        }
        if self.job.is_none() {
            out.push(check_again);
        } else if self.is_loading() {
            // The kept list is on screen, the fresh one is on its way.
            out.push(FfonElement::new_str(localize::t("store-checking")));
        }
        out
    }

    /// `notes, installed 0.2.0`: the name, then a comma, then the state, so the
    /// list says what is installed without entering each entry.
    fn offer_key(&self, offer: &Offer, installed: &BTreeMap<String, Installed>) -> String {
        let mut args = localize::Args::new();
        let state = match installed.get(&offer.name) {
            Some(i) if i.origin == PluginOrigin::System => {
                args.set(
                    "version",
                    tags::escape(&i.manifest.version.clone().unwrap_or_default()),
                );
                localize::t_args("store-state-system", &args)
            }
            Some(i) => {
                args.set(
                    "version",
                    tags::escape(&i.manifest.version.clone().unwrap_or_default()),
                );
                match &offer.release {
                    // An update first: installing it from here approves it too.
                    Ok(r) if install::is_newer(r, &i.manifest) => {
                        args.set("new", tags::escape(&r.version));
                        localize::t_args("store-state-update", &args)
                    }
                    _ if !self.approved(&i.manifest) => {
                        localize::t_args("store-state-not-approved", &args)
                    }
                    _ => localize::t_args("store-state-installed", &args),
                }
            }
            None if offer.entry.is_some() && self.has_data(&offer.name) => {
                localize::t("store-state-data-waiting")
            }
            None if offer.entry.is_some() && self.used_before(&offer.name) => {
                localize::t("store-state-used-before")
            }
            None => localize::t("store-state-not-installed"),
        };
        // Said in the list line itself, so a screen reader hears it without
        // opening the entry.
        let name = tags::escape(&offer.name);
        if offer.entry.as_ref().is_some_and(|e| e.frozen.is_some()) {
            return format!("{name}, {state}, {}", localize::t("store-state-frozen"));
        }
        format!("{name}, {state}")
    }

    fn offer_lines(&self, offer: &Offer, installed: Option<&Installed>) -> Vec<FfonElement> {
        let name = &offer.name;
        let line = |key: &str, args: &[(&str, String)]| {
            let mut a = localize::Args::new();
            for (k, v) in args {
                a.set(*k, tags::escape(v));
            }
            FfonElement::new_str(localize::t_args(key, &a))
        };
        let mut out = Vec::new();
        if let Some(note) = self.notes.get(name) {
            out.push(FfonElement::new_str(tags::escape(note)));
        }
        // Provided by this computer's configuration: runs without approval and
        // is changed by changing that configuration, never from here.
        if let Some(current) = installed
            && current.origin == PluginOrigin::System
        {
            out.push(line(
                "store-system",
                &[("path", current.dir.display().to_string())],
            ));
            return out;
        }
        // On disk but not approved, as a plugin copied in by hand is: it does
        // not run until the user has seen what it is and said yes.
        if let Some(current) = installed
            && !self.approved(&current.manifest)
        {
            let m = &current.manifest;
            out.push(line("store-not-approved", &[]));
            out.extend(
                access_lines_of(true, &m.allowed_hosts(), &m.permissions)
                    .into_iter()
                    .map(FfonElement::new_str),
            );
            out.push(button("approve", name, localize::t("store-approve")));
        }
        if installed.is_none() {
            // Data here, from a built-in of an earlier version or an install
            // before this session: installing opens it again.
            if offer.entry.is_some()
                && self.data_folder(name).is_none()
                && self.has_data(name)
                && let Some(dir) = self.data_dir.as_ref().map(|d| d.join(name))
            {
                out.push(line(
                    "store-data-waiting",
                    &[("path", dir.display().to_string())],
                ));
            }
            if let Some(dir) = self.data_folder(name) {
                if dir.is_dir() {
                    out.push(line(
                        "store-data-kept",
                        &[("path", dir.display().to_string())],
                    ));
                    out.push(button("trashdata", name, localize::t("store-trash-data")));
                } else if self.trash_asked.contains(name) {
                    out.push(line("store-data-trashed", &[]));
                }
            }
            // A hand install cannot be installed again from here.
            if offer.entry.is_none() {
                return out;
            }
        }
        match (&offer.source, &offer.entry) {
            (Some(s), None) => out.push(line("store-by-hand", &[("url", s.folder.clone())])),
            (None, _) => {
                out.push(line("store-by-hand-no-updates", &[]));
                if let Err(e) = &offer.release
                    && !e.is_empty()
                {
                    out.push(line("store-release-unavailable", &[("err", e.clone())]));
                }
                out.push(button("uninstall", name, localize::t("store-uninstall")));
                return out;
            }
            _ => {}
        }
        if let Some(category) = offer.entry.as_ref().and_then(|e| e.category.as_ref()) {
            out.push(line("store-category", &[("category", category.clone())]));
        }
        let release = match &offer.release {
            Ok(r) => r,
            Err(e) => {
                if self.is_loading() {
                    // Not kept last time, the download is still running.
                    out.push(FfonElement::new_str(localize::t("store-checking")));
                } else {
                    out.push(line("store-release-unavailable", &[("err", e.clone())]));
                }
                if installed.is_some() {
                    out.push(button("uninstall", name, localize::t("store-uninstall")));
                }
                return out;
            }
        };
        // A frozen entry's release is no longer the latest one.
        let frozen = offer.entry.as_ref().is_some_and(|e| e.frozen.is_some());
        out.push(line(
            if frozen {
                "store-version-frozen"
            } else {
                "store-version"
            },
            &[("version", release.version.clone())],
        ));
        out.extend(access_lines(release).into_iter().map(FfonElement::new_str));
        if let Some(tier) = offer.entry.as_ref().and_then(|e| e.service.as_ref()) {
            let title = self
                .loaded
                .as_ref()
                .and_then(|l| l.as_ref().ok())
                .and_then(|l| l.store.tiers.get(tier))
                .map(|t| localize::t(&t.title))
                .unwrap_or_else(|| tier.clone());
            out.push(line("store-uses-service", &[("tier", title)]));
        }
        if offer.entry.as_ref().is_some_and(|e| e.paid_features) {
            out.push(line("store-paid-features", &[]));
        }
        if frozen {
            out.push(line("store-frozen", &[]));
        }

        // Withdrawn by the hash of the archive this computer would install.
        let revoked = match release.archive_for(sicompass_sdk::plugin_abi::plugin_target()) {
            Ok((_, sha)) => offer.entry.as_ref().is_some_and(|e| e.is_revoked(sha)),
            Err(_) => false,
        };
        let too_new = install::needs_newer_app(release);
        if revoked {
            out.push(line("store-revoked", &[]));
        }
        if let Some(min) = &too_new {
            out.push(line("store-needs-app", &[("version", min.clone())]));
        }
        let installable = !revoked && too_new.is_none();
        let working = matches!(&self.job, Some((Job::Installing(n), _)) if n == name);
        if working {
            out.push(line("store-working", &[]));
            return out;
        }
        match installed {
            None if installable => {
                out.push(button("install", name, localize::t("store-install")));
            }
            None => {}
            Some(current) => {
                if installable && install::is_newer(release, &current.manifest) {
                    let more = release.asks_for_more_than(&current.manifest);
                    if more {
                        out.push(line("store-more-access", &[]));
                    }
                    let label = localize::t_args(
                        if more {
                            "store-approve-update"
                        } else {
                            "store-update"
                        },
                        &{
                            let mut a = localize::Args::new();
                            a.set("version", release.version.clone());
                            a
                        },
                    );
                    out.push(button("update", name, label));
                }
                out.push(button("uninstall", name, localize::t("store-uninstall")));
            }
        }
        out
    }
}

fn button(action: &str, name: &str, label: String) -> FfonElement {
    FfonElement::new_str(format!("<button>{action}:{name}</button>{label}"))
}

/// One line per kind of access, in plain words, or one line saying there is none.
///
/// A plugin process leads with what matters most: it is a program with the
/// user's rights, so the lines after it are what it declares, not limits.
fn access_lines(release: &ReleaseInfo) -> Vec<String> {
    access_lines_of(
        release.is_process(),
        &release.allowed_hosts,
        &release.permissions,
    )
}

/// [`access_lines`] from its parts, for a plugin on disk with no release.
fn access_lines_of(
    is_process: bool,
    allowed_hosts: &[String],
    p: &sicompass_sdk::plugin_manifest::Permissions,
) -> Vec<String> {
    let mut out = Vec::new();
    if is_process {
        out.push(localize::t("store-access-program"));
    }
    let any_server = sicompass_sdk::plugin_abi::reaches_any_server(allowed_hosts);
    if any_server {
        out.push(localize::t("store-access-any-server"));
    }
    let named: Vec<String> = allowed_hosts
        .iter()
        .filter(|h| h.trim() != sicompass_sdk::plugin_abi::ANY_SERVER)
        .cloned()
        .collect();
    let mut add = |key: &str, items: &[String]| {
        if !items.is_empty() {
            let mut a = localize::Args::new();
            a.set("list", items.join(", "));
            out.push(localize::t_args(key, &a));
        }
    };
    add("store-access-hosts", &named);
    add("store-access-files", &p.filesystem);
    add("store-access-programs", &p.process);
    // `*:<port>` is any public server on that port (a mail client's).
    let (any_ports, socket_hosts): (Vec<String>, Vec<String>) = p
        .sockets
        .iter()
        .cloned()
        .partition(|e| e.trim().starts_with("*:"));
    add("store-access-sockets", &socket_hosts);
    let ports: Vec<String> = any_ports
        .iter()
        .map(|e| e.trim().trim_start_matches("*:").to_owned())
        .collect();
    add("store-access-any-server-ports", &ports);
    if out.is_empty() {
        out.push(localize::t(if p.storage {
            "store-access-own-folder"
        } else {
            "store-access-none"
        }));
    }
    out
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.to_owned()).spawn(f) {
        eprintln!("sicompass: store: no worker thread: {e}");
    }
}

impl Provider for StoreProvider {
    /// Rows here are markup. Whatever a plugin or the user wrote is escaped on its way in.
    fn markup(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "store"
    }

    fn display_name(&self) -> String {
        register_translations();
        localize::t("store-display-name")
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        self.shown.insert(self.current_path.clone(), self.revision);
        let segments: Vec<String> = self.segments().into_iter().map(str::to_owned).collect();
        match segments.as_slice() {
            [] => self.root(),
            [first, rest @ ..] if Self::is_tiers(first) => {
                self.tiers.set_plugins(self.installed_manifests());
                self.tiers.fetch_at(rest)
            }
            [first, rest @ ..] if Self::is_publish(first) => {
                // Whether a submission is listed is read from the store list.
                if self.loaded.is_none() && !rest.is_empty() {
                    self.start_load();
                }
                let listed = self
                    .loaded
                    .as_ref()
                    .and_then(|l| l.as_ref().ok())
                    .map(|l| &l.store);
                self.publish.fetch_at(rest, self.tiers.store_url(), listed)
            }
            [_programs] => self.programs(),
            [_programs, entry] => {
                // The entry's key carries its state after the name, which changes
                // on install, so it is found by the name alone.
                let name = entry.split_once(", ").map_or(entry.as_str(), |(n, _)| n);
                let installed = self.installed();
                self.offers
                    .iter()
                    .find(|o| o.name == name)
                    .map(|o| self.offer_lines(o, installed.get(name)))
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// The row of the program or tier the user is inside, as it reads now: it carries the
    /// state, which an install changes under the user. The app shows it above the entry.
    fn fetch_subtree_parent_key(&mut self) -> Option<String> {
        match self.segments().as_slice() {
            [first, page] if Self::is_tiers(first) => tiers::Tiers::row_of(page),
            [first, _] if Self::is_publish(first) => None,
            [_programs, entry] => {
                let name = entry.split_once(", ").map_or(*entry, |(n, _)| n);
                let offer = self.offers.iter().find(|o| o.name == name)?;
                Some(self.offer_key(offer, &self.installed()))
            }
            _ => None,
        }
    }

    fn push_path(&mut self, segment: &str) {
        if self.current_path == "/" {
            self.current_path = format!("/{segment}");
        } else {
            self.current_path.push('/');
            self.current_path.push_str(segment);
        }
    }

    fn pop_path(&mut self) {
        match self.current_path.rfind('/') {
            Some(0) | None => self.current_path = "/".to_owned(),
            Some(i) => self.current_path.truncate(i),
        }
    }

    fn current_path(&self) -> &str {
        &self.current_path
    }

    fn set_current_path(&mut self, path: &str) {
        self.current_path = path.to_owned();
    }

    /// The programs list and the tier pages load on a thread and come back as
    /// a "loading" row first. Fetched ahead of time, that row would be what
    /// scroll mode keeps.
    fn allows_scroll_prefetch(&self) -> bool {
        false
    }

    fn on_button_press(&mut self, function_name: &str) {
        if self.tiers.on_button_press(function_name).is_some()
            || self
                .publish
                .on_button_press(function_name, self.tiers.store_url())
                .is_some()
        {
            self.changed();
            return;
        }
        match function_name.split_once(':') {
            Some(("install", name)) => self.start_install(name, false),
            Some(("update", name)) => self.start_install(name, true),
            Some(("uninstall", name)) => self.uninstall(name),
            Some(("approve", name)) => self.approve(name),
            Some(("trashdata", name)) => self.trash_data(name),
            _ if function_name == "refresh" && self.job.is_none() => {
                self.loaded = None;
                self.start_load();
            }
            _ => {}
        }
        self.changed();
    }

    fn tick(&mut self) -> bool {
        let tiers = self.tiers.tick();
        let publish = self.publish.tick();
        if tiers || publish {
            self.changed();
            return true;
        }
        let Some((_, rx)) = &self.job else {
            return false;
        };
        match rx.try_recv() {
            Ok(done) => {
                // A kept list is shown while the fresh one is still coming.
                if !matches!(done, Done::Kept { .. }) {
                    self.job = None;
                }
                self.finish(done);
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                // The worker died without an answer (a panic).
                self.job = None;
                if self.loaded.is_none() {
                    self.loaded = Some(Err("the store stopped unexpectedly".to_owned()));
                }
                self.changed();
                true
            }
        }
    }

    fn set_apply_callback(&mut self, cb: Box<dyn Fn(&str, &str) + Send + 'static>) {
        self.apply_fn = Some(cb);
    }

    fn needs_refresh(&self) -> bool {
        let shown = self.shown.get(&self.current_path).copied().unwrap_or(0);
        self.refresh || shown < self.revision
    }

    fn clear_needs_refresh(&mut self) {
        self.refresh = false;
    }

    fn take_announcement(&mut self) -> Option<String> {
        self.announcement
            .take()
            .or_else(|| self.tiers.take_announcement())
    }

    fn take_error(&mut self) -> Option<String> {
        self.tiers
            .take_error()
            .or_else(|| self.publish.take_error())
    }

    fn on_radio_change(&mut self, group: &str, value: &str) {
        self.tiers.on_radio_change(group, value);
    }

    /// Only the tiers and publish sections have inputs: the server URL and
    /// the ones on the tier pages, and the publish form. The app pushes the
    /// input's label as the last segment.
    fn commit_edit(&mut self, _old: &str, new: &str) -> bool {
        let segments: Vec<String> = self.segments().into_iter().map(str::to_owned).collect();
        let (Some(first), Some(label)) = (segments.first(), segments.last()) else {
            return false;
        };
        if segments.len() >= 2 && Self::is_publish(first) {
            return self.publish.commit(label, new);
        }
        if !Self::is_tiers(first) || segments.len() < 2 {
            return false;
        }
        self.tiers.set_plugins(self.installed_manifests());
        let handled = self.tiers.commit(label, new);
        // A redeemed token changes the tier's row in the list above its page.
        if handled {
            self.changed();
        }
        self.announce_tier_settings();
        handled
    }

    fn on_setting_change(&mut self, key: &str, value: &str) {
        if key == PLUGINS_CHANGED {
            self.changed();
            return;
        }
        self.tiers.on_setting_change(key, value);
    }
}

/// Issuer keys of the tiers in the store list, for third-party tiers: the
/// compiled-in list at startup, then the live one once it is loaded.
static ISSUERS: std::sync::RwLock<BTreeMap<String, String>> =
    std::sync::RwLock::new(BTreeMap::new());

fn remember_issuers(store: &sicompass_sdk::store::Store) {
    if let Ok(mut issuers) = ISSUERS.write() {
        for (id, tier) in &store.tiers {
            issuers.insert(id.clone(), tier.issuer.clone());
        }
    }
}

/// What a plugin's `license.standing(tier)` hears: the user's certificates for
/// `tier`, verified against its issuer. Ours are always checked against the
/// built-in key; a store list cannot name another issuer for them.
pub fn license_standing(tier_id: &str) -> sicompass_sdk::license::Standing {
    use crate::payments::cert;
    use sicompass_sdk::license::{LicenseStatus, Standing};
    let issuer = cert::known_issuer(tier_id)
        .map(str::to_owned)
        .or_else(|| ISSUERS.read().ok().and_then(|i| i.get(tier_id).cloned()));
    let Some(issuer) = issuer else {
        return Standing::MISSING;
    };
    // A renewal reaches the client only when it asks; this is where it is
    // asked how the user stands, so it asks from here (at most once an hour).
    crate::payments::refresh::refresh_if_due();
    let (status, days) = match cert::tier_status(tier_id, &issuer) {
        cert::TierStatus::Active { renews_in_days, .. } => (LicenseStatus::Active, renews_in_days),
        cert::TierStatus::Grace { days_left, .. } => (LicenseStatus::Grace, days_left),
        cert::TierStatus::Expired {
            expired_days_ago, ..
        } => (LicenseStatus::Expired, expired_days_ago),
        cert::TierStatus::Missing => (LicenseStatus::Missing, 0),
    };
    Standing {
        status,
        days: i32::try_from(days).unwrap_or(i32::MAX),
    }
}

/// [`license_standing`] without the days: `license.status(tier)`.
pub fn license_status(tier_id: &str) -> sicompass_sdk::license::LicenseStatus {
    license_standing(tier_id).status
}

/// The redeem token for one of our tiers, which the host gives a plugin only
/// for the tier its manifest names as its service. Cloud and Commercial share
/// the licence token (one certificate slot); a third party's tiers have none
/// here yet.
pub fn license_token(tier_id: &str) -> Option<String> {
    use crate::payments::cert::tier;
    let token = match tier_id {
        t if t == tier::CLOUD || t == tier::COMMERCIAL => crate::payments::config::redeem_token(),
        t if t == tier::SUPPORT => crate::payments::config::support_redeem_token(),
        _ => return None,
    };
    (!token.is_empty()).then_some(token)
}

/// Register the Store with the SDK: always present, it installs the others.
pub fn register() {
    register_translations();
    let keys: Vec<&str> = source::TRUSTED_KEYS.to_vec();
    if let Ok(store) = sicompass_sdk::store::verify_store(
        source::COMPILED_STORE,
        source::COMPILED_STORE_SIGNATURE,
        &keys,
    ) {
        remember_issuers(&store);
    }
    sicompass_sdk::license::register_checker(license_standing);
    sicompass_sdk::license::register_token_source(license_token);
    sicompass_sdk::register_provider_factory("store", || Box::new(StoreProvider::new()));
    sicompass_sdk::register_builtin_manifest(
        sicompass_sdk::BuiltinManifest::new("store", "store").always_enabled(),
    );
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_publish;
#[cfg(test)]
mod tests_tiers;
