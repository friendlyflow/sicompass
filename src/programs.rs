//! Provider loading — equivalent to `programs.c`.
//!
//! Reads the settings config, determines which providers are enabled, and
//! registers them in the `AppRenderer`. The settings provider is always
//! registered last so it appears at the bottom of the root list.
//!
//! ## Apply callback pattern
//!
//! The settings provider fires `ApplyFn(key, value)` during `init()` and
//! whenever the user edits a setting.  Because those calls happen inside the
//! provider's own `&mut self` method, they cannot directly mutate
//! `AppRenderer`.  Instead the callback pushes events into a shared
//! `Arc<Mutex<Vec<...>>>` queue that the main loop drains each frame via
//! [`apply_pending_settings`].

use crate::plugin_manifest::{
    DiscoveredPlugin, PluginManifest, PluginOrigin, PluginType, discover_user_plugins,
};
use sicompass_sdk::ffon::{FfonElement, IdArray};
use sicompass_sdk::provider::Provider;
use sicompass_ui::accessibility::{
    self, AccessibilitySettings, KEY_SCREEN_READER, ScreenReader, SharedAccessibility,
};
use sicompass_ui::app_state::AppRenderer;
pub use sicompass_ui::registry::{SettingsQueue, init_provider_root, register_provider};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A pending setting event from the settings apply callback.
pub type SettingEvent = (String, String); // (key, value)

// ---------------------------------------------------------------------------
// User plugin cache (mirrors C's s_userPlugins)
// ---------------------------------------------------------------------------

/// Cache of all discovered user plugins, populated once at startup by
/// `load_user_plugins`. Used by `enable_provider` to hot-load user plugins
/// at runtime without re-scanning the filesystem.
///
/// **Locking rule**: clone a `DiscoveredPlugin` out of the lock, drop the
/// guard, THEN call `instantiate_user_plugin` or `register_provider`.
/// Never hold this mutex across a call that mutates `AppRenderer`.
static USER_PLUGIN_CACHE: OnceLock<Mutex<Vec<DiscoveredPlugin>>> = OnceLock::new();

fn user_plugin_cache() -> &'static Mutex<Vec<DiscoveredPlugin>> {
    USER_PLUGIN_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

/// Seed the cache (test helper). Only the first call to `OnceLock::get_or_init`
/// wins; tests that need a fresh cache use this to replace the contents.
#[cfg(test)]
pub(crate) fn _reset_user_plugin_cache(plugins: Vec<DiscoveredPlugin>) {
    // The OnceLock may already be initialized; update the Vec inside the Mutex.
    let cache = user_plugin_cache();
    *cache.lock().unwrap() = plugins;
}

/// A program for a tab's program list.
enum Loaded {
    /// One with its rows at hand, which the list gets with it.
    Running(Box<dyn Provider>),
    /// A plugin that is not started until the user opens it
    /// (`ProcessProvider::open_asleep`). Its row is empty, and whatever goes into it
    /// fetches what is inside (`handlers::navigate_right_raw`,
    /// `AppRenderer::rebuild_and_clamp`, Ctrl+F).
    Asleep(Box<dyn Provider>),
}

impl Loaded {
    #[cfg(test)]
    fn name(&self) -> &str {
        match self {
            Loaded::Running(p) | Loaded::Asleep(p) => p.name(),
        }
    }

    /// The program and its row in the list. What its first fetch had to say goes to
    /// `err_sink`.
    fn into_row(self, err_sink: &mut String) -> (Box<dyn Provider>, FfonElement) {
        match self {
            Loaded::Running(p) => init_provider_root(p, err_sink),
            Loaded::Asleep(p) => {
                let row = FfonElement::new_obj(p.display_name());
                (p, row)
            }
        }
    }
}

/// Re-instantiate a fresh provider instance by name, mirroring `enable_provider`'s
/// resolution order: built-ins first, then the user-plugin cache. Returns `None`
/// only when the name matches neither — the caller substitutes a placeholder so
/// per-tab provider indices stay aligned.
fn reinstantiate_provider(name: &str) -> Option<Loaded> {
    if let Some(p) = instantiate_builtin(name) {
        return Some(Loaded::Running(p));
    }
    let cached: Option<DiscoveredPlugin> = {
        let guard = user_plugin_cache().lock().unwrap();
        guard
            .iter()
            .find(|p| p.manifest.name == name || p.manifest.display_name == name)
            .cloned()
    };
    if let Some(plugin) = cached
        && let Some(p) = instantiate_user_plugin(&plugin)
    {
        return Some(p);
    }
    None
}

// ---------------------------------------------------------------------------
// Settings FFON refresh
// ---------------------------------------------------------------------------

/// Rebuild the settings FFON element in-place (settings is always the last provider).
///
/// Call this after modifying the settings provider's sections at runtime so the
/// displayed tree reflects the new state. Mirrors C's `refreshSettingsFfon`.
fn rebuild_settings_ffon(renderer: &mut AppRenderer) {
    if renderer.ffon.is_empty() {
        return;
    }
    let settings_idx = renderer.ffon.len() - 1;
    if let Some(settings_provider) = renderer.providers.last_mut() {
        let children = settings_provider.fetch();
        let display_name = settings_provider.display_name().to_owned();
        let mut root = FfonElement::new_obj(&display_name);
        for child in children {
            root.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[settings_idx] = root;
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// The accessibility object a desicompass session shares with its superkey
/// (`sicompass_ui::accessibility::SharedAccessibility`), or `None` outside a
/// session, where settings.json keeps these settings as it always has.
pub fn session_accessibility() -> Option<Arc<Mutex<SharedAccessibility>>> {
    sicompass_ui::session_mode::is_session_mode()
        .then(|| Arc::new(Mutex::new(SharedAccessibility::open_session())))
}

/// Load all providers according to the settings config.
///
/// Returns a [`SettingsQueue`] that receives apply-callback events while the
/// settings provider is live.  Pass it to [`apply_pending_settings`] to
/// process those events against `AppRenderer`.
pub fn load_programs(renderer: &mut AppRenderer) -> SettingsQueue {
    load_programs_with(renderer, None)
}

/// [`load_programs`], with the session's shared accessibility object when
/// there is one ([`session_accessibility`]).
///
/// With it, the accessibility settings are that object's, not settings.json's:
/// the rows start from its values, the settings provider neither reads nor
/// writes those keys, and the language is its language. Everything else is
/// unchanged.
pub fn load_programs_with(
    renderer: &mut AppRenderer,
    shared: Option<&Mutex<SharedAccessibility>>,
) -> SettingsQueue {
    // Run one-time migrations of obsolete config keys.
    if let Some(path) = sicompass_sdk::platform::main_config_path() {
        drop_program_switches(&path);
        migrate_editor_to_text_editor(&path);
    }
    if let (Some(state), Some(config), Some(data)) = (
        sicompass_sdk::platform::app_state_dir(),
        sicompass_sdk::platform::app_config_dir(),
        sicompass_sdk::platform::app_data_dir(),
    ) {
        migrate_builtin_data_to_plugins(&state, &config, &data);
    }

    // Set the active locale BEFORE any provider is constructed, so every
    // first `display_name()` / `fetch()` already resolves in the user's
    // chosen language — no English flash on startup. We bypass the settings
    // provider (not built yet) and read straight from settings.json.
    // Unset there, the system default (/etc/sicompass/accessibility.json)
    // decides, as it does for the language radio below.
    let lang = match shared {
        Some(sh) => {
            sh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .effective()
                .language
        }
        None => sicompass_sdk::platform::main_config_path()
            .and_then(|path| read_language_from_config(&path))
            .or_else(|| AccessibilitySettings::system().language),
    };
    if let Some(lang) = lang {
        sicompass_sdk::localize::set_locale(&lang);
    }

    let queue: SettingsQueue = Arc::new(Mutex::new(Vec::new()));
    let queue_clone = Arc::clone(&queue);

    // ---- Build the settings provider via factory registry -------------------
    let mut settings: Box<dyn Provider> = sicompass_sdk::create_provider_by_name("settings")
        .expect(
            "settings factory must be registered — call sicompass_builtins::register_all() first",
        );
    settings.set_apply_callback(Box::new(move |k, v| {
        queue_clone
            .lock()
            .unwrap()
            .push((k.to_owned(), v.to_owned()));
    }));
    if let Some(path) = sicompass_sdk::platform::main_config_path() {
        settings.set_config_path(path);
    }

    // Surface the sicompass app version as a child of the "sicompass" section.
    settings.set_section_version("sicompass", env!("CARGO_PKG_VERSION"));

    register_accessibility_settings(settings.as_mut(), shared);

    // ---- Build the content providers + configure their settings sections ----
    load_content_providers(renderer, Some(settings.as_mut()));
    wire_store(&mut renderer.providers, &queue);

    // ---- Register settings as the last provider ----------------------------
    register_provider(renderer, settings);

    queue
}

/// Built-in programs that a desicompass session shows in the superkey instead,
/// the way it owns the accessibility settings: in a session sicompass does not
/// load them. What the superkey's Store installs reaches this app through the
/// plugins folder ([`follow_plugins_folder`]).
const SESSION_OWNED_PROGRAMS: &[&str] = &["tutorial", "store"];

/// `names` without the programs the superkey shows when `session` is true.
fn session_filtered(mut names: Vec<String>, session: bool) -> Vec<String> {
    if session {
        names.retain(|n| !SESSION_OWNED_PROGRAMS.contains(&n.as_str()));
    }
    names
}

/// Move `current_id` onto the onboarding line in the settings provider's
/// `sicompass` section, so it is the focused item on first launch. Called by
/// `AppState::new` after `load_tabs_state` (which would otherwise reset the
/// cursor to the bootstrap tab's default).
///
/// Layout contract from `SettingsProvider::fetch` (settings is the last
/// provider): the `sicompass` section is the first child of the settings root.
/// Its children are sorted, so the onboarding line is matched by content rather
/// than position: it is the `Str` whose text is exactly the rendered
/// `settings-onboarding-body` message.
///
/// Matching the body positively rather than "the untagged `Str` that isn't the
/// version line" matters — the section carries two untagged version lines (app
/// and SDK), and any future passive line would break a negative match again.
/// The bundle holding this message is registered by the settings provider's
/// constructor, which has run by the time this is called, and the locale is set
/// before any provider is built. The SDK boundary forbids importing
/// `lib_settings`, and this degrades to the default focus if no match is found.
pub fn focus_onboarding(renderer: &mut AppRenderer) {
    let Some(settings_idx) = renderer.ffon.len().checked_sub(1) else {
        return;
    };
    let Some(root) = renderer.ffon.get(settings_idx).and_then(|e| e.as_obj()) else {
        return;
    };
    // sicompass section is the first child of the settings root.
    let Some(section) = root.children.first().and_then(|e| e.as_obj()) else {
        return;
    };
    let body = sicompass_sdk::localize::t("settings-onboarding-body");
    let body_idx = section.children.iter().position(|c| match c {
        FfonElement::Str(s) => *s == body,
        _ => false,
    });
    let Some(body_idx) = body_idx else { return };

    let mut id = IdArray::new();
    id.push(settings_idx);
    id.push(0);
    id.push(body_idx);
    renderer.current_id = id;
}

/// Build and register the content providers (everything except the shared
/// settings provider) into `renderer`, in canonical order: always-enabled
/// builtins first, then the other builtins, then user plugins, all sorted
/// alphabetically.
///
/// When `settings` is `Some`, also configures the settings provider (injects
/// per-provider setting entries, registers sections) — done once, at initial
/// app load (`load_programs`). New tabs pass `None`: they reuse the
/// already-configured shared settings provider and only need fresh provider
/// instances, so they must NOT mutate settings (which would duplicate
/// sections). The registered provider set is
/// identical either way, so provider indices stay stable across tabs.
pub fn load_content_providers(renderer: &mut AppRenderer, mut settings: Option<&mut dyn Provider>) {
    let session = sicompass_ui::session_mode::is_session_mode();
    // Always-enabled providers first (the Store), except in a session.
    for m in always_enabled_builtins(session) {
        if let Some(p) = instantiate_builtin(&m.name) {
            register_provider(renderer, p);
        }
        if let Some(s) = settings.as_deref_mut()
            && !m.settings.is_empty()
        {
            inject_builtin_manifest_settings(s, &m);
        }
    }

    // The other built-ins, all of them: the app's own programs are always
    // there, except those a session shows in the superkey.
    let builtins = builtin_programs(session);
    for name in &builtins {
        if let Some(p) = instantiate_builtin(name.as_str()) {
            if let Some(s) = settings.as_deref_mut() {
                let manifest = sicompass_sdk::builtin_manifests()
                    .into_iter()
                    .find(|m| m.display_name == *name || m.name == *name);
                if let Some(m) = &manifest {
                    inject_builtin_manifest_settings(s, m);
                }
            }
            register_provider(renderer, p);
        } else {
            eprintln!("sicompass: unknown program '{name}' — skipping");
        }
    }

    // Register a settings section for each loaded builtin program.
    if let Some(s) = settings.as_deref_mut() {
        for p in renderer.providers.iter() {
            if let Some(m) = sicompass_sdk::builtin_manifests()
                .into_iter()
                .find(|m| name_matches_provider(&m.display_name, p.name()))
            {
                s.add_settings_section(&m.display_name);
            }
        }
    }

    // User-installed plugins.
    load_user_plugins(renderer, settings);

    // Sort content providers alphabetically (settings is appended afterwards).
    sort_providers_alphabetically(renderer);
}

/// Build a fresh, independent set of content providers + their ffon roots for a
/// new tab by re-instantiating each provider in `names` (the active tab's
/// content providers, everything except the trailing shared settings provider).
///
/// Mirroring the live set name-for-name (rather than re-running the discovery
/// pipeline) guarantees the new tab has the exact same provider count and order,
/// so `current_id[0]` stays valid across tabs. A provider that can't be
/// re-instantiated is replaced by an inert [`GenericProvider`] placeholder
/// carrying its name, so indices never shift.
///
/// Callers must capture `names` *before* detaching the live content (a detach
/// leaves only the settings provider behind). `renderer` is borrowed only as an
/// error sink.
pub fn build_content_set_from_names(
    renderer: &mut AppRenderer,
    names: &[String],
) -> (Vec<Box<dyn Provider>>, Vec<FfonElement>) {
    let mut fresh_p: Vec<Box<dyn Provider>> = Vec::with_capacity(names.len());
    let mut fresh_f: Vec<FfonElement> = Vec::with_capacity(names.len());
    for name in names {
        let loaded = reinstantiate_provider(name).unwrap_or_else(|| {
            eprintln!(
                "sicompass: cannot re-instantiate provider '{name}' for new tab — using placeholder"
            );
            Loaded::Running(Box::new(sicompass_sdk::provider::GenericProvider::new(
                name.clone(),
                name.clone(),
                |_| Vec::new(),
            )))
        });
        let (provider, root) = loaded.into_row(&mut renderer.error_message);
        fresh_p.push(provider);
        fresh_f.push(root);
    }
    if let Some(queue) = renderer.settings_queue.clone() {
        wire_store(&mut fresh_p, &queue);
    }
    (fresh_p, fresh_f)
}

// ---------------------------------------------------------------------------
// The Store
// ---------------------------------------------------------------------------

/// The Store's provider name, and the keys it sends through the settings queue
/// with a plugin name as the value. Spelled out here because the app may not
/// import lib_store (the SDK boundary); `tests/store.rs` checks they match.
pub const STORE: &str = "store";
pub const PLUGIN_INSTALLED: &str = "pluginInstalled";
pub const PLUGIN_UPDATED: &str = "pluginUpdated";
pub const PLUGIN_REMOVED: &str = "pluginRemoved";
/// The setting change that tells a Store the plugins changed ([`tell_stores`]).
pub const PLUGINS_CHANGED: &str = "pluginsChanged";

/// Give every Store instance the settings queue as its apply callback, so an
/// install is applied on the main thread like a settings change.
pub fn wire_store(providers: &mut [Box<dyn Provider>], queue: &SettingsQueue) {
    for p in providers.iter_mut().filter(|p| p.name() == STORE) {
        let queue = Arc::clone(queue);
        p.set_apply_callback(Box::new(move |k, v| {
            queue.lock().unwrap().push((k.to_owned(), v.to_owned()));
        }));
    }
}

/// The Store changed what is in `plugins/` (and recorded the approval
/// itself): look now rather than at the next check.
fn apply_store_change(renderer: &mut AppRenderer) {
    follow_plugins_folder(renderer, true);
}

/// Tell the Store of every tab that the plugins changed, so none goes on listing what
/// was installed before. Only the Store that did it knows by itself.
fn tell_stores(renderer: &mut AppRenderer) {
    let parked = renderer.tabs.iter_mut().flat_map(|t| &mut t.providers);
    for p in renderer.providers.iter_mut().chain(parked) {
        if p.name() == STORE {
            p.on_setting_change(PLUGINS_CHANGED, "");
        }
    }
}

/// How often [`follow_plugins_folder`] looks at the plugin folders.
const PLUGINS_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// What the plugin folders and the approvals looked like: each plugin folder
/// with its `plugin.json`'s modification time, and `settings.json`'s. Cheap to
/// take (a directory listing and a `stat` each), and different whenever a
/// plugin is installed, updated, removed or approved.
type FolderStamp = Vec<(PathBuf, Option<std::time::SystemTime>)>;

fn folder_stamp() -> FolderStamp {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut dirs = sicompass_sdk::platform::system_plugin_dirs();
    dirs.extend(sicompass_sdk::platform::plugins_dir());
    let mut stamp: FolderStamp = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|entries| entries.flatten())
        .map(|e| {
            let manifest = e.path().join("plugin.json");
            let t = modified(&manifest);
            (manifest, t)
        })
        .collect();
    stamp.sort();
    if let Some(config) = sicompass_sdk::platform::main_config_path() {
        let t = modified(&config);
        stamp.push((config, t));
    }
    stamp
}

/// What [`follow_plugins_folder`] last saw: when it looked, the folders'
/// stamp, and the plugins as they were then (what is loaded came from these).
struct Follow {
    checked: Option<std::time::Instant>,
    stamp: FolderStamp,
    known: Vec<DiscoveredPlugin>,
    /// Plugins whose unload [`hold_vanished`] held back on the last look.
    held: Vec<String>,
}

/// `None` until the startup load seeds it ([`seed_plugins_follow`]).
static FOLLOW: Mutex<Option<Follow>> = Mutex::new(None);

/// Remember the plugins the startup load found, as the point the follower
/// compares with.
fn seed_plugins_follow(discovered: &[DiscoveredPlugin]) {
    *FOLLOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(Follow {
        checked: Some(std::time::Instant::now()),
        stamp: folder_stamp(),
        known: discovered.to_vec(),
        held: Vec::new(),
    });
}

// ---------------------------------------------------------------------------
// Service switches
// ---------------------------------------------------------------------------

/// A plugin's service switch (`service.switch` in its `plugin.json`, "enable
/// cloud sync"): its settings section, its key, and the tier it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ServiceSwitch {
    section: String,
    key: String,
    tier: String,
}

fn service_switches(plugins: &[DiscoveredPlugin]) -> Vec<ServiceSwitch> {
    plugins
        .iter()
        .filter_map(|p| {
            let service = p.manifest.service.as_ref()?;
            Some(ServiceSwitch {
                section: p.manifest.display_name.clone(),
                key: service.switch.clone()?,
                tier: service.tier.clone(),
            })
        })
        .collect()
}

/// The switches to hide (the user does not hold their tier: neither active nor
/// in its grace period) and each switch's value in `settings.json`.
fn services_now(
    switches: &[ServiceSwitch],
) -> (Vec<String>, std::collections::HashMap<String, String>) {
    use sicompass_sdk::license::LicenseStatus;
    let mut hidden = Vec::new();
    let mut values = std::collections::HashMap::new();
    for s in switches {
        let held = matches!(
            sicompass_sdk::license::standing(&s.tier).status,
            LicenseStatus::Active | LicenseStatus::Grace
        );
        if !held {
            hidden.push(s.key.clone());
        }
        if let Some(v) = crate::plugin_host::services::read_plugin_setting(&s.section, &s.key) {
            values.insert(s.key.clone(), v);
        }
    }
    hidden.sort();
    (hidden, values)
}

/// What [`follow_services`] looks at: `settings.json` and the license
/// certificates, by modification time, and the minute, so an expiry is
/// noticed without either changing.
type ServicesStamp = (FolderStamp, u64);

fn services_stamp() -> ServicesStamp {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut files: FolderStamp = sicompass_sdk::platform::provider_config_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flat_map(|entries| entries.flatten())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.contains("license"))
        })
        .map(|p| {
            let t = modified(&p);
            (p, t)
        })
        .collect();
    files.sort();
    if let Some(config) = sicompass_sdk::platform::main_config_path() {
        let t = modified(&config);
        files.push((config, t));
    }
    let minute = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 60);
    (files, minute)
}

/// What [`follow_services`] last saw and did.
struct ServicesFollow {
    checked: Option<std::time::Instant>,
    stamp: ServicesStamp,
    hidden: Vec<String>,
    values: std::collections::HashMap<String, String>,
}

/// `None` until the startup load seeds it ([`seed_services_follow`]).
static SERVICES: Mutex<Option<ServicesFollow>> = Mutex::new(None);

/// At the startup load: hide the switches whose tier the user does not hold,
/// before the settings page is first drawn, and remember what was seen.
fn seed_services_follow(settings: &mut dyn Provider, discovered: &[DiscoveredPlugin]) {
    let (hidden, values) = services_now(&service_switches(discovered));
    settings.set_hidden_setting_keys(&hidden.iter().map(String::as_str).collect::<Vec<_>>());
    *SERVICES.lock().unwrap_or_else(|e| e.into_inner()) = Some(ServicesFollow {
        checked: Some(std::time::Instant::now()),
        stamp: services_stamp(),
        hidden,
        values,
    });
}

/// Follow the plugins' service switches. Each is shown on the settings page
/// only while the user holds its tier, and its value is what `settings.json`
/// says: the Store ticks it there when the user pays, in this process or, in
/// a desicompass session, in the superkey (`sicompass_store::service_switches`).
/// A value changed there reaches the plugin and the row the way a settings
/// change does ([`apply_setting`]).
///
/// Called every frame. It looks once a second, or at once when `force` is
/// set, and further only when [`services_stamp`] changed.
pub fn follow_services(renderer: &mut AppRenderer, force: bool) {
    let mut follow = SERVICES.lock().unwrap_or_else(|e| e.into_inner());
    // Not seeded: this renderer did not load the plugins (a test's).
    let Some(f) = follow.as_mut() else {
        return;
    };
    if !force
        && f.checked
            .is_some_and(|t| t.elapsed() < PLUGINS_CHECK_INTERVAL)
    {
        return;
    }
    f.checked = Some(std::time::Instant::now());
    let stamp = services_stamp();
    if !force && stamp == f.stamp {
        return;
    }
    f.stamp = stamp;
    let plugins = user_plugin_cache().lock().unwrap().clone();
    let (hidden, values) = services_now(&service_switches(&plugins));
    let mut changed: Vec<(String, String)> = values
        .iter()
        .filter(|(k, v)| f.values.get(*k) != Some(*v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    changed.sort();
    let hidden_changed = hidden != f.hidden;
    f.hidden = hidden.clone();
    f.values = values;
    drop(follow);

    if !hidden_changed && changed.is_empty() {
        return;
    }
    for (key, value) in &changed {
        eprintln!("sicompass: service switch {key}: {value}");
        apply_setting(renderer, key, value, false);
    }
    if hidden_changed {
        eprintln!("sicompass: service switches hidden: {hidden:?}");
        let keys: Vec<&str> = hidden.iter().map(String::as_str).collect();
        for p in renderer.providers.iter_mut() {
            p.set_hidden_setting_keys(&keys);
        }
        for tab in &mut renderer.tabs {
            for p in tab.providers.iter_mut() {
                p.set_hidden_setting_keys(&keys);
            }
        }
    }
    rebuild_settings_ffon(renderer);
    sicompass_ui::list::create_list_current_layer(renderer);
    renderer.needs_redraw = true;
}

/// What to do about one plugin after the folders changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PluginChange {
    /// Approved (or provided by this computer) and not loaded yet.
    Load(String),
    /// Gone from the folders, or no longer approved.
    Unload(String),
    /// Loaded, and replaced by another version on disk.
    Reload(String),
}

/// Whether a discovered plugin may run here: one this computer's
/// configuration provides always, one in the user's folder once they
/// approved it as it is, and neither if it needs a newer app.
fn may_run(p: &DiscoveredPlugin, approvals: &std::collections::HashMap<String, String>) -> bool {
    !needs_newer_app(&p.manifest)
        && (p.origin == PluginOrigin::System
            || crate::plugin_manifest::is_approved(&p.manifest, approvals))
}

/// What changed between the plugins `before` and the plugins `now`, for a
/// renderer where `loaded` says whether a plugin is running. A name a
/// built-in program uses is never touched.
fn plugin_changes(
    before: &[DiscoveredPlugin],
    now: &[DiscoveredPlugin],
    approvals: &std::collections::HashMap<String, String>,
    loaded: &dyn Fn(&str) -> bool,
) -> Vec<PluginChange> {
    let builtin = |name: &str| {
        sicompass_sdk::builtin_manifests()
            .iter()
            .any(|m| m.name == name || name_matches_provider(&m.display_name, name))
    };
    let same = |a: &DiscoveredPlugin, b: &DiscoveredPlugin| {
        a.dir == b.dir
            && a.entry_path == b.entry_path
            && a.manifest.version == b.manifest.version
            && sicompass_sdk::plugin_abi::approval_fingerprint(&a.manifest)
                == sicompass_sdk::plugin_abi::approval_fingerprint(&b.manifest)
    };
    let mut changes = Vec::new();
    for p in before {
        let name = &p.manifest.name;
        if !builtin(name) && loaded(name) && !now.iter().any(|n| &n.manifest.name == name) {
            changes.push(PluginChange::Unload(name.clone()));
        }
    }
    for p in now {
        let name = &p.manifest.name;
        if builtin(name) {
            continue;
        }
        let runs = may_run(p, approvals);
        match (loaded(name), runs) {
            (true, false) => changes.push(PluginChange::Unload(name.clone())),
            (false, true) => changes.push(PluginChange::Load(name.clone())),
            (true, true) => {
                let replaced = before
                    .iter()
                    .find(|b| &b.manifest.name == name)
                    .is_none_or(|b| !same(b, p));
                if replaced {
                    changes.push(PluginChange::Reload(name.clone()));
                }
            }
            (false, false) => {}
        }
    }
    changes
}

/// Hold back, for one look, the unload of a plugin that is gone from the list
/// while its folder is still there. Returns the changes to make now and the
/// plugins held.
///
/// A plugin drops out of the list whenever its `plugin.json` cannot be read,
/// and that happens for a moment while something rewrites it: git, Dropbox, an
/// editor, or a version bump in a checkout a debug build links to. The plugin
/// was then unloaded and loaded again a second later, which restarts its
/// program at its root: the text editor jumped to "/" in the middle of work.
/// One removed for good loses its folder (the Store's uninstall), and goes at
/// once. One still unreadable on the next look goes then (`held` names it).
fn hold_vanished(
    changes: Vec<PluginChange>,
    before: &[DiscoveredPlugin],
    now: &[DiscoveredPlugin],
    held: &[String],
    exists: &dyn Fn(&Path) -> bool,
) -> (Vec<PluginChange>, Vec<DiscoveredPlugin>) {
    let mut keep = Vec::new();
    let mut hold = Vec::new();
    for change in changes {
        if let PluginChange::Unload(name) = &change {
            let vanished = !now.iter().any(|n| &n.manifest.name == name);
            if vanished
                && !held.contains(name)
                && let Some(p) = before.iter().find(|b| &b.manifest.name == name)
                && exists(&p.dir)
            {
                hold.push(p.clone());
                continue;
            }
        }
        keep.push(change);
    }
    (keep, hold)
}

/// Where a tab's cursor was in a program about to be reloaded: `tab` is
/// `None` for the active tab.
struct Place {
    tab: Option<usize>,
    path: String,
    id: sicompass_sdk::ffon::IdArray,
}

/// Every tab whose cursor is in the program `name`.
fn places_in(renderer: &AppRenderer, name: &str) -> Vec<Place> {
    let at = |providers: &[Box<dyn Provider>], id: &sicompass_sdk::ffon::IdArray| {
        let idx = id.get(0)?;
        let p = providers.get(idx)?;
        name_matches_provider(name, p.name()).then(|| p.current_path().to_owned())
    };
    let mut places = Vec::new();
    if let Some(path) = at(&renderer.providers, &renderer.current_id) {
        places.push(Place {
            tab: None,
            path,
            id: renderer.current_id.clone(),
        });
    }
    for (i, tab) in renderer.tabs.iter().enumerate() {
        if i == renderer.active_tab {
            continue;
        }
        if let Some(path) = at(&tab.providers, &tab.current_id) {
            places.push(Place {
                tab: Some(i),
                path,
                id: tab.current_id.clone(),
            });
        }
    }
    places
}

/// Walk the reloaded program `name` back down to each of its `places`. Its new
/// instance starts at its root, and without this the tab stayed there (and the
/// next key press saved it there).
fn return_to_places(renderer: &mut AppRenderer, name: &str, places: Vec<Place>) {
    for place in places {
        let providers = match place.tab {
            None => &renderer.providers,
            Some(i) => &renderer.tabs[i].providers,
        };
        let Some(idx) = providers
            .iter()
            .position(|p| name_matches_provider(name, p.name()))
        else {
            continue;
        };
        let mut id = place.id;
        id.set(0, idx);
        match place.tab {
            None => renderer.rebuild_and_clamp(&place.path, id),
            Some(i) => renderer.rebuild_parked_tab(i, &place.path, id),
        }
    }
}

/// The names of the loaded programs, in the order of the root list.
fn program_names(renderer: &AppRenderer) -> Vec<String> {
    let names = renderer.providers.iter().map(|p| p.name().to_owned());
    names.collect()
}

/// Move the undo history of every tab along with the programs, whose places in the root
/// list were `before` until some came or went. An entry names its program by that place:
/// left as it was, Ctrl+Z after an install went into the program that has the place now,
/// at a level that program does not have. The steps of a program that is gone go too.
fn move_timelines(renderer: &mut AppRenderer, before: &[String]) {
    let now = program_names(renderer);
    let place = |old: usize| {
        let name = before.get(old)?;
        now.iter().position(|n| n == name)
    };
    for timeline in &mut renderer.tab_timelines {
        // `position` counts the undone entries, which are the last ones.
        let undone_from = timeline.entries.len().saturating_sub(timeline.position);
        let entries = std::mem::take(&mut timeline.entries);
        for (i, mut entry) in entries.into_iter().enumerate() {
            if move_entry(&mut entry, &place) {
                timeline.entries.push(entry);
            } else if i >= undone_from {
                timeline.position -= 1;
            } else {
                timeline.removed += 1;
            }
        }
        // The next edit starts an entry of its own.
        timeline.last_text_id = None;
        timeline.coalesce_break = true;
    }
}

/// Put `place` of each program position in `entry` in its place. `false` when one of the
/// programs it names is gone.
fn move_entry(
    entry: &mut sicompass_sdk::timeline::TimelineEntry,
    place: &dyn Fn(usize) -> Option<usize>,
) -> bool {
    use sicompass_sdk::ffon::IdArray;
    use sicompass_sdk::timeline::TimelineEntry as E;
    let move_id = |id: &mut IdArray| match id.get(0) {
        Some(old) => place(old).map(|new| id.set(0, new)).is_some(),
        None => true,
    };
    let move_idx = |idx: &mut usize| place(*idx).map(|new| *idx = new).is_some();
    match entry {
        E::Navigate {
            provider_idx,
            from_id,
            to_id,
            ..
        } => move_idx(provider_idx) && move_id(from_id) && move_id(to_id),
        E::TextChunk { id, .. } | E::Structural { id, .. } => move_id(id),
        E::FsOp {
            provider_idx, id, ..
        }
        | E::ImapOp {
            provider_idx, id, ..
        }
        | E::ChatOp {
            provider_idx, id, ..
        } => move_idx(provider_idx) && move_id(id),
        E::ProviderOp { provider_idx, .. } => move_idx(provider_idx),
        // One program's, so they all go or none does.
        E::Visual { entries, .. } => entries.iter_mut().all(|e| move_entry(e, place)),
    }
}

/// Follow the plugin folders and the approvals, whoever changed them: this
/// app's Store, another sicompass, the desicompass superkey (which shows the
/// Store in a session), or the user by hand. A plugin installed and approved
/// is loaded in every tab, one removed or no longer approved is unloaded, and
/// one replaced by an update is reloaded, with its settings section.
///
/// Called every frame. It looks at the folders once a second, or at once when
/// `force` is set, and reads the plugins again only when their stamp changed.
pub fn follow_plugins_folder(renderer: &mut AppRenderer, force: bool) {
    let mut follow = FOLLOW.lock().unwrap_or_else(|e| e.into_inner());
    // Not seeded: this renderer did not load the plugins (a test's), so there
    // is nothing to compare with.
    let Some(f) = follow.as_mut() else {
        return;
    };
    if !force
        && f.checked
            .is_some_and(|t| t.elapsed() < PLUGINS_CHECK_INTERVAL)
    {
        return;
    }
    f.checked = Some(std::time::Instant::now());
    let stamp = folder_stamp();
    if !force && stamp == f.stamp {
        return;
    }
    f.stamp = stamp;
    let now = discover_user_plugins();
    let approvals = crate::plugin_manifest::read_approvals();
    let before = std::mem::replace(&mut f.known, now.clone());
    let held_before = std::mem::take(&mut f.held);
    drop(follow);

    let changes = {
        let r: &AppRenderer = renderer;
        let loaded = |name: &str| {
            r.providers
                .iter()
                .any(|p| name_matches_provider(name, p.name()))
        };
        plugin_changes(&before, &now, &approvals, &loaded)
    };
    let (changes, held) = hold_vanished(changes, &before, &now, &held_before, &|d| d.exists());
    if !held.is_empty() {
        let mut follow = FOLLOW.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(f) = follow.as_mut() {
            // Still known, so the next look compares with them, and that look
            // happens whether or not anything else changes on disk.
            f.held = held.iter().map(|p| p.manifest.name.clone()).collect();
            f.known.extend(held);
            f.stamp.clear();
        }
    }
    if changes.is_empty() {
        *user_plugin_cache().lock().unwrap() = now;
        return;
    }
    let places: Vec<(String, Vec<Place>)> = changes
        .iter()
        .filter_map(|c| match c {
            PluginChange::Reload(name) => Some((name.clone(), places_in(renderer, name))),
            _ => None,
        })
        .collect();
    let programs_before = program_names(renderer);
    // Unload under the old manifests, so the right settings section goes.
    for change in &changes {
        if let PluginChange::Unload(name) | PluginChange::Reload(name) = change {
            eprintln!("sicompass: plugins: {change:?}");
            disable_provider(renderer, name);
            propagate_disable_to_parked_tabs(renderer, name);
        }
    }
    *user_plugin_cache().lock().unwrap() = now;
    for change in &changes {
        if let PluginChange::Load(name) | PluginChange::Reload(name) = change {
            if matches!(change, PluginChange::Load(_)) {
                eprintln!("sicompass: plugins: {change:?}");
            }
            enable_provider(renderer, name);
            propagate_enable_to_parked_tabs(renderer, name);
        }
    }
    for (name, places) in places {
        return_to_places(renderer, &name, places);
    }
    move_timelines(renderer, &programs_before);
    tell_stores(renderer);
    rebuild_settings_ffon(renderer);
    sicompass_ui::list::create_list_current_layer(renderer);
    renderer.needs_redraw = true;
    // A plugin just loaded has its switch's row: hide it now if its tier is
    // not held, rather than at the next look.
    follow_services(renderer, true);
}

/// Start [`follow_plugins_folder`]'s interval now, as if it had just looked,
/// without looking. For tests: how long an install in another process takes
/// is up to the machine, so a test that checks a change waits for the next
/// look restarts the clock here once the change is made.
#[doc(hidden)]
pub fn mark_plugins_checked() {
    let mut follow = FOLLOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = follow.as_mut() {
        f.checked = Some(std::time::Instant::now());
    }
}

/// Inject setting entries from a `BuiltinManifest` into the settings provider.
/// Called from both the startup load loop and `enable_provider` so hot-enable
/// registers identical settings to startup-enable.
fn inject_builtin_manifest_settings(
    settings: &mut dyn Provider,
    manifest: &sicompass_sdk::BuiltinManifest,
) {
    use sicompass_sdk::SettingKind;
    for s in &manifest.settings {
        match s.kind {
            SettingKind::Text => {
                settings.add_text_setting(&s.section, &s.label, &s.key, &s.default);
            }
            SettingKind::Password => {
                settings.add_password_setting(&s.section, &s.label, &s.key, &s.default);
            }
            SettingKind::Checkbox => {
                settings.add_checkbox_setting(&s.section, &s.label, &s.key, s.default_checked);
            }
            SettingKind::Radio => {
                let opts: Vec<&str> = s.options.iter().map(String::as_str).collect();
                settings.add_radio_setting(&s.section, &s.label, &s.key, &opts, &s.default);
            }
        }
    }
}

/// Instantiate a built-in provider by name via the SDK factory registry.
///
/// Accepts both display names with spaces (e.g. `"chat client"`) and the
/// compact factory keys (e.g. `"chatclient"`).  Tries the exact name first,
/// then strips spaces as a fallback so callers from `instantiate_user_plugin`
/// (which uses `manifest.name`) work without conversion.
fn instantiate_builtin(name: &str) -> Option<Box<dyn Provider>> {
    // Try exact name first (e.g. "text editor", "filebrowser").
    if let Some(p) = sicompass_sdk::create_provider_by_name(name) {
        return Some(p);
    }
    // Fallback: try with spaces stripped (e.g. "chat client" → "chatclient").
    let compact: String = name.chars().filter(|&c| c != ' ').collect();
    sicompass_sdk::create_provider_by_name(&compact)
}

/// Instantiate a user plugin (a plugin process, or a built-in by `factory`) from
/// its discovered manifest.
///
/// Rejects plugins whose `minAppVersion` exceeds the running app version: the
/// plugin may already be on disk from an update, but if it declares it needs a
/// newer app than this one, loading it would risk a protocol it cannot speak.
/// Logging makes the skip visible.
fn instantiate_user_plugin(plugin: &DiscoveredPlugin) -> Option<Loaded> {
    instantiate_user_plugin_approved(plugin, &crate::plugin_manifest::read_approvals())
}

/// [`instantiate_user_plugin`] with the user's approvals handed in.
fn instantiate_user_plugin_approved(
    plugin: &DiscoveredPlugin,
    approvals: &std::collections::HashMap<String, String>,
) -> Option<Loaded> {
    let m = &plugin.manifest;

    if needs_newer_app(m) {
        eprintln!(
            "sicompass: skipping plugin '{}' — needs app >= {} but running {}",
            m.name,
            m.min_app_version.as_deref().unwrap_or_default(),
            env!("CARGO_PKG_VERSION")
        );
        return None;
    }

    match m.plugin_type {
        PluginType::Process => {
            let plugin_dir = plugin.dir.as_path();
            // A plugin runs with the user's rights, so it loads only once they
            // approved it, which the Store records when they install it. One
            // this computer's configuration provides is not asked about.
            let grants = match plugin.origin {
                PluginOrigin::System => crate::plugin_manifest::approved_grants(m),
                PluginOrigin::User => crate::plugin_manifest::grants_for(m, approvals),
            };
            let grants = match grants {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("sicompass: plugin '{}' was not loaded: {e}", m.name);
                    return None;
                }
            };
            match crate::plugin_host::ProcessProvider::open_asleep(crate::plugin_host::Spec {
                entry_path: &plugin.entry_path,
                plugin_name: &m.name,
                // Settings are injected under the display name, so that is the
                // section the plugin's settings are read back from.
                settings_section: &m.display_name,
                plugin_dir,
                markup: m.markup,
                grants,
                env: Vec::new(),
            }) {
                Ok(p) => Some(Loaded::Asleep(Box::new(p))),
                // This error says *why*: a program that would not start, a
                // protocol it does not speak, a panic during `init`.
                Err(e) => {
                    eprintln!("sicompass: plugin '{}' was not loaded: {e}", m.name);
                    None
                }
            }
        }
        PluginType::Factory => instantiate_builtin(&m.name).map(Loaded::Running),
    }
}

/// Whether `m`'s `minAppVersion` is newer than this app.
fn needs_newer_app(m: &PluginManifest) -> bool {
    let Some(min) = m.min_app_version.as_deref() else {
        return false;
    };
    match (
        semver::Version::parse(min.trim_start_matches('v')),
        semver::Version::parse(env!("CARGO_PKG_VERSION")),
    ) {
        (Ok(min_v), Ok(cur_v)) => min_v > cur_v,
        _ => false,
    }
}

/// Inject a plugin manifest's settings entries into the settings provider.
fn inject_plugin_settings(settings: &mut dyn Provider, manifest: &PluginManifest) {
    use crate::plugin_manifest::SettingKind;
    for s in &manifest.settings {
        match s.kind {
            SettingKind::Text => {
                let default = crate::plugin_manifest::expand_home(&s.default);
                settings.add_text_setting(&manifest.display_name, &s.label, &s.key, &default);
            }
            SettingKind::Password => {
                settings.add_password_setting(&manifest.display_name, &s.label, &s.key, &s.default);
            }
            SettingKind::Checkbox => {
                settings.add_checkbox_setting(
                    &manifest.display_name,
                    &s.label,
                    &s.key,
                    s.default_checked,
                );
            }
            SettingKind::Radio => {
                let opts: Vec<&str> = s.options.iter().map(String::as_str).collect();
                settings.add_radio_setting(
                    &manifest.display_name,
                    &s.label,
                    &s.key,
                    &opts,
                    &s.default,
                );
            }
        }
    }
}

/// Discover the installed plugins and register every one that loads: an
/// installed plugin is always in the root list. One the user copied in by hand
/// loads once they approve it in the Store (`instantiate_user_plugin`).
///
/// When `settings` is `Some`, also configures the settings provider
/// (per-plugin settings, sections, versions) — done once at initial load, and
/// only for the plugins that loaded, so one waiting for approval has no
/// settings section either. New tabs pass `None`: they reuse the
/// already-configured shared settings provider and must only instantiate fresh
/// provider instances, so settings is left untouched. The set of registered
/// providers is identical regardless of `settings`, keeping provider indices
/// stable across tabs.
fn load_user_plugins(renderer: &mut AppRenderer, mut settings: Option<&mut dyn Provider>) {
    let discovered = discover_user_plugins();

    // Populate the global cache so hot-enable can find manifests later.
    *user_plugin_cache().lock().unwrap() = discovered.clone();
    // The initial load is what the follower compares with from now on.
    if settings.is_some() {
        seed_plugins_follow(&discovered);
    }

    for plugin in &discovered {
        let m = &plugin.manifest;

        let Some(p) = instantiate_user_plugin(plugin) else {
            eprintln!(
                "sicompass: failed to load plugin '{}' from {}",
                m.name,
                plugin.entry_path.display()
            );
            continue;
        };
        let (p, row) = p.into_row(&mut renderer.error_message);
        renderer.ffon.push(row);
        renderer.providers.push(p);

        if let Some(s) = settings.as_deref_mut() {
            inject_plugin_settings(s, m);
            s.add_settings_section(&m.display_name);

            // Announce the load once, on the initial pass: every later tab
            // starts its own copy, and three identical lines at startup is
            // noise.
            if m.plugin_type == PluginType::Process {
                eprintln!(
                    "sicompass: loaded plugin '{}' {}",
                    m.name,
                    m.version.as_deref().unwrap_or("")
                );
            }

            // Third-party plugin version: prefer plugin.json's `version`
            // field; fall back to the provider's own `Provider::version()`.
            let v: Option<String> = m.version.clone().or_else(|| {
                renderer
                    .providers
                    .last()
                    .and_then(|p| p.version().map(|s| s.to_owned()))
            });
            if let Some(v) = v {
                s.set_section_version(&m.display_name, &v);
            }
        }
    }
    if let Some(s) = settings {
        seed_services_follow(s, &discovered);
    }
}

/// Move what built-ins kept outside the folder their plugin's storage is
/// now (`<data>/<plugin name>`, see `plugin_manifest::grants_for`), so it is
/// there when the plugin is installed: the terminal's command history and
/// the web browser's URL history (with its bookmarks) from the state folder,
/// and the browser's Chrome profile (cookies, logins) from the config folder.
///
/// Only into an empty place: something there already is newer than what is
/// left behind. A move that fails (another disk) leaves the old one where it
/// was, and the plugin starts without it.
fn migrate_builtin_data_to_plugins(state: &Path, config: &Path, data: &Path) {
    let moves = [
        (
            state.join("terminal").join("history"),
            data.join("terminal").join("history"),
        ),
        (
            state.join("webbrowser").join("history"),
            data.join("webbrowser").join("history"),
        ),
        (
            config.join("chrome-profile"),
            data.join("webbrowser").join("chrome").join("profile"),
        ),
    ];
    for (from, to) in moves {
        if !from.exists() || to.exists() {
            continue;
        }
        if let Some(parent) = to.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::rename(&from, &to) {
            eprintln!(
                "sicompass: could not move {} to {}: {e}",
                from.display(),
                to.display()
            );
        }
    }
}

/// The app's own rows in the Settings page's `sicompass` section.
///
/// `system` holds the machine's accessibility defaults, and `session` is true
/// in a desicompass session. Both are parameters so tests can supply them.
/// The core settings, with the accessibility rows taken from the session's
/// shared object when there is one, and from settings.json over the system
/// defaults when there is not.
fn register_accessibility_settings(
    settings: &mut dyn Provider,
    shared: Option<&Mutex<SharedAccessibility>>,
) {
    match shared {
        // In a desicompass session the accessibility settings are the
        // superkey's and the login screen's to change, so this page has none
        // of them: only what is sicompass's own. Their values still apply
        // here (`apply_shared_accessibility`, `follow_shared_accessibility`).
        Some(_) => {
            register_auto_update_check(settings);
            // The colour scheme row is built into the settings provider.
            settings.set_external_setting_keys(accessibility::ALL_KEYS);
        }
        None => register_core_settings(
            settings,
            &AccessibilitySettings::system(),
            sicompass_ui::session_mode::is_session_mode(),
        ),
    }
}

/// Put the shared accessibility values into effect at startup, in a session,
/// where no settings row exists to replay them. The screen reader starts here
/// too: in the session, sicompass is the one that owns it.
pub fn apply_shared_accessibility(
    renderer: &mut AppRenderer,
    shared: &Mutex<SharedAccessibility>,
    screen_reader: Option<&Mutex<ScreenReader>>,
) {
    let effective = shared.lock().unwrap_or_else(|e| e.into_inner()).effective();
    for key in accessibility::ALL_KEYS {
        let Some(value) = effective.get(key) else {
            continue;
        };
        if *key == KEY_SCREEN_READER {
            if value == "true"
                && let Some(sr) = screen_reader
            {
                apply_screen_reader(renderer, sr, &value);
            }
            continue;
        }
        // As the startup drain does: the locale was set before any provider
        // was built, so nothing needs re-fetching.
        apply_setting(renderer, key, &value, true);
    }
}

/// The update check, the one sicompass setting a session keeps on this page.
fn register_auto_update_check(settings: &mut dyn Provider) {
    // Checked at startup by `read_auto_update_check_setting` in main.rs.
    // Toggling at runtime only affects the next launch — we don't spawn /
    // cancel the updater thread on the fly.
    settings.add_checkbox_setting(
        "sicompass",
        "settings-checkbox-auto-update-check",
        "autoUpdateCheck",
        true,
    );
}

fn register_core_settings(
    settings: &mut dyn Provider,
    system: &AccessibilitySettings,
    session: bool,
) {
    // Core sicompass settings. Labels are Fluent message IDs so the settings
    // panel renders them in the user's chosen language; lib_settings reverses
    // the translation when the user clicks a toggle so settings.json stays
    // language-neutral.
    //
    // The accessibility defaults come from /etc/sicompass/accessibility.json
    // where it sets them (the desicompass NixOS module writes it, and the
    // login screen reads it too), so a machine set up for a blind user starts
    // that way for every new account. A value the user saved still wins.
    settings.add_radio_setting(
        "sicompass",
        "color scheme",
        "colorScheme",
        &["dark", "light"],
        system.color_scheme.as_deref().unwrap_or("dark"),
    );
    // Window maximize/restore is driven by the custom titlebar controls (the
    // `c` palette and corner buttons), so there is no settings checkbox for it.
    // The window still restores its last maximized state via `read_maximized`.
    settings.add_checkbox_setting(
        "sicompass",
        "settings-checkbox-shoulder-surfing-protection",
        "shoulderSurfingProtection",
        system.shoulder_surfing_protection.unwrap_or(false),
    );
    // Every animation and transition holds still. Shared like the others, so in a
    // session it is the superkey's and the login screen's row, not this one.
    settings.add_checkbox_setting(
        "sicompass",
        "settings-checkbox-reduce-motion",
        accessibility::KEY_REDUCE_MOTION,
        system.reduce_motion.unwrap_or(false),
    );
    // Only in a desicompass session, where nothing else starts a screen
    // reader. On any other desktop that desktop owns the screen reader, and a
    // second Orca started from here would fight it.
    if session {
        settings.add_checkbox_setting(
            "sicompass",
            "settings-checkbox-screen-reader",
            KEY_SCREEN_READER,
            system.screen_reader.unwrap_or(false),
        );
    }
    register_auto_update_check(settings);
    // Default coupled to read_font_scale's fallback so the radio selection and
    // the actual on-screen scale always agree — change DEFAULT_FONT_SCALE alone.
    let default_font_scale = system
        .font_scale
        .clone()
        .unwrap_or_else(|| format!("{DEFAULT_FONT_SCALE:.2}"));
    settings.add_radio_setting(
        "sicompass",
        "settings-radio-font-scale",
        "fontScale",
        &["1.00", "1.25", "1.50", "1.75", "2.00", "2.25", "2.50"],
        &default_font_scale,
    );
    settings.add_radio_setting(
        "sicompass",
        "settings-radio-language",
        "language",
        &["en-US", "nl-BE", "fr-BE", "de-BE"],
        system.language.as_deref().unwrap_or("en-US"),
    );
}

/// Read `sicompass.language` from settings.json. Returns `Some(lang)` only
/// when the value is one of the locales the language radio actually offers,
/// so a typo / stale value can't lock the UI to a missing bundle. Called
/// during startup before any provider is constructed, so the active locale
/// is set in time for the first `display_name()` / `fetch()` of every
/// provider — no English flash on launch.
fn read_language_from_config(path: &Path) -> Option<String> {
    const ALLOWED: &[&str] = &["en-US", "nl-BE", "fr-BE", "de-BE"];
    let data = std::fs::read_to_string(path).ok()?;
    let root: serde_json::Value = serde_json::from_str(&data).ok()?;
    let lang = root
        .get("sicompass")
        .and_then(|v| v.as_object())
        .and_then(|sc| sc.get("language"))
        .and_then(|v| v.as_str())?;
    if ALLOWED.contains(&lang) {
        Some(lang.to_owned())
    } else {
        None
    }
}

/// Drop the switches that used to choose which programs load: the old
/// `sicompass.programsToLoad` array, and the `"Available programs:"` section
/// that replaced it. Every installed program loads now. Runs at startup; with
/// neither present the file is left as it is.
fn drop_program_switches(path: &Path) {
    let Ok(data) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(serde_json::Value::Object(mut root)) = serde_json::from_str::<serde_json::Value>(&data)
    else {
        return;
    };
    let mut changed = root.remove("Available programs:").is_some();
    if let Some(sc) = root.get_mut("sicompass").and_then(|v| v.as_object_mut()) {
        changed |= sc.remove("programsToLoad").is_some();
    }
    if !changed {
        return;
    }
    // Write back atomically so a concurrent sicompass instance never reads a
    // truncated settings.json (which it would then rebuild from an empty map).
    if let Ok(json) = serde_json::to_string_pretty(&serde_json::Value::Object(root)) {
        let _ = sicompass_sdk::platform::atomic_write(path, &json);
    }
}

/// Move the built-in remote services' settings into the remote plugin's.
///
/// Remote services used to be one built-in program per server: a section named
/// after it with `remoteUrl` and `apiKey`. The
/// remote plugin (installed from the Store) serves them all from its own
/// section, `remote`, as one `name URL` per line in `servers` and one
/// `name key` per line in `apiKeys`. Runs once at startup; with nothing to move,
/// the file is left as it is. A `remote` section that already has servers is
/// never overwritten.
fn migrate_remotes_to_plugin(path: &Path) {
    let Ok(data) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(serde_json::Value::Object(mut root)) = serde_json::from_str::<serde_json::Value>(&data)
    else {
        return;
    };
    let remotes: Vec<(String, String, String)> = root
        .iter()
        .filter(|(name, _)| name.as_str() != "remote")
        .filter_map(|(name, v)| {
            let sec = v.as_object()?;
            let url = sec.get("remoteUrl")?.as_str()?.trim();
            (!url.is_empty()).then(|| {
                let key = sec
                    .get("apiKey")
                    .and_then(|k| k.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                (name.clone(), url.to_owned(), key)
            })
        })
        .collect();
    if remotes.is_empty() {
        return;
    }
    let has_servers = root
        .get("remote")
        .and_then(|r| r.get("servers"))
        .and_then(|s| s.as_str())
        .is_some_and(|s| !s.trim().is_empty());
    if !has_servers {
        // A name with a space would not survive "name URL", so it is joined.
        let line_name = |n: &str| n.split_whitespace().collect::<Vec<_>>().join("-");
        let servers: Vec<String> = remotes
            .iter()
            .map(|(n, url, _)| format!("{} {url}", line_name(n)))
            .collect();
        let keys: Vec<String> = remotes
            .iter()
            .filter(|(_, _, k)| !k.is_empty())
            .map(|(n, _, k)| format!("{} {k}", line_name(n)))
            .collect();
        let section = root
            .entry("remote".to_owned())
            .or_insert_with(|| serde_json::Value::Object(Default::default()));
        if let Some(m) = section.as_object_mut() {
            m.insert("servers".into(), servers.join("\n").into());
            if !keys.is_empty() {
                m.insert("apiKeys".into(), keys.join("\n").into());
            }
        }
    }
    for (name, _, _) in &remotes {
        root.remove(name);
    }
    if let Ok(json) = serde_json::to_string_pretty(&serde_json::Value::Object(root)) {
        let _ = sicompass_sdk::platform::atomic_write(path, &json);
    }
}

/// Migrate the renamed "editor" plugin to "text editor".
///
/// Renames the top-level `"editor"` settings section to `"text editor"` (and
/// its inner `"editorPath"` key to `"textEditorPath"`). Runs once at startup;
/// if no old keys are present the function is a no-op.
fn migrate_editor_to_text_editor(path: &Path) {
    let Ok(data) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&data) else {
        return;
    };
    let Some(obj) = root.as_object_mut() else {
        return;
    };

    let mut changed = false;

    // Move the "editor" section → "text editor", renaming "editorPath" inside.
    if let Some(mut section) = obj.remove("editor") {
        if let Some(sec) = section.as_object_mut()
            && let Some(v) = sec.remove("editorPath")
        {
            sec.entry("textEditorPath").or_insert(v);
        }
        // Merge into an existing "text editor" section rather than clobbering.
        match obj.get_mut("text editor").and_then(|v| v.as_object_mut()) {
            Some(existing) => {
                if let Some(sec) = section.as_object() {
                    for (k, v) in sec {
                        existing.entry(k.clone()).or_insert(v.clone());
                    }
                }
            }
            None => {
                obj.insert("text editor".to_owned(), section);
            }
        }
        changed = true;
    }

    if !changed {
        return;
    }

    // Write back atomically (see drop_program_switches).
    if let Ok(json) = serde_json::to_string_pretty(&root) {
        let _ = sicompass_sdk::platform::atomic_write(path, &json);
    }
}

/// Read `sicompass.maximized` from settings.json.
/// Returns `false` if absent, unparseable, or file missing.
pub fn read_maximized() -> bool {
    read_switch("maximized")
}

/// Persist `sicompass.maximized` to settings.json, preserving every other key.
///
/// The maximize/restore checkbox was removed from the settings UI, so this is
/// the sole writer of the window-state value (read back by [`read_maximized`]
/// at startup).
pub fn write_maximized(value: bool) {
    write_switch("maximized", value);
}

/// Read `sicompass.metaShown` from settings.json: whether `m` left the meta of the
/// lists on screen. Hidden if absent.
pub fn read_meta_shown() -> bool {
    read_switch("metaShown")
}

/// Persist `sicompass.metaShown`, which has no row in the settings: `m` is its only writer.
pub fn write_meta_shown(value: bool) {
    write_switch("metaShown", value);
}

/// A switch in the `sicompass` section that has no row in the settings.
fn read_switch(key: &str) -> bool {
    sicompass_sdk::platform::main_config_path().is_some_and(|path| read_switch_at(&path, key))
}

fn read_switch_at(path: &std::path::Path, key: &str) -> bool {
    let Ok(data) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&data) else {
        return false;
    };
    let val = root
        .get("sicompass")
        .and_then(|v| v.as_object())
        .and_then(|s| s.get(key));
    match val {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => s == "true",
        _ => false,
    }
}

/// Write one of them. Mirrors the settings provider's safe merge-write: load the
/// existing root, set the one key, atomic-write the whole file back. Aborts —
/// leaving the file intact — if it exists but can't be read or parsed, so a
/// transient failure never wipes the user's config.
fn write_switch(key: &str, value: bool) {
    if let Some(path) = sicompass_sdk::platform::main_config_path() {
        write_switch_at(&path, key, value);
    }
}

fn write_switch_at(path: &std::path::Path, key: &str, value: bool) {
    // Only touch the file when the value actually changes — never rewrite
    // (and so never reformat / "refresh") settings.json for a no-op toggle.
    if read_switch_at(path, key) == value {
        return;
    }
    if let Some(parent) = path.parent() {
        sicompass_sdk::platform::make_dirs(parent);
    }
    // Only a genuinely missing file may start from scratch; an existing but
    // unreadable/corrupt file is left untouched rather than clobbered.
    let mut root = match std::fs::read_to_string(path) {
        Ok(data) => match serde_json::from_str::<serde_json::Value>(&data) {
            Ok(serde_json::Value::Object(m)) => m,
            _ => return,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(_) => return,
    };

    let sec = root
        .entry("sicompass".to_owned())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if let serde_json::Value::Object(m) = sec {
        m.insert(key.to_owned(), serde_json::Value::Bool(value));
    }
    if let Ok(json) = serde_json::to_string_pretty(&serde_json::Value::Object(root)) {
        let _ = sicompass_sdk::platform::atomic_write(path, &json);
    }
}

/// Read `sicompass.tabs` and `sicompass.activeTab` from settings.json and
/// apply them to `r`. Falls back to the existing single-tab default if either
/// key is absent or unparseable.
///
/// `tabs` is a JSON-encoded array of `{"id":[u, ...], "path":"…"}` objects.
/// Tabs whose first index points to a provider that is no longer registered
/// (e.g. the program was disabled) are dropped; if everything is filtered out,
/// the existing default is preserved.
pub fn load_tabs_state(r: &mut sicompass_ui::app_state::AppRenderer) {
    let Some(path) = sicompass_sdk::platform::main_config_path() else {
        return;
    };
    let Ok(data) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&data) else {
        return;
    };
    let Some(sec) = root.get("sicompass").and_then(|v| v.as_object()) else {
        return;
    };
    apply_tabs_section(r, sec);
}

/// Apply the parsed `sicompass` settings section to `r`. Split out from
/// [`load_tabs_state`] so tests can exercise the reconciliation logic without
/// depending on the global config path.
pub fn apply_tabs_section(
    r: &mut sicompass_ui::app_state::AppRenderer,
    sec: &serde_json::Map<String, serde_json::Value>,
) {
    use sicompass_sdk::ffon::IdArray;
    use sicompass_ui::app_state::TabSnapshot;

    // The bootstrap live set is `[content…, settings]`; every tab shares the
    // same provider ordering, so this count gates persisted `current_id[0]`
    // values for all of them.
    let provider_count = r.providers.len();

    // Parse the persisted nav entries (id + active provider path) per tab,
    // dropping any whose provider index no longer exists. Each keeps the index
    // it was saved at, so `activeTab` and `tabMru` can follow it when a tab
    // before it is dropped.
    let parsed: Vec<(usize, IdArray, String, bool)> = sec
        .get("tabs")
        .and_then(|v| v.as_str())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        .and_then(|v| match v {
            serde_json::Value::Array(a) => Some(a),
            _ => None,
        })
        .map(|arr| {
            arr.into_iter()
                .enumerate()
                .filter_map(|(saved, v)| {
                    let obj = v.as_object()?;
                    let ids = obj.get("id")?.as_array()?;
                    let path = obj.get("path")?.as_str()?.to_owned();
                    // Absent in configs written by older builds — the `false` default is
                    // the ordinary "descend into the saved path" restore.
                    let on_path = obj.get("onPath").and_then(|v| v.as_bool()).unwrap_or(false);
                    let mut id = IdArray::new();
                    for n in ids {
                        id.push(n.as_u64()? as usize);
                    }
                    // The program by name, where this build has it now. A
                    // plugin that failed to start, or one added before it,
                    // moves every saved position after it. Absent in configs
                    // written by older builds, which keep the saved position.
                    if let Some(name) = obj.get("program").and_then(|v| v.as_str()) {
                        let now = r.providers.iter().position(|p| p.name() == name)?;
                        if id.depth() > 0 {
                            id.set(0, now);
                        }
                    }
                    match id.get(0) {
                        Some(pi) if pi < provider_count && id.depth() > 0 => {
                            Some((saved, id, path, on_path))
                        }
                        _ => None,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    if !parsed.is_empty() {
        // Saved tab index -> where that tab is now, `None` for a dropped tab.
        let saved_len = parsed.last().map_or(0, |t| t.0 + 1);
        let mut remap: Vec<Option<usize>> = vec![None; saved_len];
        for (now, t) in parsed.iter().enumerate() {
            remap[t.0] = Some(now);
        }
        // Capture the bootstrap content provider names BEFORE detaching, so
        // each freshly built tab mirrors them exactly (count + order).
        let content_n = r.providers.len().saturating_sub(1);
        let content_names: Vec<String> = r.providers[..content_n]
            .iter()
            .map(|p| p.name().to_owned())
            .collect();

        // Each restored tab gets its own independent content-provider set.
        // The first tab reuses the already-live bootstrap set; the rest are
        // built fresh. For each we attach the set, rebuild its saved provider
        // path, then park it back out into the tab record.
        let mut tabs: Vec<TabSnapshot> = Vec::with_capacity(parsed.len());
        for (i, (_, id, path, on_path)) in parsed.into_iter().enumerate() {
            let (cp, cf) = if i == 0 {
                r.detach_content()
            } else {
                build_content_set_from_names(r, &content_names)
            };
            r.attach_content(cp, cf);
            if on_path {
                r.rebuild_on_path(&path, id);
            } else {
                r.rebuild_and_clamp(&path, id);
            }
            let current_id = r.current_id.clone();
            // `rebuild_on_path` leaves the provider at `path` on success, and at
            // the deepest level it could reach when a directory has gone missing,
            // so read the live value back rather than re-storing what was saved.
            let provider_path = sicompass_ui::app_state::active_provider_path(r);
            let (cp, cf) = r.detach_content();
            tabs.push(TabSnapshot {
                current_id,
                provider_path,
                providers: cp,
                ffon: cf,
                mode: None,
            });
        }
        r.tabs = tabs;
        // Keep `tab_timelines` parallel to `tabs` (invariant relied on by
        // `active_timeline_mut()`).
        r.tab_timelines
            .resize_with(r.tabs.len(), sicompass_ui::app_state::Timeline::new);

        // Resolve the active tab and the switcher's order, then make the active
        // tab's parked content the live set.
        let saved_mru = sec.get("tabMru").and_then(|v| v.as_str());
        let saved_active = sec
            .get("activeTab")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<usize>().ok());
        let (active, mru) = restored_tab_order(saved_active, saved_mru, &remap, r.tabs.len());
        r.active_tab = active;
        r.tab_mru = mru;
        let cp = std::mem::take(&mut r.tabs[active].providers);
        let cf = std::mem::take(&mut r.tabs[active].ffon);
        r.attach_content(cp, cf);
        r.current_id = r.tabs[active].current_id.clone();
        r.list_index = r.current_id.last().unwrap_or(0);
        sicompass_ui::handlers::close_oldest_tabs(r);
        return;
    }

    // No persisted tabs: keep the single bootstrap tab. Keep timelines parallel
    // and apply the active tab's saved nav (path is empty by default → no-op).
    r.tab_timelines
        .resize_with(r.tabs.len(), sicompass_ui::app_state::Timeline::new);
    if r.active_tab >= r.tabs.len() {
        r.active_tab = 0;
    }
    r.reset_mru_default(r.active_tab);
    r.load_active_tab();
}

/// The active tab and the tab switcher's most-recent-first order to restore,
/// from the saved `activeTab` and `tabMru` (a JSON array of tab indices).
///
/// `remap[saved]` is where the tab saved at `saved` is now, `None` when it was
/// dropped (its program is gone), and `len` is how many tabs were restored.
/// Saved indices are mapped through it. The order keeps each restored tab once,
/// appends any it did not name in index order, and always leads with the active
/// tab. With no saved order (a config from an older build) or one that cannot
/// be read, that gives "active, then 0, 1, 2…". An active tab that was dropped
/// falls back to the most recent tab that is left.
pub fn restored_tab_order(
    saved_active: Option<usize>,
    saved_mru: Option<&str>,
    remap: &[Option<usize>],
    len: usize,
) -> (usize, Vec<usize>) {
    let now = |saved: usize| remap.get(saved).copied().flatten().filter(|&i| i < len);
    let mut order: Vec<usize> = Vec::with_capacity(len);
    let saved_order: Vec<u64> = saved_mru
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    for saved in saved_order {
        if let Some(i) = usize::try_from(saved).ok().and_then(now)
            && !order.contains(&i)
        {
            order.push(i);
        }
    }
    let active = saved_active
        .and_then(now)
        .or_else(|| order.first().copied())
        .unwrap_or(0)
        .min(len.saturating_sub(1));
    order.retain(|&i| i != active);
    order.insert(0, active);
    for i in 0..len {
        if !order.contains(&i) {
            order.push(i);
        }
    }
    (active, order)
}

/// Default on-screen font scale when `sicompass.fontScale` is not set (matches
/// the `fontScale` radio's default in `load_programs`).
pub const DEFAULT_FONT_SCALE: f32 = 1.75;

/// [`read_font_scale`], from the session's shared accessibility object when
/// there is one.
pub fn read_font_scale_with(shared: Option<&Mutex<SharedAccessibility>>) -> f32 {
    match shared {
        Some(sh) => accessibility::font_scale_value(
            sh.lock()
                .unwrap_or_else(|e| e.into_inner())
                .effective()
                .font_scale
                .as_deref(),
        ),
        None => read_font_scale(),
    }
}

/// Read `sicompass.fontScale` from settings.json.
/// Returns [`DEFAULT_FONT_SCALE`] if absent or unparseable. Clamped to [1.0, 2.5].
pub fn read_font_scale() -> f32 {
    let fallback = || {
        AccessibilitySettings::system()
            .font_scale
            .map(|s| accessibility::font_scale_value(Some(&s)))
            .unwrap_or(DEFAULT_FONT_SCALE)
    };
    let Some(path) = sicompass_sdk::platform::main_config_path() else {
        return fallback();
    };
    let Ok(data) = std::fs::read_to_string(&path) else {
        return fallback();
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&data) else {
        return fallback();
    };
    let raw = root
        .get("sicompass")
        .and_then(|v| v.as_object())
        .and_then(|s| s.get("fontScale"))
        .and_then(|v| {
            v.as_str()
                .map(|s| s.to_owned())
                .or_else(|| v.as_f64().map(|f| f.to_string()))
        });
    raw.and_then(|s| s.parse::<f32>().ok())
        .map(|f| f.clamp(1.0, 2.5))
        .unwrap_or_else(fallback)
}

/// Enable a provider by name at runtime (hot-load).
///
/// Checks built-in names first, then looks up the `USER_PLUGIN_CACHE` for
/// user-installed plugins. An unknown name is logged and ignored.
///
/// The new provider is inserted alphabetically by name between the filebrowser
/// (always index 0) and settings (always last). If the current root navigation
/// index points at or after the insertion point, it is incremented so the
/// selection stays on the same provider.
pub fn enable_provider(renderer: &mut AppRenderer, name: &str) {
    // Never double-load an already-registered provider.
    if renderer
        .providers
        .iter()
        .any(|p| name_matches_provider(name, p.name()))
    {
        return;
    }

    // Try built-ins first.
    if let Some(provider) = instantiate_builtin(name) {
        let manifest = sicompass_sdk::builtin_manifests()
            .into_iter()
            .find(|m| m.display_name == name || m.name == name);
        insert_provider_alphabetically(
            renderer,
            provider,
            Some(Box::new(move |settings: &mut dyn Provider| {
                if let Some(ref m) = manifest {
                    inject_builtin_manifest_settings(settings, m);
                }
            })),
            None,
        );
        return;
    }

    // Try user-plugin cache (clone to avoid holding the lock across provider init).
    let cached: Option<DiscoveredPlugin> = {
        let guard = user_plugin_cache().lock().unwrap();
        guard
            .iter()
            .find(|p| p.manifest.name == name || p.manifest.display_name == name)
            .cloned()
    };
    if let Some(plugin) = cached
        && let Some(provider) = instantiate_user_plugin(&plugin)
    {
        // The same settings entries a startup load injects
        // (`load_user_plugins`); without them a plugin enabled at runtime
        // had an empty settings section until the next restart.
        let manifest = plugin.manifest.clone();
        insert_provider_in_section(
            renderer,
            provider,
            Some(Box::new(move |settings: &mut dyn Provider| {
                inject_plugin_settings(settings, &manifest);
            })),
            plugin.manifest.version.clone(),
            Some(plugin.manifest.display_name.clone()),
        );
        return;
    }

    eprintln!("sicompass: cannot enable unknown provider '{name}'");
}

/// Sort all currently registered providers (and their ffon entries) alphabetically
/// by name (case-insensitive). Call this before registering settings so settings
/// stays last.
fn sort_providers_alphabetically(renderer: &mut AppRenderer) {
    let len = renderer.providers.len();
    if len <= 1 {
        return;
    }
    let mut pairs: Vec<(Box<dyn Provider>, FfonElement)> = renderer
        .providers
        .drain(..)
        .zip(renderer.ffon.drain(..))
        .collect();
    pairs.sort_by(|(a, _), (b, _)| {
        a.name()
            .to_ascii_lowercase()
            .cmp(&b.name().to_ascii_lowercase())
    });
    let (providers, ffon): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    renderer.providers = providers;
    renderer.ffon = ffon;
}

/// Settings entries to inject for a provider being inserted (see
/// [`insert_provider_alphabetically`]).
type ExtraSettings = Option<Box<dyn FnOnce(&mut dyn Provider)>>;

/// Insert a provider at the alphabetically correct position.
///
/// Settings (last index) is never displaced. All other providers (including
/// filebrowser) participate in alphabetical ordering.
/// The insertion point is found by scanning indices `0..len-1` and picking
/// the first slot where the existing provider's name sorts after the new name
/// (case-insensitive ASCII). Falls back to just before settings.
///
/// `extra_settings` — optional closure called on the settings provider (the
/// last entry) after the section is registered: the settings entries to inject.
fn insert_provider_alphabetically(
    renderer: &mut AppRenderer,
    provider: Box<dyn Provider>,
    extra_settings: ExtraSettings,
    manifest_version: Option<String>,
) {
    insert_provider_in_section(
        renderer,
        Loaded::Running(provider),
        extra_settings,
        manifest_version,
        None,
    );
}

/// [`insert_provider_alphabetically`], with the settings section named by the
/// caller. A user plugin's section is its manifest's `displayName`, as at
/// startup (`load_user_plugins`), where its settings are injected; the name the
/// guest reports for itself may differ.
fn insert_provider_in_section(
    renderer: &mut AppRenderer,
    loaded: Loaded,
    extra_settings: ExtraSettings,
    manifest_version: Option<String>,
    section: Option<String>,
) {
    let (provider, root) = loaded.into_row(&mut renderer.error_message);
    let display_name = provider.display_name();

    // Find insertion index: anywhere before settings (last).
    let settings_idx = renderer.providers.len().saturating_sub(1);
    let new_name_lower = provider.name().to_ascii_lowercase();
    // Determine the canonical settings section name before consuming `provider`.
    let section_name = section.unwrap_or_else(|| {
        sicompass_sdk::builtin_manifests()
            .into_iter()
            .find(|m| name_matches_provider(&m.display_name, provider.name()))
            .map(|m| m.display_name)
            .unwrap_or_else(|| display_name.clone())
    });
    let mut insert_idx = settings_idx; // default: just before settings
    for i in 0..settings_idx {
        if renderer.providers[i].name().to_ascii_lowercase() > new_name_lower {
            insert_idx = i;
            break;
        }
    }

    let provider_version: Option<String> =
        manifest_version.or_else(|| provider.version().map(|s| s.to_owned()));

    renderer.ffon.insert(insert_idx, root);
    renderer.providers.insert(insert_idx, provider);
    if let Some(settings) = renderer.providers.last_mut() {
        settings.add_settings_section(&section_name);
        if let Some(v) = &provider_version {
            settings.set_section_version(&section_name, v);
        }
        if let Some(cb) = extra_settings {
            cb(settings.as_mut());
        }
    }
    rebuild_settings_ffon(renderer);

    // Adjust root navigation index if it points at or after the insertion point.
    if let Some(root_idx) = renderer.current_id.get(0)
        && root_idx >= insert_idx
    {
        renderer.current_id.set(0, root_idx + 1);
    }
}

/// Disable and remove a provider by name.
pub fn disable_provider(renderer: &mut AppRenderer, name: &str) {
    let Some(idx) = renderer
        .providers
        .iter()
        .position(|p| name_matches_provider(name, p.name()))
    else {
        return;
    };

    let removed_provider_name = renderer.providers[idx].name().to_owned();
    // Use the builtin manifest display_name for section removal when available.
    // For user plugins, fall back to the provider name itself (which equals manifest.display_name).
    let removed_section_name = sicompass_sdk::builtin_manifests()
        .into_iter()
        .find(|m| name_matches_provider(&m.display_name, &removed_provider_name))
        .map(|m| m.display_name)
        .unwrap_or_else(|| {
            // Check user plugin cache for display_name
            let guard = user_plugin_cache().lock().unwrap();
            guard
                .iter()
                .find(|p| {
                    p.manifest.name == removed_provider_name
                        || p.manifest.display_name == removed_provider_name
                })
                .map(|p| p.manifest.display_name.clone())
                .unwrap_or(removed_provider_name.clone())
        });
    renderer.ffon.remove(idx);
    renderer.providers.remove(idx);

    // Remove the settings section for the disabled program and rebuild.
    if let Some(settings) = renderer.providers.last_mut() {
        settings.remove_settings_section(&removed_section_name);
    }
    rebuild_settings_ffon(renderer);

    // Keep the cursor on the program it was in, as
    // `propagate_disable_to_parked_tabs` does for the other tabs. Only
    // clamping left it one program too far whenever an earlier one went, and
    // inside the next program's tree when its own went; the insert of a
    // reloaded program then added one more.
    let max_root = renderer.ffon.len().saturating_sub(1);
    if let Some(root_idx) = renderer.current_id.get(0) {
        if root_idx == idx {
            let mut id = sicompass_sdk::ffon::IdArray::new();
            id.push(idx.min(max_root));
            renderer.current_id = id;
            renderer.list_index = idx.min(max_root);
        } else if root_idx > idx {
            renderer.current_id.set(0, root_idx - 1);
        }
    }
}

/// Propagate a just-enabled provider to every INACTIVE tab's parked content set
/// so the program list stays identical across tabs. The active tab is
/// skipped (already handled by [`enable_provider`], whose changes live in
/// `renderer.providers`). Each parked tab gets its OWN fresh instance, so other
/// tabs' running shells are left untouched.
fn propagate_enable_to_parked_tabs(renderer: &mut AppRenderer, name: &str) {
    let active = renderer.active_tab;
    for i in 0..renderer.tabs.len() {
        if i == active {
            continue;
        }
        // Skip tabs that somehow already have it (idempotent).
        if renderer.tabs[i]
            .providers
            .iter()
            .any(|p| name_matches_provider(name, p.name()))
        {
            continue;
        }
        let Some(loaded) = reinstantiate_provider(name) else {
            continue;
        };
        let (provider, root) = loaded.into_row(&mut renderer.error_message);
        let new_name_lower = provider.name().to_ascii_lowercase();

        let tab = &mut renderer.tabs[i];
        let mut insert_idx = tab.providers.len();
        for j in 0..tab.providers.len() {
            if tab.providers[j].name().to_ascii_lowercase() > new_name_lower {
                insert_idx = j;
                break;
            }
        }
        tab.ffon.insert(insert_idx, root);
        tab.providers.insert(insert_idx, provider);
        // Keep the parked cursor on the same provider it pointed at.
        if let Some(root_idx) = tab.current_id.get(0)
            && root_idx >= insert_idx
        {
            tab.current_id.set(0, root_idx + 1);
        }
    }
}

/// Propagate a just-disabled provider's removal to every INACTIVE tab's parked
/// content set. Dropping the parked instance fires its Drop (killing that tab's
/// shell for a terminal), which is the intended teardown.
fn propagate_disable_to_parked_tabs(renderer: &mut AppRenderer, name: &str) {
    let active = renderer.active_tab;
    for i in 0..renderer.tabs.len() {
        if i == active {
            continue;
        }
        let tab = &mut renderer.tabs[i];
        let Some(idx) = tab
            .providers
            .iter()
            .position(|p| name_matches_provider(name, p.name()))
        else {
            continue;
        };
        tab.ffon.remove(idx);
        tab.providers.remove(idx);
        // Fix the parked cursor's provider index.
        let max_root = tab.ffon.len().saturating_sub(1);
        if let Some(root_idx) = tab.current_id.get(0) {
            if root_idx == idx {
                // The provider the cursor was in is gone — collapse to a shallow
                // id at the clamped position.
                let mut id = sicompass_sdk::ffon::IdArray::new();
                id.push(idx.min(max_root));
                tab.current_id = id;
            } else if root_idx > idx {
                tab.current_id.set(0, root_idx - 1);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Apply pending settings from the queue
// ---------------------------------------------------------------------------

/// Drain the settings queue and apply each (key, value) pair to `app`.
///
/// `skip_enable` — `true` for the initial drain at startup: Store events are
/// ignored (the plugins in `plugins/` were already registered by
/// [`load_programs`]), and so are the runtime-only steps of a few settings.
pub fn apply_pending_settings(
    renderer: &mut AppRenderer,
    queue: &SettingsQueue,
    skip_enable: bool,
) {
    apply_pending_settings_with(renderer, queue, skip_enable, None);
}

/// [`apply_pending_settings`], also starting or stopping `screen_reader` when
/// the `screenReader` setting arrives.
pub fn apply_pending_settings_with(
    renderer: &mut AppRenderer,
    queue: &SettingsQueue,
    skip_enable: bool,
    screen_reader: Option<&Mutex<ScreenReader>>,
) {
    let events: Vec<SettingEvent> = {
        let mut q = queue.lock().unwrap();
        q.drain(..).collect()
    };

    for (key, value) in events {
        if key == KEY_SCREEN_READER
            && let Some(sr) = screen_reader
        {
            apply_screen_reader(renderer, sr, &value);
        }
        apply_setting(renderer, &key, &value, skip_enable);
    }
}

/// Follow a change another process (the superkey) made to the session's
/// shared accessibility object: apply it as if it had been chosen here, and
/// show it in the settings rows. Called every frame; the object itself
/// throttles how often it looks at the files.
///
/// The screen reader is started and stopped here too. In a session, this
/// process is the one that owns it, whoever flipped the switch.
pub fn follow_shared_accessibility(
    renderer: &mut AppRenderer,
    shared: &Mutex<SharedAccessibility>,
    screen_reader: Option<&Mutex<ScreenReader>>,
) {
    let changed = shared.lock().unwrap_or_else(|e| e.into_inner()).poll();
    if changed.is_empty() {
        return;
    }
    for (key, value) in &changed {
        if *key == KEY_SCREEN_READER
            && let Some(sr) = screen_reader
        {
            apply_screen_reader(renderer, sr, value);
        }
        // Also tells the settings provider, whose row updates silently.
        apply_setting(renderer, key, value, false);
    }
    rebuild_settings_ffon(renderer);
    sicompass_ui::list::create_list_current_layer(renderer);
    renderer.needs_redraw = true;
}

/// Start or stop the session's screen reader. The setting only exists in a
/// desicompass session (see `load_programs`), so this never runs elsewhere.
fn apply_screen_reader(renderer: &mut AppRenderer, sr: &Mutex<ScreenReader>, value: &str) {
    let mut sr = sr.lock().unwrap_or_else(|e| e.into_inner());
    if value != "true" {
        sr.stop();
        return;
    }
    match sr.start() {
        // Orca attaches before it listens for events; the first cursor move
        // tells it which row has focus (see `a11y_refocus_on_move`).
        Ok(()) => renderer.a11y_refocus_on_move = true,
        Err(e) => report_screen_reader_failure(renderer, e),
    }
}

fn report_screen_reader_failure(renderer: &mut AppRenderer, e: std::io::Error) {
    let error = e.to_string();
    eprintln!("sicompass: could not start the screen reader: {error}");
    let mut args = sicompass_sdk::localize::Args::new();
    args.set("error", error);
    renderer.error_message =
        sicompass_sdk::localize::t_args("settings-screen-reader-failed", &args);
}

fn apply_setting(renderer: &mut AppRenderer, key: &str, value: &str, skip_enable: bool) {
    if matches!(key, PLUGIN_INSTALLED | PLUGIN_UPDATED | PLUGIN_REMOVED) {
        if !skip_enable {
            apply_store_change(renderer);
        }
        return;
    }

    match key {
        // colorScheme, shoulderSurfingProtection, fontScale: shared with the
        // login screen, so they are applied by the renderer's own code.
        k if accessibility::apply_display(renderer, k, value) => {}
        // The text editor's own setting, for the renderer: only that knows where the
        // cursor is, which a relative number counts from.
        sicompass_ui::app_state::LINE_NUMBERS_SETTING => {
            renderer.line_numbers = sicompass_ui::app_state::LineNumbers::from_setting(value);
            renderer.needs_redraw = true;
        }
        "maximized" => {
            // During the startup settings drain (skip_enable=true) the window
            // builder flag already handles the initial maximize state, so skip
            // queuing a redundant runtime request.  Only set pending_maximized
            // for live checkbox toggles (skip_enable=false).
            if !skip_enable {
                renderer.pending_maximized = Some(value == "true");
            }
        }
        "saveFolder" => {
            renderer.save_folder_path = value.to_owned();
        }
        // The Store redeemed a token here: it saved the certificate and
        // ticked the service switches the payment turned on. Show them now
        // rather than at the next look.
        "licenseRedeemToken" if !skip_enable => follow_services(renderer, true),
        "language" => {
            // Switch the active locale on every t() / t_args() call from now
            // on, then (a) re-key every provider's root Obj so the root
            // program list flips immediately (display_name() is translation-
            // backed for every provider) and (b) re-fetch the active
            // provider so its children flip too. Inactive providers' deeper
            // children re-fetch lazily on next navigation — but a sibling that
            // was already expanded (e.g. the tutorial) caches its FFON subtree
            // and would otherwise never re-translate, so collapse those inactive
            // providers back to a lazy root.
            sicompass_sdk::localize::set_locale(value);
            sicompass_ui::provider::refresh_all_provider_root_keys(renderer);
            // The re-fetch + inactive-collapse below are RUNTIME-only relocalize
            // steps: they re-translate an already-expanded, now-stale FFON tree
            // after the user flips the language radio. During the startup drain
            // (skip_enable=true) the provider roots were *just* built by
            // `load_programs`, already in the configured locale (set before any
            // provider was constructed). Running the collapse there wipes those
            // freshly built roots back to empty children, and since the restored
            // cursor lands directly in an inactive provider (e.g. the tutorial at
            // depth 2) without re-navigating, its list renders blank until a
            // manual refresh. So gate these on a live (non-startup) change.
            if !skip_enable {
                let group = radio_group_at_cursor(renderer);
                sicompass_ui::provider::refresh_current_directory(renderer);
                if let Some(group) = group {
                    back_into_radio_group(renderer, group);
                }
                sicompass_ui::provider::collapse_inactive_for_relocalize(renderer);
                // Re-announce in the new locale so the screen reader switches
                // voice even when the focused control's text is unchanged.
                renderer.speak_language_change();
            }
        }
        _ => {}
    }

    // Broadcast to all providers so they can react to settings that affect them
    // (e.g. chatHomeserver → ChatClientProvider, sortOrder → FilebrowserProvider).
    // Cover BOTH the active tab's live providers AND every inactive tab's parked
    // providers, so a setting change reaches all tabs, not just the visible one.
    // (The active tab's own slot has empty parked vectors, so no double-apply.)
    for provider in &mut renderer.providers {
        provider.on_setting_change(key, value);
    }
    for tab in &mut renderer.tabs {
        for provider in &mut tab.providers {
            provider.on_setting_change(key, value);
        }
    }
}

/// The radio group the cursor is inside, as [`back_into_radio_group`] finds it again.
struct RadioGroupAtCursor {
    /// The group's own row.
    id: sicompass_sdk::ffon::IdArray,
    /// Its choices, each as it reads with no tags.
    choices: Vec<String>,
    /// The choice the cursor is on.
    at: usize,
}

fn radio_choices(group: &sicompass_sdk::ffon::FfonObject) -> Vec<String> {
    use sicompass_sdk::ffon::FfonElement;
    group
        .children
        .iter()
        .map(|choice| match choice {
            FfonElement::Str(text) => sicompass_sdk::tags::strip_display(text),
            FfonElement::Obj(obj) => sicompass_sdk::tags::strip_display(&obj.key),
        })
        .collect()
}

fn radio_group_at_cursor(renderer: &AppRenderer) -> Option<RadioGroupAtCursor> {
    use sicompass_sdk::ffon::get_ffon_at_id;
    let mut id = renderer.current_id.clone();
    let at = id.pop()?;
    let group = get_ffon_at_id(&renderer.ffon, &id)?
        .get(id.last()?)?
        .as_obj()
        .filter(|group| sicompass_sdk::tags::has_radio(&group.key))?;
    Some(RadioGroupAtCursor {
        id,
        choices: radio_choices(group),
        at,
    })
}

/// A new language re-sorts the rows of a settings section, because they are sorted by
/// what they say. So the group the cursor was in has moved, and its old place holds
/// another row. Find it among its siblings by its choices, which are the same in every
/// language where this matters (the language group's are each in their own), and put
/// the cursor back on the same choice. If nothing matches the cursor stays where the
/// refresh left it.
fn back_into_radio_group(renderer: &mut AppRenderer, group: RadioGroupAtCursor) {
    use sicompass_sdk::ffon::get_ffon_at_id;
    let Some(found) = get_ffon_at_id(&renderer.ffon, &group.id).and_then(|rows| {
        rows.iter().enumerate().find_map(|(index, row)| {
            let obj = row
                .as_obj()
                .filter(|obj| sicompass_sdk::tags::has_radio(&obj.key))?;
            (radio_choices(obj) == group.choices).then(|| (index, obj.key.clone()))
        })
    }) else {
        return;
    };
    let (index, key) = found;
    let mut id = group.id;
    id.set_last(index);
    id.push(group.at);
    renderer.current_id = id;
    // Its name is in the provider's path too, in the language it was entered in.
    if let Some(provider) = renderer
        .current_id
        .get(0)
        .and_then(|i| renderer.providers.get_mut(i))
    {
        provider.pop_path();
        provider.push_path(&sicompass_sdk::tags::strip_display(&key));
    }
    sicompass_ui::list::create_list_current_layer(renderer);
    renderer.list_index = group.at;
    renderer.needs_redraw = true;
}

// ---------------------------------------------------------------------------
// Config helpers
// ---------------------------------------------------------------------------

/// Return true if `display_name` matches `provider_name` when spaces are ignored.
/// e.g., "chat client" matches "chatclient".
pub fn name_matches_provider(display_name: &str, provider_name: &str) -> bool {
    if display_name == provider_name {
        return true;
    }
    let stripped: String = display_name.chars().filter(|&c| c != ' ').collect();
    stripped == provider_name
}

/// The built-ins that are `always_enabled` (the Store), without the ones the
/// superkey shows when `session` is true.
fn always_enabled_builtins(session: bool) -> Vec<sicompass_sdk::BuiltinManifest> {
    sicompass_sdk::builtin_manifests()
        .into_iter()
        .filter(|m| m.always_enabled)
        .filter(|m| !session || !SESSION_OWNED_PROGRAMS.contains(&m.name.as_str()))
        .collect()
}

/// The display names of the built-ins that are not `always_enabled`, without
/// the ones the superkey shows when `session` is true.
fn builtin_programs(session: bool) -> Vec<String> {
    let names = sicompass_sdk::builtin_manifests()
        .into_iter()
        .filter(|m| !m.always_enabled)
        .map(|m| m.display_name)
        .collect();
    session_filtered(names, session)
}

#[cfg(test)]
mod tests {
    use super::restored_tab_order;

    #[test]
    fn restored_tab_order_follows_the_saved_order() {
        let remap = [Some(0), Some(1), Some(2)];
        assert_eq!(
            restored_tab_order(Some(2), Some("[2,0,1]"), &remap, 3),
            (2, vec![2, 0, 1])
        );
    }

    #[test]
    fn restored_tab_order_without_a_saved_order_is_the_default() {
        let remap = [Some(0), Some(1), Some(2)];
        assert_eq!(
            restored_tab_order(Some(1), None, &remap, 3),
            (1, vec![1, 0, 2])
        );
        assert_eq!(
            restored_tab_order(None, None, &remap, 3),
            (0, vec![0, 1, 2])
        );
        assert_eq!(
            restored_tab_order(Some(1), Some("not json"), &remap, 3),
            (1, vec![1, 0, 2])
        );
    }

    #[test]
    fn restored_tab_order_leads_with_the_active_tab_and_names_each_tab_once() {
        let remap = [Some(0), Some(1), Some(2)];
        // Garbage, duplicates and an order that disagrees with the active tab.
        assert_eq!(
            restored_tab_order(Some(1), Some("[9,0,0,2]"), &remap, 3),
            (1, vec![1, 0, 2])
        );
        // An active tab past the end falls back to the most recent one.
        assert_eq!(
            restored_tab_order(Some(7), Some("[2,1]"), &remap, 3),
            (2, vec![2, 1, 0])
        );
    }

    #[test]
    fn restored_tab_order_maps_through_dropped_tabs() {
        // Saved tab 1 was dropped, 2 and 3 moved down to 1 and 2.
        let remap = [Some(0), None, Some(1), Some(2)];
        assert_eq!(
            restored_tab_order(Some(3), Some("[3,1,0,2]"), &remap, 3),
            (2, vec![2, 0, 1])
        );
        // The active tab itself was dropped: the most recent one left leads.
        assert_eq!(
            restored_tab_order(Some(1), Some("[1,2,0,3]"), &remap, 3),
            (1, vec![1, 0, 2])
        );
    }

    use super::*;
    use crate::plugin_manifest::{PluginManifest, PluginType};
    use sicompass_sdk::ffon::FfonElement;
    use sicompass_sdk::provider::Provider;
    use sicompass_ui::app_state::AppRenderer;
    use std::io::Write;

    fn write_config(json: &str) -> tempfile::NamedTempFile {
        let f = tempfile::NamedTempFile::new().expect("temp file");
        std::fs::write(f.path(), json).expect("write");
        f
    }

    #[test]
    fn read_language_returns_allowed_locale() {
        let f = write_config(r#"{"sicompass":{"language":"nl-BE"}}"#);
        assert_eq!(
            read_language_from_config(f.path()),
            Some("nl-BE".to_owned())
        );
    }

    #[test]
    fn read_language_ignores_unknown_locale() {
        // Typo / stale value must NOT propagate to set_locale — otherwise the
        // UI would lock to a bundle that doesn't exist.
        let f = write_config(r#"{"sicompass":{"language":"klingon"}}"#);
        assert_eq!(read_language_from_config(f.path()), None);
    }

    #[test]
    fn read_language_returns_none_when_missing() {
        let f = write_config(r#"{"sicompass":{"colorScheme":"dark"}}"#);
        assert_eq!(read_language_from_config(f.path()), None);
    }

    #[test]
    fn read_language_returns_none_when_file_absent() {
        let missing = std::env::temp_dir().join("sicompass-no-such-file-xyz.json");
        let _ = std::fs::remove_file(&missing);
        assert_eq!(read_language_from_config(&missing), None);
    }

    #[test]
    fn read_language_returns_none_when_malformed() {
        let f = write_config("{not json");
        assert_eq!(read_language_from_config(f.path()), None);
    }

    struct MockProv {
        name: String,
    }
    impl MockProv {
        fn new(n: &str) -> Self {
            MockProv { name: n.to_owned() }
        }
    }
    impl Provider for MockProv {
        fn name(&self) -> &str {
            &self.name
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            vec![]
        }
    }

    // --- name_matches_provider ---

    #[test]
    fn name_matches_exact() {
        assert!(name_matches_provider("tutorial", "tutorial"));
    }

    #[test]
    fn name_matches_with_spaces() {
        assert!(name_matches_provider("chat client", "chatclient"));
    }

    #[test]
    fn name_no_match() {
        assert!(!name_matches_provider("chat client", "emailclient"));
    }

    #[test]
    fn name_matches_web_browser() {
        assert!(name_matches_provider("web browser", "webbrowser"));
    }

    #[test]
    fn name_matches_empty_strings() {
        assert!(name_matches_provider("", ""));
    }

    #[test]
    fn name_matches_trailing_spaces() {
        assert!(name_matches_provider("chat ", "chat"));
    }

    // --- register_provider ---

    #[test]
    fn register_provider_adds_to_renderer() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("test")));
        assert_eq!(r.providers.len(), 1);
        assert_eq!(r.ffon.len(), 1);
    }

    // --- focus_onboarding ---

    /// The two passive version lines the real `sicompass` section carries, in
    /// the same localized shape `SettingsProvider::fetch` renders them. Both are
    /// untagged `Str`s, which is exactly what `focus_onboarding` must not
    /// mistake for the onboarding body.
    fn version_lines() -> [String; 2] {
        sicompass_settings::register_translations();
        [
            format!(
                "{}: {}",
                sicompass_sdk::localize::t("settings-label-version-app"),
                env!("CARGO_PKG_VERSION")
            ),
            format!(
                "{}: {}",
                sicompass_sdk::localize::t("settings-label-version-sdk"),
                sicompass_settings::SDK_VERSION
            ),
        ]
    }

    /// Build a renderer whose last provider mimics the settings FFON layout:
    /// settings root → sicompass section (first child) → sorted children. The
    /// version lines and the onboarding body are the real localized strings, so
    /// the test tracks whatever locale is active. Order here is deliberately not
    /// body-last-by-accident, to prove the match is by content, not position.
    fn renderer_with_settings_layout() -> AppRenderer {
        let mut r = AppRenderer::new();
        // A content provider at index 0 (settings is always last).
        r.ffon.push(FfonElement::new_obj("file browser"));

        let [app_line, sdk_line] = version_lines();
        let mut sicompass = FfonElement::new_obj("sicompass");
        let sc = sicompass.as_obj_mut().unwrap();
        sc.push(FfonElement::Str("<checkbox>auto update".to_owned())); // #0 tagged
        sc.push(FfonElement::Str(app_line)); // #1 app version
        sc.push(FfonElement::Str(sdk_line)); // #2 SDK version
        sc.push(FfonElement::Str(
            sicompass_sdk::localize::t("settings-onboarding-body"), // #3 = body
        ));

        let mut settings = FfonElement::new_obj("settings");
        settings.as_obj_mut().unwrap().push(sicompass);
        r.ffon.push(settings);
        r
    }

    #[test]
    fn focus_onboarding_targets_the_body_line() {
        let mut r = renderer_with_settings_layout();
        focus_onboarding(&mut r);
        // [settings_idx = 1, sicompass = first child, body at child index 3] —
        // past both untagged version lines, which a negative match would have
        // grabbed first.
        assert_eq!(r.current_id.as_slice(), &[1, 0, 3]);
    }

    #[test]
    fn focus_onboarding_noop_without_body() {
        let mut r = AppRenderer::new();
        let mut settings = FfonElement::new_obj("settings");
        let mut sicompass = FfonElement::new_obj("sicompass");
        // Only the two version lines — no onboarding body.
        for line in version_lines() {
            sicompass.as_obj_mut().unwrap().push(FfonElement::Str(line));
        }
        settings.as_obj_mut().unwrap().push(sicompass);
        r.ffon.push(settings);
        let before = r.current_id.as_slice().to_vec();
        focus_onboarding(&mut r);
        assert_eq!(
            r.current_id.as_slice(),
            before.as_slice(),
            "focus is left untouched when there is no onboarding line"
        );
    }

    #[test]
    fn register_provider_multiple() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("a")));
        register_provider(&mut r, Box::new(MockProv::new("b")));
        register_provider(&mut r, Box::new(MockProv::new("c")));
        assert_eq!(r.providers.len(), 3);
        assert_eq!(r.providers[1].name(), "b");
    }

    // --- disable_provider ---

    #[test]
    fn disable_provider_removes_by_name() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("keep")));
        register_provider(&mut r, Box::new(MockProv::new("remove")));
        disable_provider(&mut r, "remove");
        assert_eq!(r.providers.len(), 1);
        assert_eq!(r.providers[0].name(), "keep");
    }

    #[test]
    fn disable_provider_removes_first() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("first")));
        register_provider(&mut r, Box::new(MockProv::new("second")));
        disable_provider(&mut r, "first");
        assert_eq!(r.providers.len(), 1);
        assert_eq!(r.providers[0].name(), "second");
    }

    #[test]
    fn disable_provider_not_found_is_noop() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("keep")));
        disable_provider(&mut r, "nonexistent");
        assert_eq!(r.providers.len(), 1);
    }

    #[test]
    fn disable_provider_removes_middle() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("a")));
        register_provider(&mut r, Box::new(MockProv::new("b")));
        register_provider(&mut r, Box::new(MockProv::new("c")));
        disable_provider(&mut r, "b");
        assert_eq!(r.providers.len(), 2);
        assert_eq!(r.providers[0].name(), "a");
        assert_eq!(r.providers[1].name(), "c");
    }

    fn ids(v: &[usize]) -> IdArray {
        let mut id = IdArray::new();
        for &n in v {
            id.push(n);
        }
        id
    }

    /// A program before the one the cursor is in goes: the cursor stays in
    /// its program, deep path and all.
    #[test]
    fn disabling_an_earlier_program_keeps_the_cursor_in_its_program() {
        let mut r = AppRenderer::new();
        for n in ["a", "b", "c", "settings"] {
            register_provider(&mut r, Box::new(MockProv::new(n)));
        }
        r.current_id = ids(&[2, 4, 1]);
        disable_provider(&mut r, "a");
        assert_eq!(r.current_id.as_slice(), &[1, 4, 1]);
        assert_eq!(r.providers[1].name(), "c");
    }

    /// Undo steps follow their program when others come and go, and those of a program
    /// that went go with it, undone or not.
    #[test]
    fn the_undo_history_moves_with_the_programs() {
        use sicompass_sdk::timeline::{NavKind, TimelineEntry};
        let step = |p: usize| TimelineEntry::Navigate {
            provider_idx: p,
            from_id: ids(&[p, 0]),
            to_id: ids(&[p, 0, 3]),
            from_path: Some("/".into()),
            to_path: Some("/x".into()),
            kind: NavKind::ArrowRight,
        };
        let mut r = AppRenderer::new();
        for n in ["a", "b", "c", "settings"] {
            register_provider(&mut r, Box::new(MockProv::new(n)));
        }
        let before = program_names(&r);
        r.tab_timelines[0].entries = vec![step(2), step(1), step(3), step(1), step(2)];
        // The last two are undone.
        r.tab_timelines[0].position = 2;
        disable_provider(&mut r, "b");
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("aa")), None, None);
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("ab")), None, None);
        move_timelines(&mut r, &before);
        assert_eq!(program_names(&r), ["a", "aa", "ab", "c", "settings"]);
        assert_eq!(r.tab_timelines[0].entries, [step(3), step(4), step(3)]);
        assert_eq!(r.tab_timelines[0].position, 1);
    }

    /// A step of many is moved, or dropped, as a whole.
    #[test]
    fn a_visual_step_in_the_undo_history_moves_with_its_program() {
        use sicompass_sdk::timeline::TimelineEntry;
        let visual = |p: usize| {
            let op = |n: usize| TimelineEntry::ProviderOp {
                provider_idx: p,
                command: format!("delete {n}"),
                payload: sicompass_sdk::ffon::FfonElement::new_str(""),
                label: String::new(),
            };
            TimelineEntry::Visual {
                id: 0,
                label: "delete 2 rows".into(),
                entries: vec![op(1), op(2)],
            }
        };
        let mut r = AppRenderer::new();
        for n in ["a", "b", "c", "settings"] {
            register_provider(&mut r, Box::new(MockProv::new(n)));
        }
        let before = program_names(&r);
        r.tab_timelines[0].entries = vec![visual(0), visual(2)];
        disable_provider(&mut r, "a");
        move_timelines(&mut r, &before);
        assert_eq!(r.tab_timelines[0].entries, [visual(1)]);
    }

    /// The program the cursor is in goes: the cursor goes back to the program
    /// list, rather than into the next program's tree at the old depth.
    #[test]
    fn disabling_the_cursors_program_puts_it_on_the_program_list() {
        let mut r = AppRenderer::new();
        for n in ["a", "b", "c", "settings"] {
            register_provider(&mut r, Box::new(MockProv::new(n)));
        }
        r.current_id = ids(&[1, 4, 1]);
        disable_provider(&mut r, "b");
        assert_eq!(r.current_id.as_slice(), &[1]);
        assert_eq!(r.list_index, 1);
    }

    /// Folders under a real directory, as the text editor lists them: one Obj
    /// per subfolder, sorted, its path the filesystem path.
    struct MockFs {
        path: String,
    }
    impl MockFs {
        fn at(root: &Path) -> Self {
            MockFs {
                path: root.to_string_lossy().into_owned(),
            }
        }
    }
    impl Provider for MockFs {
        fn name(&self) -> &str {
            "editor"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            let mut names: Vec<String> = std::fs::read_dir(&self.path)
                .map(|it| {
                    it.flatten()
                        .filter(|e| e.path().is_dir())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names.iter().map(FfonElement::new_obj).collect()
        }
        fn current_path(&self) -> &str {
            &self.path
        }
        fn set_current_path(&mut self, path: &str) {
            self.path = path.to_owned();
        }
        fn push_path(&mut self, segment: &str) {
            let mut p = PathBuf::from(&self.path);
            p.push(segment);
            self.path = p.to_string_lossy().into_owned();
        }
        fn pop_path(&mut self) {
            let mut p = PathBuf::from(&self.path);
            p.pop();
            self.path = p.to_string_lossy().into_owned();
        }
        fn path_is_filesystem(&self) -> bool {
            true
        }
    }

    /// A plugin reloaded while the cursor is deep inside it (an update, or its
    /// `plugin.json` rewritten in a checkout a debug build links). The new
    /// instance starts at its root; the tab must come back where it was, not
    /// at the root ("/" for the text editor) and not in the next program.
    #[test]
    fn a_reloaded_program_comes_back_where_the_cursor_was() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["a/x/deep", "b/y", "c/z/inner"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("alpha")));
        register_provider(&mut r, Box::new(MockFs::at(tmp.path())));
        register_provider(&mut r, Box::new(MockProv::new("zulu")));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        let path = tmp.path().join("c").join("z");
        let path = path.to_string_lossy().into_owned();
        // In `c/z`, on `inner`: [editor, c, z, inner].
        r.rebuild_and_clamp(&path, ids(&[1, 2, 0, 0]));
        assert_eq!(r.current_id.as_slice(), &[1, 2, 0, 0]);
        assert_eq!(r.providers[1].current_path(), path);

        let places = places_in(&r, "editor");
        disable_provider(&mut r, "editor");
        insert_provider_alphabetically(&mut r, Box::new(MockFs::at(tmp.path())), None, None);
        return_to_places(&mut r, "editor", places);

        assert_eq!(r.current_id.as_slice(), &[1, 2, 0, 0]);
        assert_eq!(r.providers[1].name(), "editor");
        assert_eq!(r.providers[1].current_path(), path);
    }

    /// A folder gained an entry before one on the saved path between two runs
    /// (a new dot-folder in the home folder, a new checkout beside the
    /// project). The saved row numbers all point one row too early below it;
    /// the restore must still find each folder by name and land in it, not
    /// pop back to that folder or to "/".
    #[test]
    fn a_restore_finds_each_folder_by_name_when_rows_moved() {
        let tmp = tempfile::tempdir().unwrap();
        for d in ["a", "c/z/inner"] {
            std::fs::create_dir_all(tmp.path().join(d)).unwrap();
        }
        let path = tmp.path().join("c").join("z");
        let path = path.to_string_lossy().into_owned();
        // Saved in `c/z`, on `inner`, while `c` was the second folder.
        let saved = ids(&[0, 1, 0, 0]);
        std::fs::create_dir_all(tmp.path().join("b")).unwrap();

        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockFs::at(tmp.path())));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        r.rebuild_and_clamp(&path, saved);

        assert_eq!(r.current_id.as_slice(), &[0, 2, 0, 0]);
        assert_eq!(r.providers[0].current_path(), path);
    }

    /// A tab saved with a cursor deeper than its path, as the reload bug left
    /// them: the editor restarted at "/" under a deep cursor, and walking back
    /// down to the folder repeated the levels above it in the saved id. The
    /// path is the truth, for a provider whose path segments are its levels.
    /// The restore popped one path segment per extra saved level, which left
    /// the editor's path folders above where the cursor showed it, and every
    /// folder entered after that listed a different folder.
    #[test]
    fn a_cursor_saved_deeper_than_its_path_is_restored_at_the_path() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("c/z/inner")).unwrap();
        let path = tmp.path().join("c").join("z");
        let path = path.to_string_lossy().into_owned();
        let below = tmp.path().components().count() - 1;
        // `c/z` is two levels below the root, but the saved id has three more.
        let mut saved = vec![0];
        saved.extend(std::iter::repeat_n(0, below));
        saved.extend([0, 0, 5, 5, 5, 0]);

        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockFs::at(Path::new("/"))));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        r.rebuild_and_clamp(&path, ids(&saved));

        assert_eq!(r.providers[0].current_path(), path, "path and cursor apart");
        assert_eq!(
            r.current_id.depth(),
            2 + below + 2,
            "the cursor is in `c/z`, on `inner`"
        );
    }

    /// [`a_reloaded_program_comes_back_where_the_cursor_was`] for a tab in the
    /// background, whose tree is not rebuilt when it is switched to.
    #[test]
    fn a_reloaded_program_comes_back_where_a_background_tab_was() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("c/z/inner")).unwrap();
        let path = tmp.path().join("c").join("z");
        let path = path.to_string_lossy().into_owned();
        let fresh = |r: &mut AppRenderer| {
            init_provider_root(Box::new(MockFs::at(tmp.path())), &mut r.error_message)
        };

        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("alpha")));
        register_provider(&mut r, Box::new(MockFs::at(tmp.path())));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        // A second tab, parked in `c/z` on `inner`.
        let (p, root) = fresh(&mut r);
        let mut tab =
            sicompass_ui::app_state::TabSnapshot::nav_only(ids(&[1, 0, 0, 0]), String::new());
        tab.providers = vec![Box::new(MockProv::new("alpha")), p];
        tab.ffon = vec![FfonElement::new_obj("alpha"), root];
        r.tabs.push(tab);
        r.rebuild_parked_tab(1, &path, ids(&[1, 0, 0, 0]));
        assert_eq!(r.tabs[1].provider_path, path);

        let places = places_in(&r, "editor");
        assert_eq!(places.len(), 1, "only the background tab is in it");
        // The reload, as `propagate_*_to_parked_tabs` do it: a new instance at
        // its root in the same slot.
        let (p, root) = fresh(&mut r);
        r.tabs[1].providers[1] = p;
        r.tabs[1].ffon[1] = root;
        return_to_places(&mut r, "editor", places);

        assert_eq!(r.tabs[1].current_id.as_slice(), &[1, 0, 0, 0]);
        assert_eq!(r.tabs[1].provider_path, path);
        assert_eq!(r.tabs[1].providers[1].current_path(), path);
        r.switch_to_tab(1);
        assert!(
            sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &r.current_id)
                .is_some_and(|s| !s.is_empty()),
            "the cursor points into a tree that is there"
        );
    }

    /// What the follower finds for `name` when its folder exists or not.
    fn vanished(held: &[&str], folder_there: bool) -> (Vec<PluginChange>, Vec<String>) {
        let demo = on_disk("demo", "1.0.0");
        let held: Vec<String> = held.iter().map(|s| s.to_string()).collect();
        let (changes, kept) = hold_vanished(
            vec![PluginChange::Unload("demo".into())],
            &[demo],
            &[],
            &held,
            &|_| folder_there,
        );
        (changes, kept.into_iter().map(|p| p.manifest.name).collect())
    }

    /// A `plugin.json` being rewritten cannot be read for a moment, and the
    /// plugin drops out of the list. That must not restart its program.
    #[test]
    fn a_plugin_gone_while_its_folder_is_there_waits_one_look() {
        assert_eq!(vanished(&[], true), (vec![], vec!["demo".to_owned()]));
        // Still gone at the next look: it goes.
        assert_eq!(
            vanished(&["demo"], true),
            (vec![PluginChange::Unload("demo".into())], vec![])
        );
    }

    /// The Store's uninstall removes the folder, and that unload is not held.
    #[test]
    fn a_plugin_whose_folder_is_gone_is_unloaded_at_once() {
        assert_eq!(
            vanished(&[], false),
            (vec![PluginChange::Unload("demo".into())], vec![])
        );
    }

    /// An unapproved plugin is still in the list, so it goes at once too.
    #[test]
    fn a_plugin_no_longer_approved_is_not_held() {
        let demo = on_disk("demo", "1.0.0");
        let (changes, held) = hold_vanished(
            vec![PluginChange::Unload("demo".into())],
            std::slice::from_ref(&demo),
            std::slice::from_ref(&demo),
            &[],
            &|_| true,
        );
        assert_eq!(changes, vec![PluginChange::Unload("demo".into())]);
        assert!(held.is_empty());
    }

    // --- sort_providers_alphabetically ---

    #[test]
    fn sort_providers_alphabetically_orders_by_name() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("tutorial")));
        register_provider(&mut r, Box::new(MockProv::new("chat client")));
        register_provider(&mut r, Box::new(MockProv::new("filebrowser")));
        sort_providers_alphabetically(&mut r);
        assert_eq!(r.providers[0].name(), "chat client");
        assert_eq!(r.providers[1].name(), "filebrowser");
        assert_eq!(r.providers[2].name(), "tutorial");
    }

    #[test]
    fn sort_providers_alphabetically_single_provider_noop() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("only")));
        sort_providers_alphabetically(&mut r);
        assert_eq!(r.providers.len(), 1);
        assert_eq!(r.providers[0].name(), "only");
    }

    // --- insert_provider_alphabetically ---

    #[test]
    fn insert_alphabetically_between_filebrowser_and_settings() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("filebrowser")));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("tutorial")), None, None);
        assert_eq!(r.providers.len(), 3);
        assert_eq!(r.providers[0].name(), "filebrowser");
        assert_eq!(r.providers[1].name(), "tutorial");
        assert_eq!(r.providers[2].name(), "settings");
    }

    #[test]
    fn insert_alphabetically_sorts_among_existing_providers() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("filebrowser")));
        register_provider(&mut r, Box::new(MockProv::new("tutorial")));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("chat client")), None, None);
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("email client")), None, None);
        assert_eq!(r.providers.len(), 5);
        assert_eq!(r.providers[0].name(), "chat client");
        assert_eq!(r.providers[1].name(), "email client");
        assert_eq!(r.providers[2].name(), "filebrowser");
        assert_eq!(r.providers[3].name(), "tutorial");
        assert_eq!(r.providers[4].name(), "settings");
    }

    #[test]
    fn insert_alphabetically_adjusts_current_id_when_before() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("filebrowser")));
        register_provider(&mut r, Box::new(MockProv::new("tutorial")));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        r.current_id.set_last(1);
        r.current_id.push(3);
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("chat client")), None, None);
        assert_eq!(r.current_id.get(0), Some(2));
        assert_eq!(r.current_id.get(1), Some(3));
    }

    #[test]
    fn insert_alphabetically_no_adjust_when_after() {
        let mut r = AppRenderer::new();
        register_provider(&mut r, Box::new(MockProv::new("filebrowser")));
        register_provider(&mut r, Box::new(MockProv::new("chat client")));
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        insert_provider_alphabetically(&mut r, Box::new(MockProv::new("tutorial")), None, None);
        assert_eq!(r.current_id.get(0), Some(0));
    }

    // --- apply_setting (colorScheme) ---

    #[test]
    fn apply_setting_line_numbers() {
        use sicompass_ui::app_state::{LINE_NUMBERS_SETTING, LineNumbers};
        let mut r = AppRenderer::new();
        assert_eq!(r.line_numbers, LineNumbers::None);
        apply_setting(&mut r, LINE_NUMBERS_SETTING, "relative", false);
        assert_eq!(r.line_numbers, LineNumbers::Relative);
        apply_setting(&mut r, LINE_NUMBERS_SETTING, "absolute", false);
        assert_eq!(r.line_numbers, LineNumbers::Absolute);
        apply_setting(&mut r, LINE_NUMBERS_SETTING, "none", false);
        assert_eq!(r.line_numbers, LineNumbers::None);
    }

    #[test]
    fn apply_setting_color_scheme_light() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "colorScheme", "light", false);
        assert_eq!(
            r.palette_theme,
            sicompass_ui::app_state::PaletteTheme::Light
        );
    }

    #[test]
    fn apply_setting_color_scheme_dark() {
        let mut r = AppRenderer::new();
        r.palette_theme = sicompass_ui::app_state::PaletteTheme::Light;
        apply_setting(&mut r, "colorScheme", "dark", false);
        assert_eq!(r.palette_theme, sicompass_ui::app_state::PaletteTheme::Dark);
    }

    #[test]
    fn apply_setting_color_scheme_unknown_defaults_dark() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "colorScheme", "solarized", false);
        assert_eq!(r.palette_theme, sicompass_ui::app_state::PaletteTheme::Dark);
    }

    #[test]
    fn palette_dark_background_is_black() {
        use sicompass_ui::app_state::{PALETTE_DARK, PALETTE_LIGHT};
        assert_eq!(PALETTE_DARK.background, 0x000000FF);
        assert_eq!(PALETTE_LIGHT.background, 0xFFFFFFFF);
    }

    #[test]
    fn palette_accessor_returns_dark_by_default() {
        use sicompass_ui::app_state::{PALETTE_DARK, PaletteTheme};
        let r = AppRenderer::new();
        assert_eq!(r.palette_theme, PaletteTheme::Dark);
        assert_eq!(r.palette().background, PALETTE_DARK.background);
    }

    // --- switches with no row in the settings (maximized, metaShown) ---

    #[test]
    fn whether_the_meta_is_shown_is_kept_beside_what_the_file_holds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert!(
            !read_switch_at(&path, "metaShown"),
            "hidden on a first start"
        );
        write_switch_at(&path, "metaShown", false);
        assert!(!path.exists(), "nothing to write");

        std::fs::write(&path, r#"{"sicompass":{"theme":"dark"},"notes":{"a":1}}"#).unwrap();
        write_switch_at(&path, "metaShown", true);
        assert!(read_switch_at(&path, "metaShown"));
        let saved: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["sicompass"]["theme"], "dark");
        assert_eq!(saved["notes"]["a"], 1);
        write_switch_at(&path, "metaShown", false);
        assert!(!read_switch_at(&path, "metaShown"));

        std::fs::write(&path, "not json").unwrap();
        write_switch_at(&path, "metaShown", true);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
    }

    // --- apply_setting (maximized) ---

    #[test]
    fn apply_setting_maximized_true_sets_pending() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "maximized", "true", false);
        assert_eq!(r.pending_maximized, Some(true));
    }

    #[test]
    fn apply_setting_maximized_false_sets_pending() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "maximized", "false", false);
        assert_eq!(r.pending_maximized, Some(false));
    }

    #[test]
    fn apply_setting_maximized_skipped_during_startup_drain() {
        let mut r = AppRenderer::new();
        // skip_enable=true simulates the startup drain; pending_maximized must stay None.
        apply_setting(&mut r, "maximized", "true", true);
        assert_eq!(r.pending_maximized, None);
    }

    #[test]
    fn apply_setting_font_scale_triggers_rebuild() {
        let mut r = AppRenderer::new();
        assert!(!r.rebuild_font_renderer);
        apply_setting(&mut r, "fontScale", "1.250", false);
        assert!(r.rebuild_font_renderer);
    }

    #[test]
    fn apply_setting_unknown_key_is_noop() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "unknownKey", "someValue", false);
        assert_eq!(r.pending_maximized, None);
        assert_eq!(r.palette_theme, sicompass_ui::app_state::PaletteTheme::Dark);
    }

    // --- migrate_builtin_data_to_plugins ---

    #[test]
    fn built_in_data_moves_to_where_its_plugin_keeps_it() {
        let root = tempfile::tempdir().unwrap();
        let (state, config, data) = (
            root.path().join("state"),
            root.path().join("config"),
            root.path().join("data"),
        );
        std::fs::create_dir_all(state.join("terminal")).unwrap();
        std::fs::write(state.join("terminal/history"), "ls\n").unwrap();
        std::fs::create_dir_all(state.join("webbrowser")).unwrap();
        std::fs::write(state.join("webbrowser/history"), "*https://kept.example\n").unwrap();
        std::fs::create_dir_all(config.join("chrome-profile/Default")).unwrap();
        std::fs::write(config.join("chrome-profile/Default/Cookies"), "c").unwrap();

        migrate_builtin_data_to_plugins(&state, &config, &data);

        assert_eq!(
            std::fs::read_to_string(data.join("terminal/history")).unwrap(),
            "ls\n"
        );
        assert_eq!(
            std::fs::read_to_string(data.join("webbrowser/history")).unwrap(),
            "*https://kept.example\n",
            "bookmarks come along"
        );
        assert!(
            data.join("webbrowser/chrome/profile/Default/Cookies")
                .exists()
        );
        assert!(
            !state.join("webbrowser/history").exists(),
            "moved, not copied"
        );
        assert!(!config.join("chrome-profile").exists());
    }

    #[test]
    fn built_in_data_never_overwrites_what_a_plugin_has() {
        let root = tempfile::tempdir().unwrap();
        let (state, config, data) = (
            root.path().join("state"),
            root.path().join("config"),
            root.path().join("data"),
        );
        std::fs::create_dir_all(state.join("webbrowser")).unwrap();
        std::fs::write(state.join("webbrowser/history"), "old\n").unwrap();
        std::fs::create_dir_all(data.join("webbrowser")).unwrap();
        std::fs::write(data.join("webbrowser/history"), "new\n").unwrap();

        migrate_builtin_data_to_plugins(&state, &config, &data);

        assert_eq!(
            std::fs::read_to_string(data.join("webbrowser/history")).unwrap(),
            "new\n"
        );
        assert!(
            state.join("webbrowser/history").exists(),
            "left where it was"
        );
    }

    // --- drop_program_switches ---

    #[test]
    fn drop_program_switches_removes_both_and_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{
            "sicompass": {
                "programsToLoad": ["tutorial", "web browser"],
                "colorScheme": "dark"
            },
            "Available programs:": { "enable_tutorial": false, "enable_notes": true },
            "notes": { "notesCloudBackup": true }
        }"#,
        )
        .unwrap();

        drop_program_switches(&path);

        let data = std::fs::read_to_string(&path).unwrap();
        let root: serde_json::Value = serde_json::from_str(&data).unwrap();
        assert!(root.get("Available programs:").is_none());
        assert!(root["sicompass"].get("programsToLoad").is_none());
        assert_eq!(root["sicompass"]["colorScheme"].as_str(), Some("dark"));
        assert_eq!(root["notes"]["notesCloudBackup"], true);
    }

    #[test]
    fn drop_program_switches_without_them_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = r#"{"sicompass":{"colorScheme":"dark"}}"#;
        std::fs::write(&path, original).unwrap();

        drop_program_switches(&path);

        let data = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data, original, "file must be left byte-identical");
    }

    // --- migrate_editor_to_text_editor ---

    #[test]
    fn migrate_editor_to_text_editor_renames_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{
            "editor": { "editorPath": "/home/nico/Dropbox" }
        }"#,
        )
        .unwrap();

        migrate_editor_to_text_editor(&path);

        let data = std::fs::read_to_string(&path).unwrap();
        let root: serde_json::Value = serde_json::from_str(&data).unwrap();

        // Old keys are gone.
        assert!(root.get("editor").is_none());
        // New keys present with carried-over values.
        assert_eq!(
            root["text editor"]["textEditorPath"].as_str(),
            Some("/home/nico/Dropbox")
        );
    }

    #[test]
    fn migrate_editor_to_text_editor_no_old_keys_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = r#"{"sicompass":{"colorScheme":"dark"}}"#;
        std::fs::write(&path, original).unwrap();

        migrate_editor_to_text_editor(&path);

        let data = std::fs::read_to_string(&path).unwrap();
        assert_eq!(data, original, "file must be left byte-identical");
    }

    // --- migrate_remotes_to_plugin ---

    #[test]
    fn migrate_remotes_moves_every_server_into_the_plugin_section() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{
            "products": { "remoteUrl": "https://ffon.example/api", "apiKey": "k1" },
            "my wiki": { "remoteUrl": "https://wiki.example" },
            "notes": { "notesCloudBackup": true }
        }"#,
        )
        .unwrap();

        migrate_remotes_to_plugin(&path);

        let root: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let servers = root["remote"]["servers"].as_str().unwrap();
        let mut lines: Vec<&str> = servers.lines().collect();
        lines.sort();
        assert_eq!(
            lines,
            vec![
                "my-wiki https://wiki.example",
                "products https://ffon.example/api"
            ]
        );
        assert_eq!(root["remote"]["apiKeys"].as_str(), Some("products k1"));
        assert!(root.get("products").is_none() && root.get("my wiki").is_none());
        // Everything else is untouched.
        assert_eq!(root["notes"]["notesCloudBackup"], true);
    }

    #[test]
    fn migrate_remotes_never_overwrites_configured_servers_and_is_otherwise_a_noop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = r#"{"sicompass":{"colorScheme":"dark"}}"#;
        std::fs::write(&path, original).unwrap();
        migrate_remotes_to_plugin(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        std::fs::write(
            &path,
            r#"{ "remote": { "servers": "mine https://mine.example" },
                 "old": { "remoteUrl": "https://old.example" } }"#,
        )
        .unwrap();
        migrate_remotes_to_plugin(&path);
        let root: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(root["remote"]["servers"], "mine https://mine.example");
    }

    // --- enable_provider with user plugin cache ---

    fn make_test_manifest(name: &str) -> PluginManifest {
        PluginManifest {
            markup: false,
            name: name.to_owned(),
            display_name: name.to_owned(),
            plugin_type: PluginType::Process,
            entry: "plugin".to_owned(),
            supports_config_files: false,
            settings: vec![],
            version: None,
            update_url: None,
            min_app_version: None,
            pubkey: None,
            hot_reload: true,
            top_level_allowed_hosts: vec![],
            permissions: Default::default(),
            description: None,
            service: None,
            renders_pages: false,
        }
    }

    fn make_discovered_plugin(name: &str) -> DiscoveredPlugin {
        DiscoveredPlugin {
            manifest: make_test_manifest(name),
            entry_path: PathBuf::from("/nonexistent/plugin"),
            dir: PathBuf::from("/nonexistent"),
            origin: PluginOrigin::User,
        }
    }

    // --- plugin instantiation ---

    include!("tests/support/examples.rs");

    /// `examples/process_fixture.rs`, the plugin process `cargo test` builds:
    /// `target/<profile>/examples/process_fixture`, without the `.exe`.
    fn fixture_entry() -> PathBuf {
        let profile = profile_dir();
        let entry = profile.join("examples").join("process_fixture");
        let built = PathBuf::from(format!(
            "{}{}",
            entry.display(),
            std::env::consts::EXE_SUFFIX
        ));
        if !built.exists() {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let ok = std::process::Command::new(cargo)
                .args(["build", "-p", "sicompass", "--example", "process_fixture"])
                .status()
                .unwrap()
                .success();
            assert!(ok, "building the fixture failed");
        }
        entry
    }

    fn make_process_plugin(name: &str) -> DiscoveredPlugin {
        let entry_path = fixture_entry();
        DiscoveredPlugin {
            manifest: make_test_manifest(name),
            dir: entry_path.parent().unwrap().to_owned(),
            entry_path,
            origin: PluginOrigin::User,
        }
    }

    /// What the Store records when the user installs `plugin`.
    fn approved(plugin: &DiscoveredPlugin) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::from([(
            plugin.manifest.name.clone(),
            sicompass_sdk::plugin_abi::approval_fingerprint(&plugin.manifest),
        )])
    }

    #[test]
    fn a_plugin_is_instantiated_from_its_manifest() {
        let plugin = make_process_plugin("fixture");
        let provider = instantiate_user_plugin_approved(&plugin, &approved(&plugin))
            .expect("the fixture should load");
        // Identity comes from the plugin's `describe()`, not from the manifest, so
        // a sensible name here means the process really was started and called.
        assert_eq!(provider.name(), "fixture");
    }

    #[test]
    fn a_plugin_the_user_did_not_approve_is_not_started() {
        // It would run with the user's rights, so it waits for their approval.
        let plugin = make_process_plugin("fixture");
        assert!(instantiate_user_plugin_approved(&plugin, &Default::default()).is_none());
        let mut other = std::collections::HashMap::new();
        other.insert(
            "fixture".to_owned(),
            "process;hosts=;filesystem=;process=git;sockets=".to_owned(),
        );
        assert!(
            instantiate_user_plugin_approved(&plugin, &other).is_none(),
            "an approval of other access is not this one"
        );
    }

    #[test]
    fn a_plugin_this_computers_configuration_provides_starts_unasked() {
        // Whoever sets the session's environment can already replace sicompass
        // itself, so asking the user would protect nothing.
        let mut plugin = make_process_plugin("fixture");
        plugin.origin = PluginOrigin::System;
        let provider = instantiate_user_plugin_approved(&plugin, &Default::default())
            .expect("a system plugin needs no approval");
        assert_eq!(provider.name(), "fixture");
    }

    #[test]
    fn a_missing_program_is_reported_rather_than_panicking() {
        let mut plugin = make_process_plugin("ghost");
        plugin.entry_path = PathBuf::from("/nonexistent/plugin");
        assert!(instantiate_user_plugin_approved(&plugin, &approved(&plugin)).is_none());
    }

    #[test]
    fn a_plugin_needing_a_newer_app_is_still_skipped() {
        // The min-app-version gate runs before the type match.
        let mut plugin = make_process_plugin("futuristic");
        plugin.manifest.min_app_version = Some("9999.0.0".to_owned());
        assert!(instantiate_user_plugin_approved(&plugin, &approved(&plugin)).is_none());
    }

    /// Serializes tests that mutate the process-wide `USER_PLUGIN_CACHE`. The
    /// cache's own `Mutex` guards individual accesses but not the
    /// set-then-read invariant each test relies on, so without this lock a
    /// parallel test can reset the cache between another test's set and read.
    static PLUGIN_CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn enable_provider_unknown_name_logs_and_returns() {
        let _cache_guard = PLUGIN_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut r = AppRenderer::new();
        // Seed empty cache so we don't accidentally pick up real plugins
        _reset_user_plugin_cache(vec![]);
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        let len_before = r.providers.len();
        enable_provider(&mut r, "completely-unknown-plugin");
        // Nothing is added: the empty cache makes `enable_provider` return before it
        // ever tries to instantiate anything.
        assert_eq!(r.providers.len(), len_before);
    }

    #[test]
    fn disable_then_reenable_user_plugin_via_cache() {
        // Checks that `enable_provider` finds a user plugin in the cache and
        // registers it. Uses the real fixture rather than a placeholder path,
        // because a plugin either starts or does not.
        let _cache_guard = PLUGIN_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut r = AppRenderer::new();
        let plugin = make_process_plugin("fixture");
        // Approved, as the Store records it on install, in this test binary's
        // own settings file.
        crate::plugin_manifest::_record_approval(&plugin.manifest);
        _reset_user_plugin_cache(vec![plugin]);

        // Pre-register a settings sentinel at the end
        register_provider(&mut r, Box::new(MockProv::new("settings")));
        let before = r.providers.len();

        enable_provider(&mut r, "fixture");
        assert_eq!(r.providers.len(), before + 1);
        assert!(r.providers.iter().any(|p| p.name() == "fixture"));
    }

    #[test]
    fn enabling_a_plugin_whose_file_is_missing_adds_nothing() {
        // A provider that cannot start is not registered at all, rather than
        // registered as a shell that fails on use.
        let _cache_guard = PLUGIN_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut r = AppRenderer::new();
        let mut plugin = make_process_plugin("ghost");
        plugin.entry_path = PathBuf::from("/nonexistent/plugin");
        crate::plugin_manifest::_record_approval(&plugin.manifest);
        _reset_user_plugin_cache(vec![plugin]);

        register_provider(&mut r, Box::new(MockProv::new("settings")));
        let before = r.providers.len();

        enable_provider(&mut r, "ghost");
        assert_eq!(
            r.providers.len(),
            before,
            "a broken plugin must not be registered"
        );
    }

    // --- inject_builtin_settings registers text entries on hot-enable ---

    /// Helper: register a headless SettingsProvider last, call enable_provider for
    /// `name`, then return the FFON fetch output from the settings provider.
    fn settings_ffon_after_enable(name: &str) -> Vec<FfonElement> {
        use sicompass_settings::SettingsProvider;
        let _cache_guard = PLUGIN_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        // Ensure the factory registry is populated (normally done in main()).
        sicompass_builtins::register_all();
        let mut r = AppRenderer::new();
        _reset_user_plugin_cache(vec![]);
        register_provider(&mut r, Box::new(SettingsProvider::new_headless()));
        enable_provider(&mut r, name);
        r.providers.last_mut().unwrap().fetch()
    }

    fn section_children<'a>(
        ffon: &'a [FfonElement],
        section_name: &str,
    ) -> Option<&'a Vec<FfonElement>> {
        ffon.iter()
            .find_map(|e| e.as_obj().filter(|o| o.key == section_name))
            .map(|o| &o.children)
    }

    /// A built-in's own settings appear in its section when it is enabled.
    /// No built-in left has settings (the email client's and then the web
    /// browser's twins of this test went with their crates, which are
    /// plugins now), so a test one is registered here.
    #[test]
    fn hot_enable_registers_a_builtins_settings() {
        sicompass_sdk::register_provider_factory("configurabletest", || {
            Box::new(MockProv::new("configurabletest"))
        });
        sicompass_sdk::register_builtin_manifest(
            sicompass_sdk::BuiltinManifest::new("configurabletest", "configurable test")
                .with_settings(vec![
                    sicompass_sdk::SettingDecl::text(
                        "configurable test",
                        "server",
                        "cfgTestServer",
                        "a",
                    ),
                    sicompass_sdk::SettingDecl::password(
                        "configurable test",
                        "secret",
                        "cfgTestSecret",
                        "",
                    ),
                ]),
        );
        let ffon = settings_ffon_after_enable("configurable test");
        let children = section_children(&ffon, "configurable test")
            .expect("configurable test section should be present");
        assert!(
            !children.iter().any(|e| e.as_str() == Some("no settings")),
            "configurable test section should not show 'no settings'"
        );
        let editable: Vec<_> = children
            .iter()
            .filter_map(|e| e.as_str())
            .filter(|s| s.contains("<input>") || s.contains("<password>"))
            .collect();
        assert_eq!(
            editable.len(),
            2,
            "expected 2 editable settings: {editable:?}"
        );
        let masked: Vec<_> = editable
            .iter()
            .filter(|s| s.contains("<password>"))
            .collect();
        assert_eq!(masked.len(), 1, "expected 1 masked setting: {masked:?}");
    }

    // --- the shared accessibility defaults ---

    /// Register the core rows on a real settings provider, backed by a file
    /// that does not exist (a first run), and collect what it fires.
    fn core_settings_fired(system: &AccessibilitySettings, session: bool) -> Vec<(String, String)> {
        let dir = tempfile::tempdir().unwrap();
        let log: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let log2 = Arc::clone(&log);
        let mut p = sicompass_settings::SettingsProvider::new(move |k, v| {
            log2.lock().unwrap().push((k.to_owned(), v.to_owned()));
        })
        .with_config_path(dir.path().join("settings.json"));
        register_core_settings(&mut p, system, session);
        p.init();
        log.lock().unwrap().clone()
    }

    fn last_fired<'a>(fired: &'a [(String, String)], key: &str) -> Option<&'a str> {
        fired
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn with_no_system_defaults_the_built_in_ones_apply() {
        let fired = core_settings_fired(&AccessibilitySettings::default(), true);
        assert_eq!(last_fired(&fired, "colorScheme"), Some("dark"));
        assert_eq!(last_fired(&fired, "fontScale"), Some("1.75"));
        assert_eq!(last_fired(&fired, "language"), Some("en-US"));
        assert_eq!(
            last_fired(&fired, "shoulderSurfingProtection"),
            Some("false")
        );
        assert_eq!(last_fired(&fired, "screenReader"), Some("false"));
    }

    /// A first login on a machine set up through
    /// `services.desicompass.accessibility` starts the way the login screen did.
    #[test]
    fn the_system_defaults_are_what_a_first_run_starts_with() {
        let system = AccessibilitySettings {
            screen_reader: Some(true),
            font_scale: Some("2.25".to_owned()),
            color_scheme: Some("light".to_owned()),
            language: Some("nl-BE".to_owned()),
            shoulder_surfing_protection: Some(true),
            reduce_motion: Some(true),
        };
        let fired = core_settings_fired(&system, true);
        assert_eq!(last_fired(&fired, "colorScheme"), Some("light"));
        assert_eq!(last_fired(&fired, "fontScale"), Some("2.25"));
        assert_eq!(last_fired(&fired, "language"), Some("nl-BE"));
        assert_eq!(
            last_fired(&fired, "shoulderSurfingProtection"),
            Some("true")
        );
        assert_eq!(last_fired(&fired, "screenReader"), Some("true"));
        assert_eq!(last_fired(&fired, "reduceMotion"), Some("true"));
    }

    /// On any other desktop, that desktop owns the screen reader.
    #[test]
    fn the_screen_reader_row_exists_only_in_a_desicompass_session() {
        let system = AccessibilitySettings {
            screen_reader: Some(true),
            ..Default::default()
        };
        let fired = core_settings_fired(&system, false);
        assert_eq!(last_fired(&fired, "screenReader"), None);
        assert!(last_fired(&fired, "fontScale").is_some());
    }

    #[test]
    fn the_screen_reader_setting_starts_and_stops_it() {
        let sr = Mutex::new(ScreenReader::with_args("sleep", vec!["30".to_owned()]));
        let queue: SettingsQueue = Arc::new(Mutex::new(vec![(
            "screenReader".to_owned(),
            "true".to_owned(),
        )]));
        let mut r = AppRenderer::new();
        apply_pending_settings_with(&mut r, &queue, false, Some(&sr));
        assert!(sr.lock().unwrap().is_running());
        assert!(
            r.a11y_refocus_on_move,
            "the first cursor move must tell the new screen reader where focus is"
        );

        queue
            .lock()
            .unwrap()
            .push(("screenReader".to_owned(), "false".to_owned()));
        apply_pending_settings_with(&mut r, &queue, false, Some(&sr));
        assert!(!sr.lock().unwrap().is_running());
    }

    #[test]
    fn a_missing_screen_reader_is_reported_not_fatal() {
        let sr = Mutex::new(ScreenReader::new("/nonexistent/orca"));
        let queue: SettingsQueue = Arc::new(Mutex::new(vec![(
            "screenReader".to_owned(),
            "true".to_owned(),
        )]));
        let mut r = AppRenderer::new();
        apply_pending_settings_with(&mut r, &queue, false, Some(&sr));
        assert!(!r.error_message.is_empty(), "the user must be told");
    }

    #[test]
    fn shoulder_surfing_and_font_scale_still_reach_the_renderer() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "shoulderSurfingProtection", "true", false);
        assert!(r.privacy_blank);
        r.rebuild_font_renderer = false;
        apply_setting(&mut r, "fontScale", "2.00", false);
        assert!(r.rebuild_font_renderer);
    }

    #[test]
    fn reduce_motion_reaches_the_renderer() {
        let mut r = AppRenderer::new();
        apply_setting(&mut r, "reduceMotion", "true", false);
        assert!(r.reduce_motion);
        apply_setting(&mut r, "reduceMotion", "false", false);
        assert!(!r.reduce_motion);
    }

    // --- a desicompass session: the accessibility object shared with the superkey ---

    fn shared_in(dir: &Path) -> Mutex<SharedAccessibility> {
        Mutex::new(SharedAccessibility::new(
            Some(dir.join("shared.json")),
            vec![dir.join("system.json")],
            AccessibilitySettings::builtin(),
        ))
    }

    #[test]
    fn in_a_session_the_settings_page_has_no_accessibility_rows() {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared_in(dir.path());
        let log: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let log2 = Arc::clone(&log);
        let mut p = sicompass_settings::SettingsProvider::new(move |k, v| {
            log2.lock().unwrap().push((k.to_owned(), v.to_owned()));
        })
        .with_config_path(dir.path().join("settings.json"));
        register_accessibility_settings(&mut p, Some(&shared));
        p.init();
        let fired: Vec<String> = log.lock().unwrap().iter().map(|(k, _)| k.clone()).collect();
        for key in accessibility::ALL_KEYS {
            assert!(
                !fired.iter().any(|k| k == key),
                "{key} has a row: {fired:?}"
            );
        }
        assert!(fired.iter().any(|k| k == "autoUpdateCheck"), "{fired:?}");
    }

    /// Standalone, every built-in program loads, whatever an old settings.json
    /// says: `builtin_programs` does not read it.
    #[test]
    fn standalone_the_tutorial_is_always_loaded() {
        sicompass_builtins::register_all();
        assert!(builtin_programs(false).iter().any(|n| n == "tutorial"));
        assert!(!builtin_programs(true).iter().any(|n| n == "tutorial"));
    }

    #[test]
    fn in_a_session_the_tutorial_is_not_loaded() {
        let defaults = vec!["tutorial".to_owned(), "web browser".to_owned()];
        assert_eq!(
            session_filtered(defaults.clone(), true),
            vec!["web browser".to_owned()]
        );
        assert_eq!(session_filtered(defaults.clone(), false), defaults);
    }

    #[test]
    fn in_a_session_the_store_is_not_loaded() {
        sicompass_builtins::register_all();
        let names = |session| -> Vec<String> {
            always_enabled_builtins(session)
                .into_iter()
                .map(|m| m.name)
                .collect()
        };
        assert!(
            names(false).iter().any(|n| n == STORE),
            "{:?}",
            names(false)
        );
        assert!(!names(true).iter().any(|n| n == STORE), "{:?}", names(true));
    }

    /// `name` in the user's folder at `version`.
    fn on_disk(name: &str, version: &str) -> DiscoveredPlugin {
        let mut p = make_process_plugin(name);
        p.manifest.version = Some(version.to_owned());
        p
    }

    fn changes_of(
        before: &[DiscoveredPlugin],
        now: &[DiscoveredPlugin],
        approvals: &[&DiscoveredPlugin],
        loaded: &[&str],
    ) -> Vec<PluginChange> {
        let approvals = approvals.iter().flat_map(|p| approved(p)).collect();
        plugin_changes(before, now, &approvals, &|n| loaded.contains(&n))
    }

    #[test]
    fn a_plugin_installed_elsewhere_loads_once_it_is_approved() {
        let demo = on_disk("demo", "1.0.0");
        assert_eq!(
            changes_of(&[], std::slice::from_ref(&demo), &[&demo], &[]),
            vec![PluginChange::Load("demo".into())]
        );
        // On disk but not approved yet: it waits.
        assert_eq!(
            changes_of(&[], std::slice::from_ref(&demo), &[], &[]),
            vec![]
        );
        // Approved later, with nothing new on disk.
        assert_eq!(
            changes_of(
                std::slice::from_ref(&demo),
                std::slice::from_ref(&demo),
                &[&demo],
                &[]
            ),
            vec![PluginChange::Load("demo".into())]
        );
    }

    #[test]
    fn a_plugin_this_computer_provides_loads_without_approval() {
        let mut demo = on_disk("demo", "1.0.0");
        demo.origin = PluginOrigin::System;
        assert_eq!(
            changes_of(&[], &[demo], &[], &[]),
            vec![PluginChange::Load("demo".into())]
        );
    }

    #[test]
    fn a_plugin_removed_or_no_longer_approved_is_unloaded() {
        let demo = on_disk("demo", "1.0.0");
        assert_eq!(
            changes_of(std::slice::from_ref(&demo), &[], &[], &["demo"]),
            vec![PluginChange::Unload("demo".into())]
        );
        assert_eq!(
            changes_of(
                std::slice::from_ref(&demo),
                std::slice::from_ref(&demo),
                &[],
                &["demo"]
            ),
            vec![PluginChange::Unload("demo".into())]
        );
    }

    #[test]
    fn a_plugin_updated_elsewhere_is_reloaded_and_one_unchanged_is_left_alone() {
        let old = on_disk("demo", "1.0.0");
        let new = on_disk("demo", "1.1.0");
        assert_eq!(
            changes_of(
                std::slice::from_ref(&old),
                std::slice::from_ref(&new),
                &[&new],
                &["demo"]
            ),
            vec![PluginChange::Reload("demo".into())]
        );
        assert_eq!(
            changes_of(
                std::slice::from_ref(&new),
                std::slice::from_ref(&new),
                &[&new],
                &["demo"]
            ),
            vec![]
        );
    }

    #[test]
    fn a_plugin_named_like_a_built_in_is_never_touched() {
        sicompass_builtins::register_all();
        let store = on_disk(STORE, "1.0.0");
        assert_eq!(
            changes_of(&[], std::slice::from_ref(&store), &[&store], &[]),
            vec![]
        );
        assert_eq!(changes_of(&[store], &[], &[], &[STORE]), vec![]);
    }

    #[test]
    fn in_a_session_the_shared_values_apply_at_startup() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("shared.json"),
            r#"{"colorScheme":"light","shoulderSurfingProtection":true,"screenReader":true}"#,
        )
        .unwrap();
        let shared = shared_in(dir.path());
        let sr = Mutex::new(ScreenReader::with_args("sleep", vec!["30".to_owned()]));
        let mut r = AppRenderer::new();
        apply_shared_accessibility(&mut r, &shared, Some(&sr));
        assert_eq!(
            r.palette_theme,
            sicompass_ui::app_state::PaletteTheme::Light
        );
        assert!(r.privacy_blank);
        assert!(
            sr.lock().unwrap().is_running(),
            "sicompass owns Orca in the session"
        );
        sr.lock().unwrap().stop_now();
    }

    #[test]
    fn a_screen_reader_that_is_off_is_not_started_at_startup() {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared_in(dir.path());
        let sr = Mutex::new(ScreenReader::with_args("sleep", vec!["30".to_owned()]));
        let mut r = AppRenderer::new();
        apply_shared_accessibility(&mut r, &shared, Some(&sr));
        assert!(!sr.lock().unwrap().is_running());
    }

    #[test]
    fn a_change_the_superkey_makes_is_followed_here() {
        let dir = tempfile::tempdir().unwrap();
        let ours = shared_in(dir.path());
        let sr = Mutex::new(ScreenReader::with_args("sleep", vec!["30".to_owned()]));
        let mut r = AppRenderer::new();
        follow_shared_accessibility(&mut r, &ours, Some(&sr));
        assert_eq!(r.palette_theme, sicompass_ui::app_state::PaletteTheme::Dark);

        // The superkey, another process with its own view of the same files.
        let superkey = shared_in(dir.path());
        superkey
            .lock()
            .unwrap()
            .set("colorScheme", "light")
            .unwrap();
        superkey
            .lock()
            .unwrap()
            .set("screenReader", "true")
            .unwrap();

        std::thread::sleep(accessibility::POLL_INTERVAL + std::time::Duration::from_millis(20));
        follow_shared_accessibility(&mut r, &ours, Some(&sr));
        assert_eq!(
            r.palette_theme,
            sicompass_ui::app_state::PaletteTheme::Light
        );
        assert!(
            sr.lock().unwrap().is_running(),
            "this process owns the screen reader, whoever flipped the switch"
        );
        sr.lock().unwrap().stop_now();
    }
}
