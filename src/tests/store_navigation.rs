//! Walking through the Store while it installs and uninstalls, with real keys and the
//! frames of the app's loop between them. An install runs in the background, so it can
//! end wherever the user is by then: in the entry, in the programs list, at the top of
//! the Store, in the root list, or in another program. Wherever that is, every level the
//! user walks through afterwards shows what is installed now, and every level is there.
//!
//! Its own test binary, because it points `XDG_CONFIG_HOME` (or its macOS/Windows
//! equivalent) at a temporary directory. One test, for the same reason.

use std::cmp::Ordering as CmpOrdering;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sdl3::keyboard::{Keycode, Mod};
use sicompass::programs;
use sicompass_sdk::ffon::{FfonElement, IdArray, get_ffon_at_id};
use sicompass_sdk::package::{self, RELEASE_FILE, ReleaseInfo, SIGNATURE_FILE};
use sicompass_store::StoreProvider;
use sicompass_store::http::Fetch;
use sicompass_ui::app_state::{AppRenderer, Coordinate};
use sicompass_ui::{events, list, provider, view};

include!("support/examples.rs");

const HOST: &str = "http://store.test";
const LIST: &str = "http://store.test/list/";

/// `examples/process_fixture.rs`, which `cargo test` builds.
fn fixture_program() -> PathBuf {
    let path = profile_dir()
        .join("examples")
        .join(format!("process_fixture{}", std::env::consts::EXE_SUFFIX));
    if !path.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let ok = std::process::Command::new(cargo)
            .args(["build", "-p", "sicompass", "--example", "process_fixture"])
            .status()
            .unwrap()
            .success();
        assert!(ok, "building the fixture failed");
    }
    path
}

fn sandbox(dir: &Path) {
    // SAFETY: called first thing in the only test of this binary, before any other
    // thread exists.
    unsafe {
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        for var in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
        ] {
            std::env::set_var(var, dir.join(var));
        }
        #[cfg(target_os = "windows")]
        std::env::set_var("APPDATA", dir);
        #[cfg(target_os = "macos")]
        std::env::set_var("HOME", dir);
        // No plugins of the checkouts beside this one.
        std::env::set_var("SICOMPASS_PLUGIN_PATH", "");
    }
}

/// A door the downloads wait at, so a test decides when one ends.
#[derive(Default)]
struct Gate {
    shut: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn set_shut(&self, shut: bool) {
        *self.shut.lock().unwrap() = shut;
        self.opened.notify_all();
    }
    fn pass(&self) {
        let shut = self.shut.lock().unwrap();
        drop(self.opened.wait_while(shut, |s| *s).unwrap());
    }
}

/// The signed store list and the release of `fixture`, by address.
struct Server {
    files: HashMap<String, Vec<u8>>,
    store_public: String,
    /// Set: the plugin archives are not there.
    failing: Arc<AtomicBool>,
}

/// `aaa` and `zzz` are listed around `fixture`, with no release to install.
fn server() -> Server {
    let (plugin_secret, plugin_public) = package::generate_keypair().unwrap();
    let (store_secret, store_public) = package::generate_keypair().unwrap();
    let src = tempfile::tempdir().unwrap();
    let manifest_json = r#"{
        "name": "fixture", "displayName": "fixture", "type": "process",
        "entry": "plugin", "version": "0.2.0", "minAppVersion": "0.1.0"
    }"#;
    std::fs::write(src.path().join("plugin.json"), manifest_json).unwrap();
    let manifest = sicompass_sdk::plugin_manifest::parse_manifest(manifest_json).unwrap();
    let packed = package::collect_files(src.path(), &manifest).unwrap();
    let target = sicompass_sdk::plugin_abi::plugin_target().unwrap();
    let program = std::fs::read(fixture_program()).unwrap();
    let archive =
        package::build_process_archive(src.path(), &packed, &manifest, target, &program).unwrap();
    let release = serde_json::to_vec(
        &ReleaseInfo::new_process(
            &manifest,
            &BTreeMap::from([(target.to_owned(), archive.clone())]),
        )
        .unwrap(),
    )
    .unwrap();
    let entry = |name: &str| serde_json::json!({ "name": name, "repo": format!("test/{name}"), "pubkey": plugin_public });
    let store = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "plugins": [entry("aaa"), entry("fixture"), entry("zzz")]
    }))
    .unwrap();
    let at = |file: &str| format!("{HOST}/test/fixture/releases/latest/download/{file}");
    let files = HashMap::from([
        (
            format!("{LIST}store.json.sig"),
            package::sign(&store, &store_secret).unwrap().into_bytes(),
        ),
        (format!("{LIST}store.json"), store),
        (
            at(SIGNATURE_FILE),
            package::sign(&release, &plugin_secret)
                .unwrap()
                .into_bytes(),
        ),
        (at(RELEASE_FILE), release),
        (at(&package::archive_file(target)), archive),
    ]);
    Server {
        files,
        store_public,
        failing: Arc::default(),
    }
}

struct App {
    r: AppRenderer,
    server: Arc<Server>,
    /// Shut: nothing the Store downloads arrives.
    gate: Arc<Gate>,
    /// Whether the last press leaves `fixture` installed.
    want: bool,
    /// What was done, to say how a failure came about.
    trail: Vec<String>,
}

impl App {
    /// The app as it starts: programs, saved tabs, and a Store that downloads from
    /// `server` in every tab.
    fn start(server: &Arc<Server>, gate: &Arc<Gate>, tabs: Option<&serde_json::Value>) -> App {
        let mut r = AppRenderer::new();
        r.hooks = Box::new(sicompass::boot::ProgramsHooks::default());
        let queue = programs::load_programs(&mut r);
        programs::apply_pending_settings(&mut r, &queue, true);
        r.settings_queue = Some(queue);
        let mut app = App {
            r,
            server: Arc::clone(server),
            gate: Arc::clone(gate),
            want: false,
            trail: Vec::new(),
        };
        app.use_the_test_server();
        if let Some(tabs) = tabs {
            programs::apply_tabs_section(&mut app.r, tabs.as_object().unwrap());
        }
        list::create_list_current_layer(&mut app.r);
        app.r.sync_list_index_from_current_id();
        app
    }

    /// The Store of the tab on screen, new, at its top. The cursor is in the root list.
    fn use_the_test_server(&mut self) {
        let store = || {
            let (server, gate) = (Arc::clone(&self.server), Arc::clone(&self.gate));
            let fetch: Fetch = Arc::new(move |url: &str| {
                gate.pass();
                if url.contains("/fixture/") && server.failing.load(Ordering::SeqCst) {
                    return Err(format!("404 {url}"));
                }
                server
                    .files
                    .get(url)
                    .cloned()
                    .ok_or_else(|| format!("404 {url}"))
            });
            StoreProvider::new().with_sources(
                fetch,
                LIST,
                HOST,
                &[self.server.store_public.as_str()],
                sicompass_sdk::platform::plugins_dir().unwrap(),
            )
        };
        let queue = self.r.settings_queue.clone().unwrap();
        let at = self.store();
        self.r.providers[at] = Box::new(store());
        programs::wire_store(&mut self.r.providers, &queue);
        let rows = self.r.providers[at].fetch();
        self.r.ffon[at].as_obj_mut().unwrap().children = rows;
    }

    fn store(&self) -> usize {
        self.r
            .providers
            .iter()
            .position(|p| p.name() == programs::STORE)
            .unwrap()
    }

    fn in_store(&self) -> bool {
        self.r.current_id.get(0) == Some(self.store())
    }

    /// One pass of `view::main_loop`'s non-drawing half.
    fn frame(&mut self) {
        let r = &mut self.r;
        let hooks = std::mem::replace(&mut r.hooks, Box::new(sicompass_ui::NoHooks));
        hooks.apply_pending_settings(r, false);
        r.hooks = hooks;
        let (active_changed, _) = events::run_provider_ticks(r);
        if active_changed {
            view::refresh_after_tick(r);
        }
        events::apply_navigation_requests(r);
        view::drain_needs_refresh(r);
    }

    /// Frames until `done`, and one more, for what the last one left for the next.
    fn frames_until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "{what}: not in 30 s, {:?}",
                self.trail
            );
            self.frame();
            std::thread::sleep(Duration::from_millis(2));
        }
        self.frame();
        self.frame();
    }

    fn key(&mut self, k: Keycode) {
        self.trail.push(k.name());
        events::dispatch_key(&mut self.r, Some(k), Mod::empty());
        self.frame();
        self.check();
    }

    fn rows(&self) -> Vec<String> {
        get_ffon_at_id(&self.r.ffon, &self.r.current_id)
            .unwrap_or_default()
            .iter()
            .map(|e| match e {
                FfonElement::Str(s) => s.clone(),
                FfonElement::Obj(o) => o.key.clone(),
            })
            .collect()
    }

    fn row(&self) -> String {
        self.rows()
            .get(self.r.current_id.last().unwrap())
            .cloned()
            .unwrap_or_default()
    }

    /// The cursor on the row of this level that starts with `text`, by the arrow keys.
    fn go_to(&mut self, text: &str) {
        let want = self
            .rows()
            .iter()
            .position(|r| r.starts_with(text))
            .unwrap_or_else(|| panic!("no {text:?} in {:?}, {:?}", self.rows(), self.trail));
        loop {
            let at = self.r.current_id.last().unwrap();
            match at.cmp(&want) {
                CmpOrdering::Less => self.key(Keycode::Down),
                CmpOrdering::Greater => self.key(Keycode::Up),
                CmpOrdering::Equal => return,
            }
        }
    }

    fn enter(&mut self, text: &str) {
        self.go_to(text);
        self.key(Keycode::Right);
    }

    /// From the root list into `fixture`'s entry, the list loaded.
    fn open_entry(&mut self) {
        while self.r.current_id.depth() > 1 {
            self.key(Keycode::Left);
        }
        self.enter("store");
        self.enter("programs");
        self.frames_until("the list loads", |a| {
            a.rows().iter().any(|r| r.starts_with("fixture, "))
                && a.rows().iter().any(|r| r.contains("<button>refresh<"))
        });
        self.enter("fixture, ");
    }

    fn on_disk(&self) -> bool {
        sicompass_sdk::platform::plugins_dir()
            .unwrap()
            .join("fixture/plugin.json")
            .is_file()
    }

    fn loaded(&self) -> bool {
        self.r.providers.iter().any(|p| p.name() == "fixture")
    }

    /// Whether what was pressed last is done, on disk and in the app.
    fn settled(&self) -> bool {
        self.on_disk() == self.want && self.loaded() == self.want
    }

    /// The level on screen is the one the cursor's depth and the rows above it say, and
    /// says what is installed now.
    fn check(&self) {
        if !self.in_store() {
            return;
        }
        let r = &self.r;
        let idx = self.store();
        let path = r.providers[idx].current_path();
        let depth = r.current_id.depth();
        let ctx = || {
            format!(
                "at {:?}, path {path:?}, rows {:#?}\nafter {:?}",
                r.current_id.as_slice(),
                self.rows(),
                self.trail
            )
        };
        let segments = path.split('/').filter(|s| !s.is_empty()).count();
        assert_eq!(
            segments,
            depth.saturating_sub(2),
            "path and cursor apart {}",
            ctx()
        );
        // The Store's own three rows, whatever level the user is on.
        let top: Vec<&str> = r.ffon[idx]
            .as_obj()
            .unwrap()
            .children
            .iter()
            .filter_map(|e| e.as_obj().map(|o| o.key.as_str()))
            .collect();
        assert_eq!(top, ["programs", "tiers", "publish"], "{}", ctx());
        if !self.settled() || depth < 3 || !path.starts_with("/programs") {
            return;
        }
        let mut id = IdArray::new();
        for i in 0..3 {
            id.push(r.current_id.get(i).unwrap());
        }
        let programs = get_ffon_at_id(&r.ffon, &id).unwrap();
        let keys: Vec<&str> = programs
            .iter()
            .filter_map(|e| e.as_obj().map(|o| o.key.as_str()))
            .collect();
        if keys.is_empty() {
            assert_eq!(programs.len(), 1, "only the loading line, {}", ctx());
            return;
        }
        assert_eq!(keys.len(), 3, "{keys:?} {}", ctx());
        let state = if self.on_disk() {
            "fixture, installed, version 0.2.0"
        } else {
            "fixture, not installed"
        };
        if depth == 3 {
            assert!(
                keys.iter().any(|k| k.starts_with(state)),
                "the list does not say {state:?} {}",
                ctx()
            );
        }
        if depth == 4 && path.starts_with("/programs/fixture, ") {
            let rows = self.rows();
            let button = if self.on_disk() {
                "<button>uninstall:fixture<"
            } else {
                "<button>install:fixture<"
            };
            let header = list::parent_line_text(r);
            assert!(
                header.starts_with(state),
                "the header says {header:?} {}",
                ctx()
            );
            let working = rows.iter().any(|r| r == "Working on it");
            assert!(
                working || rows.iter().any(|r| r.starts_with(button)),
                "no {button} {}",
                ctx()
            );
        }
        // On screen is what is in the tree.
        assert_eq!(r.total_list.len(), self.rows().len(), "{}", ctx());
    }

    fn undo(&mut self) {
        self.trail.push("undo".into());
        events::dispatch_key(&mut self.r, Some(Keycode::Z), Mod::LCTRLMOD);
        self.frame();
        self.check();
    }

    /// Press install or uninstall in `fixture`'s entry, whichever is offered.
    fn press(&mut self) {
        let action = if self.on_disk() {
            "<button>uninstall:"
        } else {
            "<button>install:"
        };
        self.go_to(action);
        self.want = !self.on_disk();
        self.key(Keycode::Return);
    }

    /// The tabs as they are saved.
    fn tabs_section(&self) -> serde_json::Value {
        let path = sicompass_sdk::platform::main_config_path().unwrap();
        let all: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        all["sicompass"].clone()
    }
}

/// Small and seeded, so a failure can be run again.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % sides
    }
}

#[test]
fn every_level_of_the_store_stays_true_while_it_installs_and_uninstalls() {
    let home = tempfile::tempdir().unwrap();
    sandbox(home.path());
    sicompass_builtins::register_all();
    sicompass::plugin_host::desktop::_set_test_no_trash(true);
    sicompass_store::_set_test_no_trash(true);
    let server = Arc::new(server());
    let gate = Arc::new(Gate::default());
    let failing = Arc::clone(&server.failing);

    // ---- The install ends in the entry, and the user walks out ----
    let mut a = App::start(&server, &gate, None);
    a.open_entry();
    a.press();
    a.frames_until("installed", App::loaded);
    a.check();
    assert!(a.row().starts_with("<button>uninstall:"), "{}", a.row());
    a.key(Keycode::Left);
    assert!(a.row().starts_with("fixture, installed"), "{}", a.row());
    a.key(Keycode::Left);
    assert_eq!(a.row(), "programs");
    a.key(Keycode::Left);
    assert_eq!(a.row(), "store");

    // ---- An uninstall, and out again ----
    a.open_entry();
    a.press();
    a.frames_until("uninstalled", |a| !a.loaded());
    assert!(a.row().starts_with("<button>install:"), "{}", a.row());
    a.key(Keycode::Left);
    assert!(a.row().starts_with("fixture, not installed"), "{}", a.row());

    // ---- It ends that many levels up from the entry, then back in ----
    for up in 1..=3 {
        a.trail.clear();
        a.open_entry();
        gate.set_shut(true);
        a.press();
        for _ in 0..up {
            a.key(Keycode::Left);
        }
        gate.set_shut(false);
        a.frames_until("installed", App::loaded);
        a.check();
        a.open_entry();
        a.press();
        a.frames_until("uninstalled", |a| !a.loaded());
    }

    // ---- Undone right after an install, which moved the Store a row down ----
    a.trail.clear();
    a.open_entry();
    a.press();
    a.frames_until("installed", App::settled);
    while a.r.active_timeline().position < a.r.active_timeline().entries.len() {
        a.undo();
        let rows = a.rows();
        assert!(!rows.is_empty(), "an empty list, {:?}", a.trail);
    }
    a.open_entry();
    a.press();
    a.frames_until("uninstalled", App::settled);

    // ---- An install that fails while the user is elsewhere ----
    // The entry says so afterwards, not that it is still at work.
    a.trail.clear();
    a.open_entry();
    gate.set_shut(true);
    a.press();
    a.key(Keycode::Left);
    a.key(Keycode::Left);
    a.enter("tiers");
    failing.store(true, Ordering::SeqCst);
    gate.set_shut(false);
    a.want = false;
    for _ in 0..50 {
        a.frame();
        std::thread::sleep(Duration::from_millis(2));
    }
    failing.store(false, Ordering::SeqCst);
    a.open_entry();
    assert!(a.rows().iter().any(|r| r.contains("404")), "{:?}", a.rows());

    // ---- Anywhere, at any moment ----
    for seed in 0..60 {
        let mut dice = Dice(seed);
        a.trail = vec![format!("seed {seed}")];
        gate.set_shut(false);
        a.open_entry();
        gate.set_shut(true);
        a.press();
        for _ in 0..40 {
            match dice.roll(10) {
                0 | 1 => a.key(Keycode::Left),
                2 | 3 => a.key(Keycode::Right),
                4 => a.key(Keycode::Up),
                5 => a.key(Keycode::Down),
                6 => a.key(Keycode::Home),
                7 => a.undo(),
                8 => {
                    a.trail.push("arrives".into());
                    gate.set_shut(false);
                    std::thread::sleep(Duration::from_millis(5));
                    a.frame();
                }
                _ => {
                    a.trail.push("frame".into());
                    std::thread::sleep(Duration::from_millis(3));
                    a.frame();
                }
            }
            if a.r.coordinate != Coordinate::General {
                a.key(Keycode::Escape);
            }
        }
        gate.set_shut(false);
        a.frames_until("settled", App::settled);
    }

    // ---- Closed inside an entry, and started again there ----
    // The list is not loaded yet when the tab comes back, so the entry is not there to
    // return to.
    a.trail.clear();
    a.open_entry();
    let saved = a.tabs_section();
    drop(a);
    gate.set_shut(true);
    let mut a = App::start(&server, &gate, Some(&saved));
    a.trail.push("restarted".into());
    assert!(a.in_store());
    a.check();
    gate.set_shut(false);
    a.frames_until("the list loads", |a| {
        a.rows().iter().any(|r| r.contains("<button>refresh<"))
            || a.rows().iter().any(|r| r.contains(":fixture<"))
    });
    a.check();
    a.open_entry();
    a.press();
    a.frames_until("done", App::settled);
    while a.r.current_id.depth() > 1 {
        a.key(Keycode::Left);
    }
    a.open_entry();
    a.key(Keycode::Left);
    if a.on_disk() {
        a.open_entry();
        a.press();
        a.frames_until("uninstalled", App::settled);
    }

    // ---- A second tab, whose own Store lists the programs too ----
    a.trail.clear();
    a.open_entry();
    a.key(Keycode::Left);
    sicompass_ui::handlers::handle_tab_new(&mut a.r);
    while a.r.current_id.depth() > 1 {
        a.key(Keycode::Left);
    }
    a.use_the_test_server();
    a.open_entry();
    a.press();
    a.frames_until("installed", App::settled);
    a.trail.push("tab 0".into());
    a.r.switch_to_tab(0);
    list::create_list_current_layer(&mut a.r);
    a.frame();
    a.check();
    assert!(a.row().starts_with("fixture, installed"), "{}", a.row());
    a.open_entry();
    a.press();
    a.frames_until("uninstalled", App::settled);
}
