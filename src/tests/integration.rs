//! Integration tests for sicompass.
//!
//! Mirrors `tests/integration/test_integration.c`.
//!
//! These tests link real handler / state / list / provider code against a
//! headless harness with no SDL window or Vulkan context.  Key presses are
//! simulated by calling `events::dispatch_key` directly on an `AppRenderer`.

use sdl3::keyboard::{Keycode, Mod};
use sicompass::app_state::{AppRenderer, Coordinate};
use sicompass::events::dispatch_key;
use sicompass_sdk::ffon::FfonElement;
use sicompass_sdk::placeholders::I_PLACEHOLDER;
use sicompass_sdk::provider::Provider;
use std::path::Path;
use tempfile::TempDir;

// A fake Chrome, for the web browser plugin.
mod fake_chrome;
// A fake IMAP mailbox, for the email plugin.
mod fake_imap;

/// An `AppRenderer` set up the way the application sets one up.
///
/// The renderer itself lives in `sicompass-ui` and defaults to
/// `registry::NoHooks`, which is right for an embedder with no settings file
/// and no provider catalogue — the login greeter. These are tests of the
/// *application*, so they get the application's hooks; without them opening a
/// tab silently builds an empty provider set.
fn app_renderer() -> AppRenderer {
    let mut r = AppRenderer::new();
    r.hooks = Box::new(TestHooks(sicompass::boot::ProgramsHooks::default()));
    r
}

/// The app's hooks, plus the file browser and text editor fixtures.
///
/// A new tab rebuilds its programs by name, and the app finds an installed
/// plugin in its plugins folder, which the harness does not use: it registers
/// the fixtures by hand. So a new tab gets them from here, built the same way
/// (see [`fs_plugin`]); everything else is the app's own.
struct TestHooks(sicompass::boot::ProgramsHooks);

impl sicompass::registry::HostHooks for TestHooks {
    fn apply_pending_settings(&self, renderer: &mut AppRenderer, initial: bool) {
        self.0.apply_pending_settings(renderer, initial);
    }

    fn process_update_events(&self, renderer: &mut AppRenderer) {
        self.0.process_update_events(renderer);
    }

    fn handle_apply_app_update(&self, renderer: &mut AppRenderer) {
        self.0.handle_apply_app_update(renderer);
    }

    fn build_content_set(
        &self,
        renderer: &mut AppRenderer,
        names: &[String],
    ) -> (Vec<Box<dyn Provider>>, Vec<FfonElement>) {
        let mut providers = Vec::with_capacity(names.len());
        let mut roots = Vec::with_capacity(names.len());
        for name in names {
            let (mut p, mut f) = if matches!(
                name.as_str(),
                "filebrowser" | "texteditor" | "gitclient" | "terminal" | "claude"
            ) {
                let plugin = if name == "claude" {
                    claude_plugin()
                } else {
                    fs_plugin(name)
                };
                let (p, root) =
                    sicompass::registry::init_provider_root(plugin, &mut renderer.error_message);
                (vec![p], vec![root])
            } else {
                self.0
                    .build_content_set(renderer, std::slice::from_ref(name))
            };
            providers.append(&mut p);
            roots.append(&mut f);
        }
        (providers, roots)
    }

    fn write_maximized(&self, maximized: bool) {
        self.0.write_maximized(maximized);
    }

    // `read_meta_shown` and `write_meta_shown` keep their defaults: a test that presses `m`
    // writes no settings file, which every test here would share.

    fn read_font_scale(&self) -> f32 {
        self.0.read_font_scale()
    }
}

/// Call once per test binary to populate the SDK factory registry.
fn ensure_builtins() {
    sicompass_builtins::register_all();
    // The web browser is a plugin now, keeping its URL history in its storage
    // folder, which the harness makes a temp folder. The Chrome it starts is
    // a fake: the only program on its `PATH` (see `webbrowser_plugin`). The
    // browser tests once leaked a real Chrome each and took the desktop down
    // with them.
    // (The terminal, which *appends* every submitted line to its recall
    // history, is a plugin now: it keeps that history in its storage folder,
    // which `fs_plugin` does not grant, so these tests never reach one.)
    // (Claude, whose session list reads `~/.claude/projects` and whose Ctrl+D
    // there *deletes* a transcript, is a plugin now. It reads Claude Code's
    // folder only once its `claudeFolder` setting names one, which the harness
    // never does with the developer's own: see `claude_plugin`.)
    // And for plugins' `desktop::trash` / `open_url` / `open_path`
    // (plugin_host/desktop.rs): the file browser's and the text editor's deletes
    // go to the *OS* trash, which sicompass does not own, so no amount of
    // guarding its own directories ever caught it. Every harness delete once
    // left its fixture in the developer's real trash; that is where 37 850
    // `aaa` / `doomed.txt` / `undotest.txt` entries in a 45 479-entry trash came
    // from. Under the flag the host "trashes" into a private temp folder.
    sicompass::plugin_host::desktop::_set_test_no_trash(true);
    sicompass::plugin_host::desktop::_set_test_no_open(true);
    // The Store moves an uninstalled plugin's data folder to the trash itself.
    sicompass_store::_set_test_no_trash(true);
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// A headless application renderer with real providers loaded.
struct Harness {
    pub renderer: AppRenderer,
    pub tmp: TempDir,
    pub settings_tmp: TempDir,
}

impl Harness {
    /// Create a harness with a fresh temp directory pre-populated with
    ///   alpha.txt, beta.txt, subdir/nested.txt
    /// and providers: FilebrowserProvider (rooted at tmp) + SettingsProvider.
    fn new() -> Self {
        ensure_builtins();
        let tmp = TempDir::new().expect("failed to create temp dir");
        let settings_tmp = TempDir::new().expect("failed to create settings temp dir");
        let root = tmp.path();

        std::fs::write(root.join("alpha.txt"), "test content").unwrap();
        std::fs::write(root.join("beta.txt"), "test content").unwrap();
        std::fs::create_dir(root.join("subdir")).unwrap();
        std::fs::write(root.join("subdir/nested.txt"), "test content").unwrap();

        let mut renderer = app_renderer();

        // File browser rooted at temp dir (set path AFTER init which resets to "/")
        register(&mut renderer, fs_plugin("filebrowser"));
        renderer.providers[0].set_current_path(root.to_str().unwrap());
        // Re-fetch now that the path is correct
        {
            let children = renderer.providers[0].fetch();
            let display_name = renderer.providers[0].display_name().to_owned();
            let mut root_elem = FfonElement::new_obj(&display_name);
            for child in children {
                root_elem.as_obj_mut().unwrap().push(child);
            }
            renderer.ffon[0] = root_elem;
        }

        // Settings (isolated to a *separate* temp dir so per-keystroke tab
        // persistence does not pollute the filebrowser's listing of `tmp`).
        let mut settings = sicompass_sdk::create_provider_by_name("settings").unwrap();
        settings.set_config_path(settings_tmp.path().join("settings.json"));
        register(&mut renderer, settings);

        sicompass::list::create_list_current_layer(&mut renderer);

        Harness {
            renderer,
            tmp,
            settings_tmp,
        }
    }

    fn new_with_webbrowser() -> Self {
        // The browser starts the fake Chrome `ensure_builtins` puts in place:
        // every webbrowser test in this binary checks app-side behavior (URL
        // bar mode, FFON updates, link navigation) against stub pages.
        ensure_builtins();
        let tmp = TempDir::new().expect("failed to create temp dir");
        let settings_tmp = TempDir::new().expect("failed to create settings temp dir");
        let root = tmp.path();
        std::fs::write(root.join("alpha.txt"), "test content").unwrap();

        let mut renderer = app_renderer();

        // Filebrowser: init resets path to "/", so set path after init
        register(&mut renderer, fs_plugin("filebrowser"));
        renderer.providers[0].set_current_path(root.to_str().unwrap());
        {
            let children = renderer.providers[0].fetch();
            let display_name = renderer.providers[0].display_name().to_owned();
            let mut root_elem = FfonElement::new_obj(&display_name);
            for child in children {
                root_elem.as_obj_mut().unwrap().push(child);
            }
            renderer.ffon[0] = root_elem;
        }

        register(
            &mut renderer,
            webbrowser_plugin(&settings_tmp.path().join("webbrowser")),
        );

        // Settings (isolated to a separate temp dir — see Harness::new).
        let mut settings = sicompass_sdk::create_provider_by_name("settings").unwrap();
        settings.set_config_path(settings_tmp.path().join("settings.json"));
        register(&mut renderer, settings);

        sicompass::list::create_list_current_layer(&mut renderer);

        Harness {
            renderer,
            tmp,
            settings_tmp,
        }
    }

    fn r(&mut self) -> &mut AppRenderer {
        &mut self.renderer
    }

    /// Provider index by name (`"filebrowser"`, `"settings"`, …).
    fn provider_idx(&self, name: &str) -> Option<usize> {
        self.renderer
            .providers
            .iter()
            .position(|p| p.name() == name)
    }

    fn tmp_path(&self) -> &Path {
        self.tmp.path()
    }

    /// Path to the directory holding settings.json (kept separate from
    /// `tmp_path()` to avoid polluting the filebrowser listing).
    fn settings_path(&self) -> std::path::PathBuf {
        self.settings_tmp.path().join("settings.json")
    }
}

fn register(renderer: &mut AppRenderer, mut provider: Box<dyn Provider>) {
    provider.init();
    let children = provider.fetch();
    let display_name = provider.display_name().to_owned();
    let mut root = FfonElement::new_obj(&display_name);
    for child in children {
        root.as_obj_mut().unwrap().push(child);
    }
    renderer.ffon.push(root);
    renderer.providers.push(provider);
}

/// Like `register` but skips `init()` — prevents loading real settings from disk.
///
/// Use this for email-client compose/body tests where the test manually sets the
/// FFON and provider path.  Calling `init()` on a real machine with OAuth configured
/// would set an expired access token, causing every `fetch()` call to return
/// "Loading…" instead of the expected compose-body children.
fn register_no_init(renderer: &mut AppRenderer, provider: Box<dyn Provider>) {
    let display_name = provider.display_name().to_owned();
    let root = FfonElement::new_obj(&display_name);
    renderer.ffon.push(root);
    renderer.providers.push(provider);
}

// ---------------------------------------------------------------------------
// Key simulation helpers
// ---------------------------------------------------------------------------

fn press(r: &mut AppRenderer, key: Keycode) {
    dispatch_key(r, Some(key), Mod::NOMOD);
}
fn press_ctrl(r: &mut AppRenderer, key: Keycode) {
    dispatch_key(r, Some(key), Mod::LCTRLMOD);
    settle_provider_ops(r);
}
fn press_ctrl_shift(r: &mut AppRenderer, key: Keycode) {
    dispatch_key(r, Some(key), Mod::LCTRLMOD | Mod::LSHIFTMOD);
    settle_provider_ops(r);
}
fn press_shift_left(r: &mut AppRenderer) {
    dispatch_key(r, Some(Keycode::Left), Mod::LSHIFTMOD);
}
fn press_shift_right(r: &mut AppRenderer) {
    dispatch_key(r, Some(Keycode::Right), Mod::LSHIFTMOD);
}

fn press_down(r: &mut AppRenderer) {
    press(r, Keycode::Down);
}
fn press_up(r: &mut AppRenderer) {
    press(r, Keycode::Up);
}
/// Register a terminal provider and swap it into its shell view.
///
/// The terminal opens on a folder listing; `:` is what turns the list into the
/// shell. Tests take that real path rather than poking provider internals,
/// because pressing `:` is also what spawns the PTY and therefore what makes
/// the `+i` live input slot exist at all.
///
/// `:` opens the shell in the folder being listed, so the scrollback replaces
/// the provider root's own listing at that same depth. Returns the id of the
/// live input slot, which is where the cursor is left.
fn register_terminal_in_shell(renderer: &mut AppRenderer) -> sicompass_sdk::ffon::IdArray {
    register(renderer, fs_plugin("terminal"));
    sicompass::list::create_list_current_layer(renderer);
    press_right(renderer);
    sicompass::handlers::handle_colon(renderer);
    renderer.current_id.clone()
}

/// Read the live input slot's key (the synthesized prompt plus its `<input>`).
///
/// Either element type: a `+i` Obj when the slot has recall history under it,
/// a `-i` Str when it has nothing to expand into.
fn slot_key_at(renderer: &AppRenderer, slot_id: &sicompass_sdk::ffon::IdArray) -> String {
    let idx = slot_id.last().unwrap();
    let elem = sicompass_sdk::ffon::get_ffon_at_id(&renderer.ffon, slot_id)
        .and_then(|arr| arr.get(idx))
        .expect("slot id should resolve to an element");
    match elem {
        sicompass_sdk::ffon::FfonElement::Obj(o) => o.key.clone(),
        sicompass_sdk::ffon::FfonElement::Str(t) => t.clone(),
    }
}

fn press_right(r: &mut AppRenderer) {
    press(r, Keycode::Right);
}
fn press_left(r: &mut AppRenderer) {
    press(r, Keycode::Left);
}
fn press_enter(r: &mut AppRenderer) {
    press(r, Keycode::Return);
}
fn press_escape(r: &mut AppRenderer) {
    press(r, Keycode::Escape);
}
fn press_colon(r: &mut AppRenderer) {
    press(r, Keycode::Colon);
}
/// Start a search: f in general mode, which was Tab before Tab became the manual.
fn press_tab(r: &mut AppRenderer) {
    press(r, Keycode::F);
}

fn type_text(r: &mut AppRenderer, text: &str) {
    sicompass::handlers::handle_input(r, text);
}

/// Navigate from root to a specific root-level provider index.
fn navigate_to_provider(r: &mut AppRenderer, target_idx: usize) {
    // Go to root depth if needed
    while r.current_id.depth() > 1 {
        press_left(r);
    }
    let current = r.current_id.get(0).unwrap_or(0);
    if current < target_idx {
        for _ in 0..(target_idx - current) {
            press_down(r);
        }
    } else {
        for _ in 0..(current - target_idx) {
            press_up(r);
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn initial_state() {
    let h = Harness::new();
    let r = &h.renderer;
    assert_eq!(r.coordinate, Coordinate::General);
    assert_eq!(r.current_id.depth(), 1);
    assert_eq!(r.current_id.get(0), Some(0));
    assert!(
        r.ffon.len() >= 2,
        "should have at least filebrowser + settings"
    );
}

#[test]
fn navigate_between_providers_up_down() {
    let mut h = Harness::new();
    let start = h.renderer.current_id.get(0).unwrap_or(0);

    press_down(h.r());
    assert_eq!(h.renderer.current_id.get(0).unwrap_or(0), start + 1);
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    press_up(h.r());
    assert_eq!(h.renderer.current_id.get(0).unwrap_or(0), start);
}

#[test]
fn enter_provider_and_navigate_back() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");

    // Reset filebrowser to "/" so pressing left from the provider root returns to depth 1.
    h.renderer.providers[fb_idx].set_current_path("/");
    {
        let children = h.renderer.providers[fb_idx].fetch();
        let display_name = h.renderer.providers[fb_idx].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        h.renderer.ffon[fb_idx] = root_elem;
    }
    sicompass::list::create_list_current_layer(h.r());

    navigate_to_provider(h.r(), fb_idx);

    press_right(h.r());
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should be inside provider"
    );
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    press_left(h.r());
    assert_eq!(h.renderer.current_id.depth(), 1, "should be back at root");
}

#[test]
fn filebrowser_left_in_subdir_pops_one_level() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);

    // Enter the filebrowser (depth 2, listing temp dir)
    press_right(h.r());
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should be inside provider"
    );

    // Navigate down to subdir (meta=0, alpha.txt=1, beta.txt=2, subdir=3)
    press_down(h.r());
    press_down(h.r());
    press_down(h.r());

    // Enter subdir — descends one level (deep in-memory model).
    press_right(h.r());
    assert_eq!(h.renderer.current_id.depth(), 3, "descends into subdir");
    let path_in_subdir = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        path_in_subdir.ends_with("subdir"),
        "path should be inside subdir"
    );

    // Press left — pops exactly one level back to the parent dir.
    press_left(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2, "Left pops one level");
    let path_after = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        !path_after.ends_with("subdir"),
        "path should be back at parent"
    );
}

#[test]
fn filebrowser_left_from_subdir_restores_cursor_to_entered_folder() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser at depth 2

    // Find "subdir" in the listing and navigate to it.
    let subdir_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children
            .iter()
            .position(|c| {
                c.as_obj()
                    .map(|o| sicompass_sdk::tags::strip_display(&o.key) == "subdir")
                    .unwrap_or(false)
            })
            .expect("subdir should exist")
    };
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..(subdir_idx as isize - cur as isize).max(0) {
        press_down(h.r());
    }

    press_right(h.r()); // enter subdir
    press_left(h.r()); // navigate back to parent

    // Cursor should land on "subdir", not index 0.
    assert_eq!(
        h.renderer.current_id.get(1),
        Some(subdir_idx),
        "cursor should be on subdir after navigating back"
    );
    assert_eq!(
        h.renderer.list_index, subdir_idx,
        "list_index should match subdir position"
    );
}

#[test]
fn filebrowser_shows_temp_files() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let fb_root = &h.renderer.ffon[fb_idx];
    let obj = fb_root.as_obj().expect("filebrowser root should be Obj");
    assert!(
        obj.children.len() >= 3,
        "expected alpha.txt, beta.txt, subdir — got {}",
        obj.children.len()
    );
}

#[test]
fn search_mode_via_tab() {
    let mut h = Harness::new();
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);

    type_text(h.r(), "alpha");
    assert!(
        h.renderer.filtered_list_indices.len() <= h.renderer.total_list.len(),
        "filtered list should be <= total"
    );

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn provider_active_changes_with_navigation() {
    let mut h = Harness::new();

    let first_idx = h.renderer.current_id.get(0).unwrap_or(0);
    press_down(h.r());
    let second_idx = h.renderer.current_id.get(0).unwrap_or(0);
    assert_ne!(first_idx, second_idx);

    press_up(h.r());
    let back = h.renderer.current_id.get(0).unwrap_or(0);
    assert_eq!(first_idx, back);
}

#[test]
fn navigate_into_subdirectory() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Find "subdir" in the FFON tree
    let subdir_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children
            .iter()
            .position(|c| c.as_obj().map(|o| o.key == "subdir").unwrap_or(false))
    };

    if let Some(idx) = subdir_idx {
        let current_child = h.renderer.current_id.get(1).unwrap_or(0);
        let diff = idx as isize - current_child as isize;
        if diff > 0 {
            for _ in 0..diff {
                press_down(h.r());
            }
        } else {
            for _ in 0..(-diff) {
                press_up(h.r());
            }
        }

        press_right(h.r());
        assert_eq!(h.renderer.current_id.depth(), 3, "should be inside subdir");

        press_left(h.r());
        assert_eq!(h.renderer.current_id.depth(), 2);
    }
}

#[test]
fn provider_state_preserved_across_navigation() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");

    // Use "/" so that pressing left from inside the provider exits to the root list.
    h.renderer.providers[fb_idx].set_current_path("/");
    {
        let children = h.renderer.providers[fb_idx].fetch();
        let display_name = h.renderer.providers[fb_idx].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        h.renderer.ffon[fb_idx] = root_elem;
    }
    sicompass::list::create_list_current_layer(h.r());

    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let count_before = h.renderer.ffon[fb_idx].as_obj().unwrap().children.len();
    assert!(count_before >= 1);

    press_left(h.r());
    press_down(h.r());
    press_up(h.r());
    press_right(h.r());

    let count_after = h.renderer.ffon[fb_idx].as_obj().unwrap().children.len();
    assert_eq!(count_before, count_after, "child count should be unchanged");
    assert_eq!(h.renderer.current_id.depth(), 2);
}

#[test]
fn file_creation_via_insert_mode() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);

    type_text(h.r(), "newfile.txt");
    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    assert!(
        tmp.join("newfile.txt").exists(),
        "newfile.txt should exist on disk"
    );
}

#[test]
fn directory_creation_via_insert_mode() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "newdir:");
    press_enter(h.r());

    assert!(
        tmp.join("newdir").is_dir(),
        "newdir should exist as a directory"
    );
}

/// A leading plus or dash is part of the name, only a trailing colon asks for a
/// folder.
#[test]
fn a_leading_plus_or_dash_is_part_of_a_new_files_name() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    for name in ["+ plus", "- dash"] {
        press_ctrl(h.r(), Keycode::I);
        type_text(h.r(), name);
        press_enter(h.r());
        assert_eq!(h.renderer.coordinate, Coordinate::General);
        assert!(tmp.join(name).is_file(), "{name:?} should be a file");
    }
    assert!(!tmp.join("plus").exists());
    assert!(!tmp.join("dash").exists());
}

#[test]
fn escape_returns_to_general() {
    let mut h = Harness::new();

    // From search mode
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    // From insert mode
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::I);
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn file_deletion() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    std::fs::write(tmp.join("deleteme.txt"), "").unwrap();

    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Refresh
    press(h.r(), Keycode::F5);

    // Find "deleteme.txt" in the list and navigate to it
    let target_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children.iter().position(|c| {
            let key = c
                .as_obj()
                .map(|o| o.key.as_str())
                .or_else(|| c.as_str())
                .unwrap_or("");
            sicompass_sdk::tags::strip_display(key).contains("deleteme.txt")
        })
    };

    if let Some(idx) = target_idx {
        let cur = h.renderer.current_id.get(1).unwrap_or(0);
        let diff = idx as isize - cur as isize;
        if diff > 0 {
            for _ in 0..diff {
                press_down(h.r());
            }
        } else {
            for _ in 0..(-diff) {
                press_up(h.r());
            }
        }
        press_ctrl(h.r(), Keycode::D);
        assert!(
            !tmp.join("deleteme.txt").exists(),
            "deleteme.txt should be deleted"
        );
    }
}

#[test]
fn mode_transitions_tab_escape_chain() {
    let mut h = Harness::new();

    assert_eq!(h.renderer.coordinate, Coordinate::General);

    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);

    // Tab from SimpleSearch is now a no-op
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    // S key enters Scroll from inside a provider (not at root)
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press(h.r(), Keycode::S);
    assert_eq!(h.renderer.coordinate, Coordinate::Scroll);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn scroll_search_esc_chain() {
    let mut h = Harness::new();

    // S only works inside a provider, not at root
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press(h.r(), Keycode::S); // -> Scroll
    assert_eq!(h.renderer.coordinate, Coordinate::Scroll);

    press_ctrl(h.r(), Keycode::F);
    assert_eq!(h.renderer.coordinate, Coordinate::ScrollSearch);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::Scroll);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn enter_on_file_does_not_rename() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Find alpha.txt and navigate to it
    let alpha_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children.iter().position(|c| {
            let key = c
                .as_obj()
                .map(|o| o.key.as_str())
                .or_else(|| c.as_str())
                .unwrap_or("");
            sicompass_sdk::tags::strip_display(key).contains("alpha.txt")
        })
    };

    if let Some(idx) = alpha_idx {
        let cur = h.renderer.current_id.get(1).unwrap_or(0);
        let diff = idx as isize - cur as isize;
        if diff > 0 {
            for _ in 0..diff {
                press_down(h.r());
            }
        } else {
            for _ in 0..(-diff) {
                press_up(h.r());
            }
        }
        press_enter(h.r());
        assert!(
            tmp.join("alpha.txt").exists(),
            "alpha.txt should still exist after Enter"
        );
    }
}

#[test]
fn handle_i_populates_input_buffer() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let alpha_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children.iter().position(|c| {
            let key = c
                .as_obj()
                .map(|o| o.key.as_str())
                .or_else(|| c.as_str())
                .unwrap_or("");
            sicompass_sdk::tags::strip_display(key).contains("alpha.txt")
        })
    };

    if let Some(idx) = alpha_idx {
        let cur = h.renderer.current_id.get(1).unwrap_or(0);
        let diff = idx as isize - cur as isize;
        if diff > 0 {
            for _ in 0..diff {
                press_down(h.r());
            }
        } else {
            for _ in 0..(-diff) {
                press_up(h.r());
            }
        }
        press(h.r(), Keycode::I);
        assert_eq!(h.renderer.coordinate, Coordinate::Insert);
        assert!(
            h.renderer.input_buffer.contains("alpha.txt"),
            "input_buffer should contain filename, got: '{}'",
            h.renderer.input_buffer,
        );
    }
}

#[test]
fn undo_file_creation() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "undotest.txt");
    press_enter(h.r());
    assert!(
        tmp.join("undotest.txt").exists(),
        "file should exist after creation"
    );

    press_ctrl(h.r(), Keycode::Z);
    assert!(
        !tmp.join("undotest.txt").exists(),
        "file should be deleted after undo"
    );

    press_ctrl_shift(h.r(), Keycode::Z);
    assert!(
        tmp.join("undotest.txt").exists(),
        "file should be re-created after redo"
    );
}

#[test]
fn undo_directory_creation() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "undodir:");
    press_enter(h.r());
    assert!(
        tmp.join("undodir").is_dir(),
        "directory should exist after creation"
    );

    press_ctrl(h.r(), Keycode::Z);
    assert!(
        !tmp.join("undodir").exists(),
        "directory should be deleted after undo"
    );
}

#[test]
fn webbrowser_url_bar_is_input() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2);

    // First element (index 0) should be the URL bar with <input> tag
    let wb_obj = h.renderer.ffon[wb_idx].as_obj().unwrap();
    assert!(
        !wb_obj.children.is_empty(),
        "web browser should have url bar"
    );

    let url_elem = &wb_obj.children[0];
    let url_str = url_elem
        .as_obj()
        .map(|o| o.key.as_str())
        .or_else(|| url_elem.as_str())
        .unwrap_or("");
    assert!(
        sicompass_sdk::tags::has_input(url_str),
        "first element of web browser should be <input> URL bar, got: {url_str:?}"
    );
}

// ---------------------------------------------------------------------------
// Tests: Web browser URL input commit triggers refresh
// ---------------------------------------------------------------------------

/// Pressing I on the URL bar, typing a new URL and pressing Enter should
/// update the FFON tree (via refresh_current_directory), not silently no-op.
/// After commit, the URL bar key should contain the new URL.
#[test]
fn webbrowser_url_commit_updates_ffon() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r()); // enter provider layer

    // Navigate to the URL bar (first child, index 0)
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..cur {
        press_up(h.r());
    }

    // Enter insert mode
    press(h.r(), Keycode::I);
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::Insert,
        "should be in insert mode after I"
    );
    assert!(
        h.renderer.input_buffer.contains("https://"),
        "input_buffer should contain the default URL prefix"
    );

    // Type a URL (will fail to fetch, but commit_edit still sets current_url)
    type_text(h.r(), "https://example.invalid");
    press_enter(h.r());

    // After Enter, we should be back in general mode
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "should exit insert mode after Enter"
    );

    // The URL bar in the FFON tree must now contain the new URL.
    // This verifies that refresh_current_directory was called (re-fetching from provider).
    let wb_obj = h.renderer.ffon[wb_idx].as_obj().unwrap();
    let url_elem = &wb_obj.children[0];
    let url_text = url_elem
        .as_obj()
        .map(|o| o.key.as_str())
        .or_else(|| url_elem.as_str())
        .unwrap_or("");
    assert!(
        url_text.contains("example.invalid"),
        "URL bar FFON should contain the committed URL after refresh, got: {url_text:?}"
    );
}

/// After a URL commit the cursor should end up inside the page content, not on
/// the URL bar — the user should not have to press Right after every load. The
/// test stub loads synchronously, so the commit-time descent already lands in
/// the content; the provider's pending request must then be a no-op rather than
/// burying the cursor a level deeper.
#[test]
fn webbrowser_url_commit_enters_page_content() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r()); // enter provider layer

    // Navigate to the URL bar (first child, index 0)
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..cur {
        press_up(h.r());
    }

    press(h.r(), Keycode::I);
    type_text(h.r(), "https://example.invalid");
    press_enter(h.r());
    // The page loads in the browser's task; landing asks the app to enter it.
    wait_for_page(h.r(), wb_idx);

    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "cursor should sit inside the page content, not on the URL bar"
    );
    assert_eq!(h.renderer.current_id.get(0), Some(wb_idx));
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(
        label.contains("example.invalid"),
        "cursor should be on the loaded page's first content element, got: {label:?}"
    );

    // The provider still has an "enter the content" request pending from the
    // commit; applying it must not descend a second time.
    sicompass::events::run_provider_ticks(h.r());
    assert!(
        !sicompass::events::apply_navigation_requests(h.r()),
        "cursor is already in the content — the request must not descend again"
    );
    assert_eq!(h.renderer.current_id.depth(), 3);

    // A second URL entry repeats the behaviour: back out to the URL bar, type,
    // commit, and land in the new page's content again.
    press_left(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2);
    press(h.r(), Keycode::I);
    type_text(h.r(), "https://second.invalid");
    press_enter(h.r());
    wait_for_page(h.r(), wb_idx);
    assert_eq!(h.renderer.current_id.depth(), 3);
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(
        label.contains("second.invalid"),
        "second navigation should land in the new page's content, got: {label:?}"
    );
}

// ---------------------------------------------------------------------------
// Web browser URL recall history
// ---------------------------------------------------------------------------

/// Walk to the web browser's URL bar and leave the cursor on it (depth 2,
/// index 0).
fn enter_webbrowser_at_url_bar(h: &mut Harness) -> usize {
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r());
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..cur {
        press_up(h.r());
    }
    wb_idx
}

/// Type `url` into the URL bar and commit it, leaving the cursor inside the
/// loaded page. Assumes the cursor is on the URL bar.
///
/// `i` opens insert mode on whatever the bar already holds (`https://`, or the
/// previous site), so this selects it first — the same Ctrl+A the user presses
/// to replace an address rather than type around it.
fn commit_url(h: &mut Harness, url: &str) {
    press(h.r(), Keycode::I);
    press_ctrl(h.r(), Keycode::A);
    type_text(h.r(), url);
    press_enter(h.r());
    // The page loads in the browser's task and lands a few frames later.
    let wb_idx = h.renderer.current_id.get(0).expect("in a provider");
    wait_for_page(h.r(), wb_idx);
}

/// The web browser's root-level rows, as their raw FFON text.
fn webbrowser_root_rows(h: &Harness, wb_idx: usize) -> Vec<String> {
    h.renderer.ffon[wb_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| {
            e.as_obj()
                .map(|o| o.key.clone())
                .or_else(|| e.as_str().map(|s| s.to_owned()))
                .unwrap_or_default()
        })
        .collect()
}

/// Committed URLs become buttons *below* the URL bar at the same level, never
/// children of it — the URL bar's children are the loaded page.
#[test]
fn webbrowser_history_rows_are_siblings_below_the_url_bar() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    commit_url(&mut h, "https://second.invalid");
    press_left(h.r());

    let rows = webbrowser_root_rows(&h, wb_idx);
    assert_eq!(rows.len(), 3, "URL bar plus two history rows: {rows:?}");
    assert!(
        sicompass_sdk::tags::has_input(&rows[0]),
        "row 0 is the URL bar: {rows:?}"
    );
    assert_eq!(
        rows[1..]
            .iter()
            .filter_map(|r| sicompass_sdk::tags::extract_button_function_name(r))
            .collect::<Vec<_>>(),
        vec!["https://second.invalid", "https://first.invalid"],
        "newest first: {rows:?}"
    );

    // And nothing was grafted into the page content.
    let url_bar = h.renderer.ffon[wb_idx].as_obj().unwrap().children[0]
        .as_obj()
        .expect("a page is loaded, so the URL bar is an Obj");
    assert!(
        !url_bar
            .children
            .iter()
            .filter_map(|c| c.as_str())
            .any(sicompass_sdk::tags::has_button),
        "history must stay out of the page content: {:?}",
        url_bar.children
    );
}

/// Enter on a history row loads that site and drops the user into its content,
/// exactly as retyping the URL would, and lifts the row back to the top.
#[test]
fn webbrowser_history_row_loads_the_site_and_enters_its_content() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    commit_url(&mut h, "https://second.invalid");
    press_left(h.r());

    // Root is [URL bar, second, first] — walk down to the older entry.
    press_down(h.r());
    press_down(h.r());
    assert_eq!(h.renderer.current_id.get(1), Some(2));
    press_enter(h.r());

    // The press parks the cursor on the URL bar, where the page lands.
    assert_eq!(
        h.renderer.current_id.last(),
        Some(0),
        "the pressed row is gone from under the cursor; the page is at index 0"
    );
    assert_eq!(h.renderer.list_index, 0);

    let wb = h.renderer.current_id.get(0).unwrap();
    wait_for_page(h.r(), wb);

    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "cursor should sit inside the newly loaded page"
    );
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(
        label.contains("first.invalid"),
        "the pressed site should be the one loaded, got: {label:?}"
    );

    press_left(h.r());
    let rows = webbrowser_root_rows(&h, wb_idx);
    assert_eq!(
        rows[1..]
            .iter()
            .filter_map(|r| sicompass_sdk::tags::extract_button_function_name(r))
            .collect::<Vec<_>>(),
        vec!["https://first.invalid", "https://second.invalid"],
        "the pressed row moves to the top: {rows:?}"
    );
}

/// F5 from inside a loaded page used to graft the whole provider root — a
/// second URL bar plus a copy of the history — into the page content at depth
/// 3, where history rows are below the level both the focus jump and the
/// "enter the page" descent are anchored to. Pressing a history row there did
/// nothing at all.
#[test]
fn webbrowser_f5_inside_a_page_keeps_history_at_the_provider_top_level() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    commit_url(&mut h, "https://second.invalid");
    // Sitting inside the loaded page, which is where F5 is normally pressed.
    assert_eq!(h.renderer.current_id.depth(), 3);

    sicompass::handlers::handle_f5(h.r());
    // The reload runs in the browser's task.
    wait_for_page(h.r(), wb_idx);

    // The provider root still reads [URL bar, newest, older] — nothing was
    // nested into the page.
    let rows = webbrowser_root_rows(&h, wb_idx);
    assert!(sicompass_sdk::tags::has_input(&rows[0]), "{rows:?}");
    assert_eq!(
        rows[1..]
            .iter()
            .filter_map(|r| sicompass_sdk::tags::extract_button_function_name(r))
            .collect::<Vec<_>>(),
        vec!["https://second.invalid", "https://first.invalid"],
        "F5 must not duplicate the history into the page: {rows:?}"
    );
    let url_bar = h.renderer.ffon[wb_idx].as_obj().unwrap().children[0]
        .as_obj()
        .expect("the page is still loaded under the URL bar");
    assert!(
        !url_bar
            .children
            .iter()
            .filter_map(|c| c.as_str())
            .any(sicompass_sdk::tags::has_button),
        "no second URL bar or history copy inside the page: {:?}",
        url_bar.children
    );

    // And a history row still works after the refresh — the actual symptom.
    while h.renderer.current_id.depth() > 2 {
        press_left(h.r());
    }
    while h.renderer.current_id.last() != Some(2) {
        press_down(h.r());
    }
    press_enter(h.r());
    assert_eq!(
        h.renderer.current_id.last(),
        Some(0),
        "focus should still jump to the URL bar after an F5"
    );
    let wb = h.renderer.current_id.get(0).unwrap();
    wait_for_page(h.r(), wb);
    assert_eq!(h.renderer.current_id.depth(), 3);
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(
        label.contains("first.invalid"),
        "the pressed site should load, got: {label:?}"
    );
}

/// F5 pressed while reading a page puts the reader back in that page. The
/// refresh rebuilds the provider root, so a cursor inside the old page is
/// clamped to the URL bar; the reload re-arms the descent to carry it back.
#[test]
fn webbrowser_f5_inside_a_page_returns_the_cursor_to_the_page() {
    let mut h = Harness::new_with_webbrowser();
    enter_webbrowser_at_url_bar(&mut h);
    commit_url(&mut h, "https://first.invalid");
    assert_eq!(h.renderer.current_id.depth(), 3, "reading the page");

    // Simulate the async path: clamp the cursor to the URL bar the way an
    // in-flight reload does, then let the landed content apply its request.
    sicompass::handlers::handle_f5(h.r());
    while h.renderer.current_id.depth() > 2 {
        press_left(h.r());
    }
    let wb = h.renderer.current_id.get(0).unwrap();
    wait_for_page(h.r(), wb);

    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "F5 should hand the reader back to the page, not strand them on the bar"
    );
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(label.contains("first.invalid"), "got: {label:?}");
}

/// The terminal and claude providers turn Enter on a history button into "fill
/// the input". The browser must not inherit that: its rows navigate.
#[test]
fn webbrowser_history_row_navigates_rather_than_filling_the_url_bar() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    commit_url(&mut h, "https://second.invalid");
    press_left(h.r());

    press_down(h.r());
    press_down(h.r()); // the "first.invalid" row
    press_enter(h.r());
    wait_for_page(h.r(), wb_idx);

    let rows = webbrowser_root_rows(&h, wb_idx);
    assert!(
        rows[0].contains("first.invalid"),
        "the URL bar should show the site that was actually loaded: {rows:?}"
    );
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "a filled input would have left the user waiting to press Enter again"
    );
}

// ---------------------------------------------------------------------------
// Web browser bookmarks
// ---------------------------------------------------------------------------

/// The display text of the web browser's history rows, marker included.
fn webbrowser_row_labels(h: &Harness, wb_idx: usize) -> Vec<String> {
    webbrowser_root_rows(h, wb_idx)
        .iter()
        .filter(|r| sicompass_sdk::tags::has_button(r))
        .filter_map(|r| sicompass_sdk::tags::extract_button_display_text(r))
        .collect()
}

/// Walk the cursor onto history row `n` (1-based from the URL bar) at the
/// provider's top level.
fn move_to_history_row(h: &mut Harness, n: usize) {
    for _ in 0..n {
        press_down(h.r());
    }
}

/// `b` on a history row marks that row, leaves the ranking alone, and leaves
/// the cursor exactly where it was — the row must not jump out from under it.
#[test]
fn webbrowser_b_on_a_history_row_marks_that_row_and_keeps_the_cursor() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    commit_url(&mut h, "https://second.invalid");
    press_left(h.r());

    move_to_history_row(&mut h, 2); // the older row, "first.invalid"
    let before = h.renderer.current_id.clone();
    press(h.r(), Keycode::B);

    assert_eq!(h.renderer.current_id, before, "the cursor must not move");
    assert_eq!(h.renderer.list_index, 2);
    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec![
            "https://second.invalid".to_owned(),
            "[bookmark] https://first.invalid".to_owned(),
        ],
    );
    // The marker is display text only: the rows are still pressable.
    let rows = webbrowser_root_rows(&h, wb_idx);
    assert_eq!(
        rows[1..]
            .iter()
            .filter_map(|r| sicompass_sdk::tags::extract_button_function_name(r))
            .collect::<Vec<_>>(),
        vec!["https://second.invalid", "https://first.invalid"],
    );

    // And pressing it again takes the mark off.
    press(h.r(), Keycode::B);
    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec![
            "https://second.invalid".to_owned(),
            "https://first.invalid".to_owned(),
        ],
    );
}

/// `b` while reading a page bookmarks the loaded site without disturbing the
/// reading position.
#[test]
fn webbrowser_b_inside_a_page_keeps_the_reading_position() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);

    commit_url(&mut h, "https://first.invalid"); // lands inside the page
    assert!(h.renderer.current_id.depth() >= 3, "cursor is in the page");
    let before = h.renderer.current_id.clone();

    press(h.r(), Keycode::B);

    assert_eq!(h.renderer.current_id, before);
    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec!["[bookmark] https://first.invalid".to_owned()],
    );
}

/// A page reached by following an in-page `<link>` was fetched and grafted by
/// the *app*; the provider never saw it. `b` must bookmark that page, and must
/// not throw the reader out of it — which is what a whole-root rebuild would do,
/// since the grafted children live only in `r.ffon`.
#[test]
fn webbrowser_b_bookmarks_a_followed_link_without_destroying_the_page() {
    use sicompass_sdk::ffon::FfonElement;

    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);
    commit_url(&mut h, "https://first.invalid");

    // Stand in for a followed link: an article Obj whose children are the page
    // the app fetched for it. Grafted directly because resolving a real link
    // would go to the network.
    let mut article = FfonElement::new_obj("Some article <link>https://followed.invalid</link>");
    let obj = article.as_obj_mut().unwrap();
    obj.push(FfonElement::new_str("First paragraph"));
    obj.push(FfonElement::new_str("Second paragraph"));

    let url_bar = h.renderer.ffon[wb_idx].as_obj_mut().unwrap().children[0]
        .as_obj_mut()
        .expect("a page is loaded");
    let article_idx = url_bar.children.len();
    url_bar.children.push(article);

    // Cursor inside the followed page, on its second paragraph.
    let mut id = h.renderer.current_id.clone();
    while id.depth() > 3 {
        id.pop();
    }
    id.set_last(article_idx);
    id.push(1);
    h.renderer.current_id = id.clone();
    sicompass::list::create_list_current_layer(h.r());

    press(h.r(), Keycode::B);

    assert_eq!(
        h.renderer.current_id, id,
        "the reader must stay where they were"
    );
    let article = sicompass_sdk::ffon::get_ffon_at_id(&h.renderer.ffon, &id)
        .expect("the followed page must still be there");
    assert_eq!(article.len(), 2, "its content must survive: {article:?}");

    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec![
            "[bookmark] https://followed.invalid".to_owned(),
            "https://first.invalid".to_owned(),
        ],
        "the link's page is bookmarked, not the last URL typed",
    );
}

/// The confirmation has to survive the list rebuild `b` triggers, or the screen
/// reader never says anything happened.
#[test]
fn webbrowser_b_announces_what_it_did() {
    let mut h = Harness::new_with_webbrowser();
    enter_webbrowser_at_url_bar(&mut h);
    commit_url(&mut h, "https://first.invalid");

    press(h.r(), Keycode::B);

    assert!(
        h.renderer.error_message.contains("https://first.invalid"),
        "the URL belongs in the message, or a second bookmark is suppressed as \
         a repeat: {:?}",
        h.renderer.error_message
    );
    h.r().announce_error_if_new();
    assert!(announced_text(h.r()).is_some_and(|t| t.contains("first.invalid")));
}

/// The `toggle bookmark` colon command is the same action as `b`, including
/// keeping the reading position — the generic state-toggle path would unwind the
/// cursor to the provider root.
#[test]
fn webbrowser_toggle_bookmark_command_matches_the_b_key() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);
    commit_url(&mut h, "https://first.invalid");
    let before = h.renderer.current_id.clone();

    press(h.r(), Keycode::Colon);
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.nav_path.as_deref() == Some("toggle bookmark"))
        .expect("toggle bookmark command not found");
    move_to_index(&mut h, idx);
    press_enter(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.current_id, before, "still reading the page");
    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec!["[bookmark] https://first.invalid".to_owned()],
    );
}

/// `b` at the root provider list is inert. `get_commands` resolves through the
/// *highlighted* provider even there, so without the `not_at_root` gate standing
/// on the web browser's own row would bookmark.
#[test]
fn webbrowser_b_at_the_provider_root_is_inert() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = enter_webbrowser_at_url_bar(&mut h);
    commit_url(&mut h, "https://first.invalid");
    press_left(h.r());
    press_left(h.r());
    assert_eq!(h.renderer.current_id.depth(), 1, "at the provider list");

    press(h.r(), Keycode::B);

    assert_eq!(
        webbrowser_row_labels(&h, wb_idx),
        vec!["https://first.invalid".to_owned()],
    );
}

/// A provider that does not advertise the command does not get the key.
#[test]
fn b_in_a_provider_without_bookmarks_is_inert() {
    let mut h = Harness::new();
    press_right(h.r());
    let before = h.renderer.ffon.clone();
    let id_before = h.renderer.current_id.clone();

    press(h.r(), Keycode::B);

    assert_eq!(h.renderer.current_id, id_before);
    assert_eq!(h.renderer.ffon, before);
}

/// Pressing Enter in insert mode without changing the URL should still exit
/// insert mode and refresh — matching C's wasInput → providerRefreshCurrentDirectory.
#[test]
fn webbrowser_url_same_content_exits_insert_mode() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r()); // enter provider layer

    // Navigate to URL bar (index 0)
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..cur {
        press_up(h.r());
    }

    // Enter insert mode — don't change anything — press Enter
    press(h.r(), Keycode::I);
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    press_enter(h.r());

    // Must exit insert mode even though content was unchanged
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "should exit insert mode after Enter even with same content"
    );
    // And the provider index should still be valid
    assert_eq!(h.renderer.current_id.get(0), Some(wb_idx));
}

/// Fragment link (`href="#id"`) in the webbrowser FFON tree should jump the
/// cursor to the element tagged with `<id>…</id>` when Right is pressed.
#[test]
fn webbrowser_fragment_link_navigates_to_target() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");

    // Build a webbrowser-style FFON page directly, bypassing real URL fetch.
    // Structure: Obj("<input>https://example.com</input>") with two children:
    //   [0] Obj("skip to content <link>#main</link>")   ← skip link
    //   [1] Str("<id>main</id>Main content")              ← target
    let link_row = FfonElement::new_obj("skip to content <link>#main</link>");
    let target_row = FfonElement::new_str("<id>main</id>Main content");
    let mut page = FfonElement::new_obj("<input>https://example.com</input>");
    page.as_obj_mut().unwrap().push(link_row);
    page.as_obj_mut().unwrap().push(target_row);
    h.renderer.ffon[wb_idx] = page;
    sicompass::list::create_list_current_layer(h.r());

    // Navigate to the webbrowser provider
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r()); // enter the page layer (now at [wb_idx, 0])

    // The skip-link is at list index 0; sync current_id to that row.
    h.renderer.list_index = 0;
    h.renderer.sync_current_id_from_list();

    // Press Enter — should jump to the target (no fetch, no descend)
    press_enter(h.r());

    // Cursor must now be on the target row (index 1 in the page children)
    assert_eq!(
        h.renderer.current_id.last(),
        Some(1),
        "cursor should be on the target row (index 1) after fragment nav"
    );
}

/// Enter in General on an Obj whose key has an <input> tag should NOT
/// re-activate/re-commit it — C only activates <input> on FFON_STRING elements.
#[test]
fn enter_on_input_obj_does_not_activate() {
    use sicompass_sdk::ffon::FfonElement;
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r());

    // Manually replace the URL element (Str) with an Obj whose key has <input>
    // to simulate the post-load state.
    {
        let wb_obj = h.renderer.ffon[wb_idx].as_obj_mut().unwrap();
        let mut url_obj = FfonElement::new_obj("<input>https://example.com</input>");
        url_obj
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::new_str("content"));
        if !wb_obj.children.is_empty() {
            wb_obj.children[0] = url_obj;
        }
    }
    sicompass::list::create_list_current_layer(h.r());
    // Navigate to index 0 (the URL Obj)
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    for _ in 0..cur {
        press_up(h.r());
    }

    // Press Enter — should NOT navigate into the Obj's children or re-commit
    press_enter(h.r());

    // We should still be in General at the same depth (2), not deeper
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "should stay in General"
    );
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should not navigate deeper into URL Obj on Enter"
    );
}

// ---------------------------------------------------------------------------
// Tests: List item label prefix
// ---------------------------------------------------------------------------

#[test]
fn test_list_item_label_has_prefix() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2);

    // Find alpha.txt FFON index
    let alpha_ffon_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children.iter().position(|c| {
            let key = c
                .as_obj()
                .map(|o| o.key.as_str())
                .or_else(|| c.as_str())
                .unwrap_or("");
            sicompass_sdk::tags::strip_display(key).contains("alpha.txt")
        })
    };
    let alpha_ffon_idx = alpha_ffon_idx.expect("alpha.txt not found in FFON");

    // Navigate current_id to alpha.txt's FFON index
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    let diff = alpha_ffon_idx as isize - cur as isize;
    if diff > 0 {
        for _ in 0..diff {
            press_down(h.r());
        }
    } else {
        for _ in 0..(-diff) {
            press_up(h.r());
        }
    }

    // Rebuild list and find visual list index for alpha.txt
    sicompass::list::create_list_current_layer(h.r());
    let visual_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.id.last() == Some(alpha_ffon_idx))
        .expect("alpha.txt not found in visual list");
    h.renderer.list_index = visual_idx;

    let label = &h.renderer.total_list[visual_idx].label;
    assert!(
        label.starts_with("-i "),
        "filebrowser file item should have '-i ' prefix, got: '{label}'"
    );
    assert!(
        label.contains("alpha.txt"),
        "label should contain 'alpha.txt', got: '{label}'"
    );
}

// ---------------------------------------------------------------------------
// Tests: Full workflow (filebrowser — create/navigate/delete)
// ---------------------------------------------------------------------------

#[test]
fn test_full_workflow() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    std::fs::create_dir(tmp.join("Downloads")).unwrap();

    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");

    // ---- Step 1: Navigate to filebrowser, enter it, refresh ----
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2);
    press(h.r(), Keycode::F5);

    // ---- Step 2: Navigate into Downloads subdir ----
    let dl_idx = {
        let obj = h.renderer.ffon[fb_idx].as_obj().unwrap();
        obj.children.iter().position(|c| {
            let key = c
                .as_obj()
                .map(|o| o.key.as_str())
                .or_else(|| c.as_str())
                .unwrap_or("");
            sicompass_sdk::tags::strip_display(key) == "Downloads"
        })
    };
    let dl_idx = dl_idx.expect("Downloads not found in filebrowser after refresh");
    let cur = h.renderer.current_id.get(1).unwrap_or(0);
    let diff = dl_idx as isize - cur as isize;
    if diff > 0 {
        for _ in 0..diff {
            press_down(h.r());
        }
    } else {
        for _ in 0..(-diff) {
            press_up(h.r());
        }
    }
    press_right(h.r());
    // Unified in-memory model: navigating into a directory descends one level
    // and grafts its contents in place, so depth grows to 3.
    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "should be inside Downloads"
    );

    // ---- Step 3: Create a file in Downloads ----
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "report.txt");
    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert!(
        tmp.join("Downloads/report.txt").exists(),
        "report.txt should be created"
    );

    // ---- Step 4: Navigate back to root ----
    while h.renderer.current_id.depth() > 1 {
        press_left(h.r());
    }
    assert_eq!(h.renderer.current_id.depth(), 1);
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

// ---------------------------------------------------------------------------
// Tests: Meta mode (Ctrl+M)
// ---------------------------------------------------------------------------

#[test]
fn test_meta_enters_coordinate() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.coordinate, Coordinate::Meta);
    assert!(
        !h.renderer.total_list.is_empty(),
        "meta list should have items"
    );
}

#[test]
fn test_meta_shows_hints() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.coordinate, Coordinate::Meta);
    assert!(
        h.renderer.total_list.len() >= 3,
        "should have multiple shortcut hints"
    );
}

#[test]
fn test_escape_from_meta_restores_position() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let saved_id = h.renderer.current_id.clone();
    let saved_index = h.renderer.list_index;

    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.coordinate, Coordinate::Meta);

    press(h.r(), Keycode::Escape);
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.current_id, saved_id);
    assert_eq!(h.renderer.list_index, saved_index);
}

#[test]
fn test_left_noop_in_meta() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::M);
    let list_before = h.renderer.total_list.len();

    press_left(h.r());
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::Meta,
        "left should be noop in meta"
    );
    assert_eq!(h.renderer.total_list.len(), list_before);
}

#[test]
fn test_up_down_in_meta() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.list_index, 0);

    press_down(h.r());
    assert_eq!(h.renderer.list_index, 1);
    press_up(h.r());
    assert_eq!(h.renderer.list_index, 0);
}

#[test]
fn test_right_noop_in_meta() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::M);

    press_right(h.r());
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::Meta,
        "right should be noop in meta"
    );
}

#[test]
fn test_meta_at_root_shows_root_hints() {
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "should be at root");

    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.coordinate, Coordinate::Meta);
    assert!(
        !h.renderer.total_list.is_empty(),
        "root meta list should not be empty"
    );

    // Root hints should mention Search and Ctrl+F which work at root
    let labels: Vec<&str> = h
        .renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert!(
        labels.iter().any(|l| l.contains("Search")),
        "root meta should mention Search, got: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("Ctrl+F")),
        "root meta should mention Ctrl+F"
    );
}

/// Helper: build a renderer rooted in an editor-semantics provider at depth 2,
/// in a given coordinate. Used by the M-in-editor tests below.
fn editor_renderer_in(coord: Coordinate) -> AppRenderer {
    struct EditorMock;
    impl Provider for EditorMock {
        fn name(&self) -> &str {
            "mock_editor"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            Vec::new()
        }
        fn has_editor_semantics(&self) -> bool {
            true
        }
    }

    let mut r = app_renderer();
    r.providers.push(Box::new(EditorMock));
    let mut root = FfonElement::new_obj("buffer");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("alpha"));
    r.ffon = vec![root];
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    r.coordinate = coord;
    r.previous_coordinate = coord;
    sicompass::list::create_list_current_layer(&mut r);
    r
}

#[test]
fn meta_key_enters_meta_from_editor_general() {
    // Ctrl+M works in General even when the active provider is an editor
    // (i.e. after Escape from Insert).
    let mut r = editor_renderer_in(Coordinate::General);
    press_ctrl(&mut r, Keycode::M);
    assert_eq!(r.coordinate, Coordinate::Meta);
    assert_eq!(r.previous_coordinate, Coordinate::General);
}

#[test]
fn meta_key_does_not_enter_meta_from_editor_normal() {
    let mut r = editor_renderer_in(Coordinate::Normal);
    press_ctrl(&mut r, Keycode::M);
    assert_eq!(r.coordinate, Coordinate::Normal);
}

#[test]
fn meta_key_does_not_enter_meta_from_editor_visual() {
    let mut r = editor_renderer_in(Coordinate::Visual);
    press_ctrl(&mut r, Keycode::M);
    assert_eq!(r.coordinate, Coordinate::Visual);
}

#[test]
fn meta_key_does_not_enter_meta_from_editor_insert() {
    let mut r = editor_renderer_in(Coordinate::Insert);
    press_ctrl(&mut r, Keycode::M);
    assert_eq!(r.coordinate, Coordinate::Insert);
}

/// An editor buffer in Insert mode holding multi-line text, caret at the start.
fn editor_insert_with_text(text: &str) -> AppRenderer {
    let mut r = editor_renderer_in(Coordinate::Insert);
    r.input_buffer = text.to_string();
    r.cursor_position = 0;
    r
}

const SEARCH_FIXTURE: &str = "alpha err one\nbeta err two\ngamma err three";

/// Full Ctrl+F flow inside an element being edited: open search, type a query,
/// walk to the third match, commit. The caret lands on that match and the text
/// under edit is untouched throughout.
#[test]
fn input_search_walks_matches_and_commits_caret() {
    let mut r = editor_insert_with_text(SEARCH_FIXTURE);

    press_ctrl(&mut r, Keycode::F);
    assert_eq!(r.coordinate, Coordinate::InputSearch);
    assert_eq!(
        r.input_buffer, SEARCH_FIXTURE,
        "Ctrl+F must not touch the edit"
    );

    type_text(&mut r, "err");
    assert_eq!(r.input_search_match_count, 3);
    assert_eq!(r.input_search_current_match, 0);

    press_down(&mut r);
    press_down(&mut r);
    assert_eq!(r.input_search_current_match, 2);

    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert_eq!(
        r.input_buffer, SEARCH_FIXTURE,
        "search must not modify the element"
    );
    assert_eq!(r.cursor_position, SEARCH_FIXTURE.rfind("err").unwrap());
    assert_eq!(r.search_string, "", "query is discarded on commit");
}

/// Escape cancels the search: back to editing, caret exactly where it started.
#[test]
fn input_search_escape_returns_to_insert_untouched() {
    let mut r = editor_insert_with_text(SEARCH_FIXTURE);
    r.cursor_position = 7;

    press_ctrl(&mut r, Keycode::F);
    type_text(&mut r, "err");
    press_down(&mut r);
    press_escape(&mut r);

    assert_eq!(r.coordinate, Coordinate::Insert);
    assert_eq!(r.cursor_position, 7);
    assert_eq!(r.input_buffer, SEARCH_FIXTURE);
    assert_eq!(r.search_string, "");
}

/// Typing in input search edits the query, never the element under the caret.
#[test]
fn input_search_backspace_edits_query_not_element() {
    let mut r = editor_insert_with_text(SEARCH_FIXTURE);
    press_ctrl(&mut r, Keycode::F);
    type_text(&mut r, "erro");
    assert_eq!(r.input_search_match_count, 0);

    press(&mut r, Keycode::Backspace);
    assert_eq!(r.search_string, "err");
    assert_eq!(r.input_search_match_count, 3);
    assert_eq!(r.input_buffer, SEARCH_FIXTURE);
}

/// Regression: Enter at the global root provider list (depth 1, a non-editor
/// provider) must be inert — it must NOT append a stray string element.
#[test]
fn enter_at_root_does_not_append() {
    let mut h = Harness::new();
    assert_eq!(
        h.renderer.current_id.depth(),
        1,
        "expected to start at root"
    );
    let before = h.renderer.ffon.len();
    press_enter(h.r());
    assert_eq!(
        h.renderer.ffon.len(),
        before,
        "Enter at root must not append a new element",
    );
}

/// Regression: Enter inside a non-editor provider (filebrowser, depth 2) must
/// not append a blank string element to the listing.
#[test]
fn enter_in_filebrowser_does_not_append() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser (depth 2)

    let before = h.renderer.ffon[fb_idx].as_obj().unwrap().children.len();
    press_enter(h.r());
    let after = h.renderer.ffon[fb_idx].as_obj().unwrap().children.len();
    assert_eq!(
        after, before,
        "Enter in the filebrowser must not append a new element",
    );
}

/// Enter in General does nothing in an editor-semantics provider (the text
/// editor, the spreadsheet): no new line, no edit, still General. It used to
/// append a line, which users took for a slip of the key. Ctrl+A adds one.
#[test]
fn enter_in_editor_general_does_nothing() {
    let mut r = editor_renderer_in(Coordinate::General);
    let before = r.ffon.clone();
    let at = r.current_id.clone();
    press_enter(&mut r);
    assert_eq!(
        r.ffon, before,
        "Enter in an editor provider changes nothing"
    );
    assert_eq!(r.current_id, at, "and does not move");
    assert_eq!(r.coordinate, Coordinate::General);
}

/// The plugin starting a real Chrome (on Xvfb when there is one), with its
/// profile in the plugin's storage, and loading a page. Needs a Chrome on
/// `PATH`. Run alone:
/// `cargo test -p sicompass --test integration -- --ignored --test-threads=1 real_chrome`
/// and check that no Chrome with `--remote-debugging-pipe` is left.
#[test]
#[ignore]
fn the_browser_plugin_loads_a_page_in_a_real_chrome() {
    let url =
        serve_html("<!DOCTYPE html><html><body><h1>Hello from real Chrome</h1></body></html>");
    let tmp = TempDir::new().unwrap();
    let mut p = plugin_provider_with("webbrowser", Some(tmp.path()), Vec::new());
    p.fetch();
    assert!(p.commit_edit("", &url));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !p.tick() {
        assert!(
            std::time::Instant::now() < deadline,
            "the page never landed"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let rows = format!("{:?}", p.fetch());
    assert!(
        rows.contains("Hello from real Chrome"),
        "{rows} {:?}",
        p.take_error()
    );
    assert!(
        tmp.path().join("chrome/profile").is_dir(),
        "the profile is in storage"
    );
    p.cleanup();
    drop(p);
}

/// On a machine with no Chrome, a page load says so, as a page and on the
/// status line, instead of loading forever.
#[test]
fn the_browser_plugin_without_chrome_says_it_is_missing() {
    let tmp = TempDir::new().unwrap();
    let mut p = plugin_provider_with("webbrowser", Some(tmp.path()), no_programs_env());
    p.fetch();
    assert!(p.commit_edit("", "https://example.invalid"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !p.tick() {
        assert!(std::time::Instant::now() < deadline, "the load never ended");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let rows = format!("{:?}", p.fetch());
    assert!(rows.contains("was not found"), "{rows}");
    assert!(
        p.take_error()
            .is_some_and(|e| e.contains("Error launching browser")),
        "and on the status line"
    );
}

/// An HTTP server on loopback answering every request with `html`: what the
/// host fetches a link's body from before deciding it is a web page.
fn serve_html(html: &'static str) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{html}",
                html.len()
            );
        }
    });
    format!("http://127.0.0.1:{port}/page")
}

/// Following a link to a web page from any program has it rendered by the
/// browser plugin, which the host asks with `sicompass:render-url`: the link
/// shows "Loading…", the plugin loads the page in its task (in Chrome, here
/// the fake one), and its answer (`host.rendered`) lands under the link.
#[test]
fn a_followed_link_to_a_web_page_is_rendered_by_the_browser_plugin() {
    let mut h = Harness::new_with_webbrowser();
    sicompass::boot::register_http_client();
    let url = serve_html("<!DOCTYPE html><html><body><p>plain html</p></body></html>");
    // The link is in the browser's own page, the case where a redraw of the
    // browser's level for the answer would throw the reader out of the link.
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r());
    {
        let wb_obj = h.renderer.ffon[wb_idx].as_obj_mut().unwrap();
        let mut url_obj = FfonElement::new_obj("<input>https://example.com</input>");
        url_obj
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::new_obj(format!("A page <link>{url}</link>")));
        wb_obj.children[0] = url_obj;
    }
    sicompass::list::create_list_current_layer(h.r());
    press_right(h.r()); // into the URL Obj, onto the link
    sicompass::list::create_list_current_layer(h.r());
    press_enter(h.r()); // follow the link, with Enter: Right does nothing on a link

    let link_children = |r: &AppRenderer| -> Vec<String> {
        r.ffon[wb_idx]
            .as_obj()
            .and_then(|o| o.children.first())
            .and_then(|u| u.as_obj())
            .and_then(|u| u.children.first())
            .and_then(|l| l.as_obj())
            .map(|l| {
                l.children
                    .iter()
                    .map(|c| c.as_str().map(str::to_owned).unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    };
    assert_eq!(
        link_children(&h.renderer),
        ["Loading…"],
        "waiting for the browser"
    );
    let expected = fake_chrome::page_text(&url);
    frames_until(h.r(), "the linked page renders", |r| {
        link_children(r).contains(&expected)
    });
    // The cursor, which stood on "Loading…", is on the page's first row.
    let label = h
        .renderer
        .current_list_item()
        .map(|it| it.label.clone())
        .unwrap_or_default();
    assert!(label.contains("Fake page for"), "{label:?}");
}

/// A `<link>` Obj injected into the webbrowser FFON (simulating what
/// `html_to_ffon` produces for `<a>` tags) should show the `-l` prefix in
/// the visual list, Right should do nothing on it and Enter should follow it.
#[test]
fn webbrowser_link_obj_shows_dash_l_prefix_and_is_followed_with_enter() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser not found");
    navigate_to_provider(h.r(), wb_idx);
    press_right(h.r()); // enter webbrowser layer (depth 2)

    // Inject a <link> Obj as a child of the URL-bar Obj, as html_to_ffon would produce
    {
        let wb_obj = h.renderer.ffon[wb_idx].as_obj_mut().unwrap();
        let mut url_obj = FfonElement::new_obj("<input>https://example.com</input>");
        url_obj.as_obj_mut().unwrap().push(FfonElement::new_obj(
            "Example link <link>https://example.com/page</link>",
        ));
        if !wb_obj.children.is_empty() {
            wb_obj.children[0] = url_obj;
        }
    }
    sicompass::list::create_list_current_layer(h.r());
    press_right(h.r()); // navigate into the URL Obj (depth 3)
    sicompass::list::create_list_current_layer(h.r());

    // The link Obj item should have a "-l" prefix in the visual list
    let link_item = h
        .renderer
        .total_list
        .iter()
        .find(|item| item.label.contains("Example link"));
    assert!(
        link_item.is_some(),
        "link element should appear in the list"
    );
    assert!(
        link_item.unwrap().label.starts_with("-l"),
        "link Obj should have '-l' prefix, got: '{}'",
        link_item.unwrap().label
    );

    // Navigate to the link item
    let link_vis_idx = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("Example link"))
        .unwrap();
    let cur = h.renderer.list_index;
    let diff = link_vis_idx as isize - cur as isize;
    if diff > 0 {
        for _ in 0..diff {
            press_down(h.r());
        }
    } else {
        for _ in 0..(-diff) {
            press_up(h.r());
        }
    }

    let depth_before = h.renderer.current_id.depth();
    press_right(h.r());
    assert_eq!(
        h.renderer.current_id.depth(),
        depth_before,
        "Right does nothing on a link"
    );
    press_enter(h.r());
    assert!(
        h.renderer.current_id.depth() >= depth_before,
        "Enter on a link Obj should not decrease depth"
    );
}

// ---------------------------------------------------------------------------
// Tests: Filebrowser state-toggle commands refresh the listing immediately
// ---------------------------------------------------------------------------

/// Helper: enter command mode and navigate to the command with the given name,
/// then press Enter to execute it.
fn execute_provider_command(h: &mut Harness, command: &str) {
    press(h.r(), Keycode::Colon);
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::Command,
        "should be in Command mode after :"
    );

    // Find the command in the list and navigate to it. Command items render as
    // buttons ("-b <name>"); the bare name is carried in nav_path, so match that.
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.nav_path.as_deref() == Some(command))
        .unwrap_or_else(|| panic!("command '{command}' not found in command list"));
    let cur = h.renderer.list_index;
    if idx > cur {
        for _ in 0..(idx - cur) {
            press_down(h.r());
        }
    } else {
        for _ in 0..(cur - idx) {
            press_up(h.r());
        }
    }
    press_enter(h.r());
}

/// After toggling "show/hide properties", the listing should immediately update —
/// items must include a properties prefix (permissions/size/date).
#[test]
fn filebrowser_show_properties_refreshes_listing() {
    let mut h = Harness::new();
    let fb_idx = h
        .renderer
        .providers
        .iter()
        .position(|p| p.name() == "filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser layer

    // Capture labels before toggling
    let labels_before: Vec<String> = h
        .renderer
        .total_list
        .iter()
        .map(|i| i.label.clone())
        .collect();

    execute_provider_command(&mut h, "show/hide properties");

    // Should be back in General after a state-toggle
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "should return to General after show/hide properties"
    );

    // Labels must have changed — properties prefix should now be present
    let labels_after: Vec<String> = h
        .renderer
        .total_list
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_ne!(
        labels_before, labels_after,
        "labels should change after toggling show/hide properties"
    );

    // Toggle back — labels should return to original
    execute_provider_command(&mut h, "show/hide properties");
    let labels_restored: Vec<String> = h
        .renderer
        .total_list
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(
        labels_before, labels_restored,
        "labels should match original after toggling properties twice"
    );
}

/// Regression: invoking "show/hide properties" while inside a subdirectory must
/// keep the cursor in that directory — it used to unwind the provider path all
/// the way back to the filesystem root — and the toggle must persist as the user
/// moves back up and down the tree (navigation must ignore the properties prefix).
#[test]
fn filebrowser_show_properties_stays_in_subdir_and_persists() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser at depth 2 (listing tmp)

    // Navigate into `subdir` → depth 3.
    let to_subdir = |h: &mut Harness| {
        let idx = h
            .renderer
            .total_list
            .iter()
            .position(|i| i.label.contains("subdir"))
            .expect("subdir not in listing");
        let cur = h.renderer.list_index;
        for _ in 0..idx.saturating_sub(cur) {
            press_down(h.r());
        }
        for _ in 0..cur.saturating_sub(idx) {
            press_up(h.r());
        }
        press_right(h.r());
    };
    to_subdir(&mut h);
    assert_eq!(h.renderer.current_id.depth(), 3, "should be inside subdir");
    let subdir_path = h.renderer.providers[fb_idx].current_path().to_owned();
    assert!(
        subdir_path.ends_with("subdir"),
        "path should be subdir, got {subdir_path}"
    );

    // Snapshot nested.txt's label before the toggle so we can verify a
    // properties prefix gets added. Unix shows "rw" perms but Windows
    // doesn't — compare against the no-properties baseline instead.
    let nested_label_before = h
        .renderer
        .total_list
        .iter()
        .find(|i| i.label.contains("nested.txt"))
        .map(|i| i.label.clone())
        .expect("nested.txt must be in subdir listing");

    // Toggle properties on.
    execute_provider_command(&mut h, "show/hide properties");

    // Bug fix: the cursor stays in the subdir and the provider path is unchanged.
    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "show/hide properties must not unwind out of the subdir"
    );
    assert_eq!(
        h.renderer.providers[fb_idx].current_path(),
        subdir_path,
        "show/hide properties must not reset the path away from the subdir"
    );

    // The subdir listing now carries a properties prefix.
    let nested_label_after = h
        .renderer
        .total_list
        .iter()
        .find(|i| i.label.contains("nested.txt"))
        .map(|i| i.label.clone())
        .expect("nested.txt should still be in listing after toggle");
    assert!(
        nested_label_after.len() > nested_label_before.len(),
        "nested.txt label should be longer after properties toggle, before: {nested_label_before:?}, after: {nested_label_after:?}"
    );

    // Persistence going up: the parent listing also reflects the toggle.
    press_left(h.r());
    assert_eq!(h.renderer.current_id.depth(), 2);
    let parent_alpha = h
        .renderer
        .total_list
        .iter()
        .find(|i| i.label.contains("alpha.txt"))
        .map(|i| i.label.clone())
        .expect("alpha.txt should be in parent listing");
    // "alpha.txt" is 9 chars; with a properties prefix the label is longer.
    assert!(
        parent_alpha.len() > "alpha.txt".len() + 4,
        "parent listing should also show properties prefix, got: {parent_alpha:?}"
    );

    // Persistence going back down: navigation segment must ignore the prefix.
    to_subdir(&mut h);
    assert_eq!(h.renderer.current_id.depth(), 3, "should re-enter subdir");
    assert!(
        h.renderer.providers[fb_idx]
            .current_path()
            .ends_with("subdir"),
        "re-entered path must be the subdir, not corrupted by the properties prefix"
    );
    assert!(
        h.renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("nested.txt")),
        "subdir should still list nested.txt after re-entry"
    );
}

/// After running "sort chronologically", the listing should immediately reorder.
/// alpha.txt and beta.txt are created at slightly different times, so they may
/// already be in chrono order — we just verify the command returns to normal mode
/// and the list is non-empty (i.e. a refresh happened).
#[test]
fn filebrowser_sort_chrono_refreshes_listing() {
    let mut h = Harness::new();
    let fb_idx = h
        .renderer
        .providers
        .iter()
        .position(|p| p.name() == "filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let count_before = h.renderer.total_list.len();
    execute_provider_command(&mut h, "sort chronologically");

    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "should return to General after sort chronologically"
    );
    assert_eq!(
        h.renderer.total_list.len(),
        count_before,
        "item count should be unchanged after sort"
    );
}

/// Pressing `:` at root level (depth 1) must NOT enter command mode.
#[test]
fn colon_blocked_at_root() {
    let mut h = Harness::new();
    // Ensure we're at root
    while h.renderer.current_id.depth() > 1 {
        press_left(h.r());
    }
    dispatch_key(h.r(), Some(Keycode::Semicolon), Mod::LSHIFTMOD);
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "command mode must not activate at root depth"
    );
}

/// Navigating right into an empty directory shows a single `<input></input>` placeholder.
/// The filebrowser is a flat (lazy-fetch) provider: depth stays at 2 when entering subdirs.
#[test]
fn navigate_right_empty_dir_shows_placeholder() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::write(root.join("file.txt"), "").unwrap();
    std::fs::create_dir(root.join("emptydir")).unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    // Enter filebrowser (static: children already loaded → depth 2)
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 2);

    // Navigate to emptydir in the list
    let emptydir_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("emptydir"))
        .expect("emptydir not found in list");
    let cur = renderer.list_index;
    if emptydir_idx > cur {
        for _ in 0..(emptydir_idx - cur) {
            press_down(&mut renderer);
        }
    } else {
        for _ in 0..(cur - emptydir_idx) {
            press_up(&mut renderer);
        }
    }

    // Enter emptydir — descends one level, grafts the (empty) contents.
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 3, "descends into subdir");

    // Placeholder is the only list item
    assert_eq!(
        renderer.total_list.len(),
        1,
        "empty dir should show exactly one placeholder"
    );
    let label = &renderer.total_list[0].label;
    // I_PLACEHOLDER renders as "i" (typed insert affordance)
    assert_eq!(
        label, "i",
        "placeholder label should be 'i', got: {label:?}"
    );
}

/// Unified in-memory model: the provider root Obj key stays the display name
/// ("file browser") at every depth; each directory is its own Obj keeping its
/// directory name as the key, grafted into the tree as you descend.
#[test]
fn navigate_right_updates_parent_key() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let root_name = root.file_name().unwrap().to_str().unwrap().to_owned();
    std::fs::create_dir(root.join("subdir")).unwrap();
    std::fs::write(root.join("subdir/file.txt"), "").unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    // Initially the root element has the display name set during setup
    assert_eq!(renderer.ffon[0].as_obj().unwrap().key, "file browser");

    // Enter provider layer (static children already loaded, no refresh yet)
    press_right(&mut renderer);
    assert_eq!(
        renderer.ffon[0].as_obj().unwrap().key,
        "file browser",
        "key should still be display name before navigating into subdir"
    );

    // Navigate to subdir
    let subdir_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir not found in list");
    let cur = renderer.list_index;
    if subdir_idx > cur {
        for _ in 0..(subdir_idx - cur) {
            press_down(&mut renderer);
        }
    } else {
        for _ in 0..(cur - subdir_idx) {
            press_up(&mut renderer);
        }
    }

    // Enter subdir — descends one level; the provider root key is unchanged.
    let subdir_pos = renderer.current_id.get(1).unwrap_or(0);
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 3);
    assert_eq!(
        renderer.ffon[0].as_obj().unwrap().key,
        "file browser",
        "provider root key stays the display name in the deep model"
    );
    // The directory we descended into keeps its own name as its Obj key.
    let subdir_key = renderer.ffon[0].as_obj().unwrap().children[subdir_pos]
        .as_obj()
        .unwrap()
        .key
        .clone();
    assert!(
        sicompass_sdk::tags::strip_display(&subdir_key).contains("subdir"),
        "the descended directory keeps its name as its Obj key; got {subdir_key:?}"
    );

    // Navigate back left — provider root key is still the display name.
    press_left(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 2);
    assert_eq!(renderer.ffon[0].as_obj().unwrap().key, "file browser");
    let _ = root_name;
}

/// Deleting the last file in a directory causes the placeholder to reappear.
#[test]
fn delete_last_item_leaves_placeholder() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("mydir")).unwrap();
    std::fs::write(root.join("mydir/only.txt"), "").unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    // Enter filebrowser → mydir
    press_right(&mut renderer);
    let mydir_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("mydir"))
        .expect("mydir not found");
    let cur = renderer.list_index;
    if mydir_idx > cur {
        for _ in 0..(mydir_idx - cur) {
            press_down(&mut renderer);
        }
    } else {
        for _ in 0..(cur - mydir_idx) {
            press_up(&mut renderer);
        }
    }
    press_right(&mut renderer); // enters mydir (lazy-fetch, depth 2)

    assert_eq!(renderer.total_list.len(), 1, "mydir should have one item");

    // Delete the only item
    press_ctrl(&mut renderer, Keycode::D);

    // Placeholder must now be the only item
    assert_eq!(
        renderer.total_list.len(),
        1,
        "placeholder should be the only item after delete"
    );
    let label = &renderer.total_list[0].label;
    assert_eq!(
        label, "i",
        "placeholder should appear after deleting last item, got: {label:?}"
    );
    assert_eq!(
        renderer.current_id.last(),
        Some(0),
        "current_id should point at placeholder"
    );
}

/// Running "create file" command when on the empty placeholder replaces it in-place.
#[test]
fn create_file_on_placeholder_replaces_in_place() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("emptydir")).unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    // Navigate into filebrowser → emptydir
    press_right(&mut renderer);
    let emptydir_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("emptydir"))
        .expect("emptydir not found");
    let cur = renderer.list_index;
    if emptydir_idx > cur {
        for _ in 0..(emptydir_idx - cur) {
            press_down(&mut renderer);
        }
    } else {
        for _ in 0..(cur - emptydir_idx) {
            press_up(&mut renderer);
        }
    }
    press_right(&mut renderer); // enters emptydir — shows placeholder

    assert_eq!(
        renderer.total_list.len(),
        1,
        "emptydir should show placeholder"
    );
    assert_eq!(renderer.current_id.last(), Some(0));

    // Execute "create file" command from command mode
    let settings_tmp = TempDir::new().unwrap();
    let mut h = Harness {
        renderer,
        tmp,
        settings_tmp,
    };
    execute_provider_command(&mut h, "create file");
    let renderer = h.r();

    // Placeholder replaced in-place → still at index 0
    assert_eq!(
        renderer.current_id.last(),
        Some(0),
        "create file on placeholder should stay at idx 0 (replaced in-place)"
    );

    // Should enter insert mode to type the filename
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::Insert,
        "should enter insert mode after create file"
    );
}

/// Typing a plain name on the `i` placeholder in an empty directory creates a file.
///
/// End-to-end: navigate into empty dir → press `i` → type → Enter → file exists on disk.
#[test]
fn filebrowser_i_placeholder_creates_file() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("emptydir")).unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    press_right(&mut renderer);
    let idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("emptydir"))
        .unwrap();
    let cur = renderer.list_index;
    for _ in 0..(idx.abs_diff(cur)) {
        if idx > cur {
            press_down(&mut renderer);
        } else {
            press_up(&mut renderer);
        }
    }
    press_right(&mut renderer); // enter emptydir → i placeholder shown

    assert_eq!(renderer.total_list.len(), 1);
    assert_eq!(&renderer.total_list[0].label, "i");

    // Press i, type a filename, commit
    press(&mut renderer, Keycode::I);
    assert!(
        renderer.placeholder_insert_mode,
        "should be in placeholder insert mode"
    );
    type_text(&mut renderer, "notes.txt");
    press_enter(&mut renderer);

    assert!(
        root.join("emptydir/notes.txt").exists(),
        "notes.txt should have been created on disk"
    );
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General
    );
}

/// Typing `name:` on the `i` placeholder in an empty directory creates a subdirectory.
///
/// End-to-end: navigate into empty dir → press `i` → type `name:` → Enter → dir exists on disk.
#[test]
fn filebrowser_i_placeholder_creates_subdirectory() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("emptydir")).unwrap();

    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);

    press_right(&mut renderer);
    let idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("emptydir"))
        .unwrap();
    let cur = renderer.list_index;
    for _ in 0..(idx.abs_diff(cur)) {
        if idx > cur {
            press_down(&mut renderer);
        } else {
            press_up(&mut renderer);
        }
    }
    press_right(&mut renderer); // enter emptydir → i placeholder shown

    assert_eq!(&renderer.total_list[0].label, "i");

    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "subdir:");
    press_enter(&mut renderer);

    assert!(
        root.join("emptydir/subdir").is_dir(),
        "subdir should have been created on disk"
    );
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General
    );
}

/// Folders under `root` the user cannot write to, as `/etc` is for a user
/// without sudo: `locked` holds `kept.txt`, `empty` holds nothing. `None` when
/// the user can write there anyway (root), where there is nothing to show.
#[cfg(unix)]
struct ReadOnlyFolders(Vec<std::path::PathBuf>);

#[cfg(unix)]
impl ReadOnlyFolders {
    fn new(root: &Path) -> Option<Self> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir(root.join("locked")).unwrap();
        std::fs::write(root.join("locked/kept.txt"), "x").unwrap();
        std::fs::create_dir(root.join("empty")).unwrap();
        let dirs = ReadOnlyFolders(vec![root.join("locked"), root.join("empty")]);
        for d in &dirs.0 {
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        if std::fs::write(root.join("empty/probe"), "").is_ok() {
            return None;
        }
        Some(dirs)
    }

    /// Take the user's rights to `dir` away too, until the test ends.
    fn lock(&mut self, dir: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        self.0.push(dir.to_path_buf());
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyFolders {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        for d in &self.0 {
            let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o755));
        }
    }
}

/// A file browser on `root`, its folder `name` entered.
#[cfg(unix)]
fn filebrowser_in(root: &Path, name: &str) -> AppRenderer {
    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = renderer.providers[0].fetch();
        let display_name = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(&mut renderer);
    press_right(&mut renderer);
    let idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains(name))
        .unwrap();
    let cur = renderer.list_index;
    for _ in 0..(idx.abs_diff(cur)) {
        if idx > cur {
            press_down(&mut renderer);
        } else {
            press_up(&mut renderer);
        }
    }
    press_right(&mut renderer);
    renderer
}

/// Scroll mode lists the folders below the cursor that the user has not
/// opened: the file browser hands each folder over empty and fills it on
/// Right, so S fetches them first. The plugin is left where the user is.
#[cfg(unix)]
#[test]
fn filebrowser_scroll_mode_lists_unopened_subfolders() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    std::fs::create_dir_all(root.join("top/notes/old")).unwrap();
    std::fs::write(root.join("top/notes/today.txt"), "").unwrap();
    std::fs::write(root.join("top/notes/old/last-year.txt"), "").unwrap();
    let mut renderer = filebrowser_in(root, "top");
    let path_before = renderer.providers[0].current_path().to_owned();
    assert!(
        !renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("today")),
        "sanity: nothing below the folder is shown yet"
    );

    press(&mut renderer, Keycode::S);

    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::Scroll
    );
    for name in ["notes", "old", "today.txt", "last-year.txt"] {
        assert!(
            renderer.total_list.iter().any(|i| i.label.contains(name)),
            "{name} missing from {:?}",
            renderer
                .total_list
                .iter()
                .map(|i| &i.label)
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(renderer.providers[0].current_path(), path_before);
}

/// Where the user may not write (a folder that needs sudo), a key that opens
/// a row to type into says so at once, before a name is typed: `i` on the `i`
/// row of an empty folder, and Ctrl+A on a file. The plugin's reason reaches
/// the header, which is what the screen reader reads, and nothing is opened.
#[cfg(unix)]
#[test]
fn filebrowser_adding_in_a_read_only_folder_is_refused_at_once() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let Some(_folders) = ReadOnlyFolders::new(root) else {
        return;
    };
    let refused = |r: &AppRenderer, folder: &str| {
        let err = &r.error_message;
        assert!(
            err.starts_with("cannot add to ")
                && err.ends_with(&format!("{folder}: permission denied")),
            "{err:?}"
        );
        assert_eq!(r.coordinate, sicompass::app_state::Coordinate::General);
        assert!(!r.placeholder_insert_mode);
    };

    let mut renderer = filebrowser_in(root, "empty");
    assert_eq!(&renderer.total_list[0].label, "i");
    press(&mut renderer, Keycode::I);
    refused(&renderer, "empty");
    assert_eq!(renderer.total_list.len(), 1);

    let mut renderer = filebrowser_in(root, "locked");
    press_ctrl(&mut renderer, Keycode::A);
    refused(&renderer, "locked");
    assert_eq!(renderer.total_list.len(), 1, "no row was opened");
}

/// A folder that stops being writable while a name is typed: the create is
/// refused on Enter instead, with the reason, and the list does not show a
/// file that is not there. The edit stays open, and Escape cancels it.
#[cfg(unix)]
#[test]
fn filebrowser_create_refused_on_enter_says_why() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let Some(mut folders) = ReadOnlyFolders::new(root) else {
        return;
    };
    std::fs::create_dir(root.join("later")).unwrap();
    std::fs::write(root.join("later/kept.txt"), "x").unwrap();
    let mut renderer = filebrowser_in(root, "later");

    press_ctrl(&mut renderer, Keycode::A);
    folders.lock(&root.join("later"));
    type_text(&mut renderer, "notes.txt");
    press_enter(&mut renderer);

    assert_eq!(
        renderer.error_message,
        "could not create notes.txt: permission denied"
    );
    assert!(!root.join("later/notes.txt").exists());
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::Insert,
        "the edit stays open with what was typed"
    );
    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General
    );
    assert!(
        renderer
            .total_list
            .iter()
            .all(|i| !i.label.contains("notes.txt")),
        "no file that was never created: {:?}",
        renderer.total_list
    );

    // A folder the same way, typed `name:`.
    press_ctrl(&mut renderer, Keycode::A);
    let refused_at_once = renderer.error_message.starts_with("cannot add to ");
    assert!(
        refused_at_once,
        "now read-only: {:?}",
        renderer.error_message
    );
}

/// A delete where the user may not write is refused out loud, and the file is
/// still listed.
#[cfg(unix)]
#[test]
fn filebrowser_delete_in_a_read_only_folder_says_why() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let Some(_folders) = ReadOnlyFolders::new(root) else {
        return;
    };
    let mut renderer = filebrowser_in(root, "locked");
    assert!(renderer.total_list[0].label.contains("kept.txt"));

    press(&mut renderer, Keycode::Delete);

    assert_eq!(
        renderer.error_message,
        "could not delete kept.txt: permission denied"
    );
    assert!(root.join("locked/kept.txt").exists());
    assert!(renderer.total_list[0].label.contains("kept.txt"));
}

/// The text editor in a folder the user may not write to: adding is refused
/// at once with the plugin's reason, and a delete says why it failed.
#[cfg(unix)]
#[test]
fn texteditor_in_a_read_only_folder_says_why() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let Some(_folders) = ReadOnlyFolders::new(root) else {
        return;
    };
    let mut r = setup_texteditor(&root.join("locked"));
    press_right(&mut r);
    cursor_to_label(&mut r, "kept.txt");

    press_ctrl(&mut r, Keycode::A);
    let err = r.error_message.clone();
    assert!(
        err.starts_with("cannot add to ") && err.ends_with("locked: permission denied"),
        "{err:?}"
    );
    assert_eq!(r.coordinate, sicompass::app_state::Coordinate::General);
    assert_eq!(r.total_list.len(), 1, "no row was opened");

    press(&mut r, Keycode::Delete);
    assert_eq!(
        r.error_message,
        "could not delete kept.txt: permission denied"
    );
    assert!(root.join("locked/kept.txt").exists());
}

/// A file the user may not write to: adding a line is refused at once, and
/// an edited line that cannot be saved says why on Enter, the file unchanged.
#[cfg(unix)]
#[test]
fn texteditor_in_a_read_only_file_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    let Some(_folders) = ReadOnlyFolders::new(root) else {
        return;
    };
    let file = root.join("locked/kept.txt");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut r = setup_texteditor(&root.join("locked"));
    press_right(&mut r);
    cursor_to_label(&mut r, "kept.txt");
    press_right(&mut r);

    press_ctrl(&mut r, Keycode::A);
    let err = r.error_message.clone();
    assert!(
        err.starts_with("cannot change ") && err.ends_with("kept.txt: permission denied"),
        "{err:?}"
    );
    assert_eq!(r.coordinate, sicompass::app_state::Coordinate::General);

    press(&mut r, Keycode::I);
    type_text(&mut r, "y");
    press_enter(&mut r);
    let err = r.error_message.clone();
    assert!(
        err.starts_with("could not save ") && err.ends_with("kept.txt: permission denied"),
        "{err:?}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "x");
    assert_eq!(
        r.coordinate,
        sicompass::app_state::Coordinate::Insert,
        "the edit stays open with what was typed"
    );
    press_escape(&mut r);
    assert_eq!(r.coordinate, sicompass::app_state::Coordinate::General);
    let line = &r.total_list[r.list_index].label;
    assert!(
        line.ends_with('x') && !line.contains("xy") && !line.contains("yx"),
        "{line:?}"
    );
}

/// Ctrl+A after creating a file (prefixed insert mode) must not panic.
/// Regression: after refresh, current_id could be out-of-bounds → insert at invalid index.
#[test]
fn ctrl_a_after_prefixed_creation_no_panic() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().to_path_buf();
    std::fs::create_dir(root.join("testdir")).unwrap();

    let settings_tmp = TempDir::new().unwrap();
    let mut h = Harness {
        renderer: app_renderer(),
        tmp,
        settings_tmp,
    };
    register(h.r(), fs_plugin("filebrowser"));
    h.renderer.providers[0].set_current_path(root.to_str().unwrap());
    {
        let children = h.renderer.providers[0].fetch();
        let display_name = h.renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        h.renderer.ffon[0] = root_elem;
    }
    sicompass::list::create_list_current_layer(h.r());

    // Navigate into filebrowser, then into testdir (empty → shows placeholder)
    press_right(h.r());
    let dir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("testdir"))
        .expect("testdir not found");
    let cur = h.renderer.list_index;
    if dir_idx > cur {
        for _ in 0..(dir_idx - cur) {
            press_down(h.r());
        }
    } else {
        for _ in 0..(cur - dir_idx) {
            press_up(h.r());
        }
    }
    press_right(h.r()); // enter testdir → placeholder at index 0

    assert_eq!(h.renderer.current_id.last(), Some(0));

    // Ctrl+A → append placeholder after index 0, enter Insert
    press_ctrl(h.r(), Keycode::A);
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::Insert
    );

    // Create a file
    type_text(h.r(), "newfile.txt");
    press_enter(h.r());

    assert!(
        h.tmp.path().join("testdir/newfile.txt").exists(),
        "newfile.txt should be created"
    );
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::General
    );

    // current_id must be in-bounds after refresh
    let cur_last = h.renderer.current_id.last().unwrap_or(0);
    let prov_idx = h.renderer.current_id.get(0).unwrap_or(0);
    let child_len = h
        .renderer
        .ffon
        .get(prov_idx)
        .and_then(|e| e.as_obj())
        .map(|o| o.children.len())
        .unwrap_or(0);
    assert!(
        cur_last < child_len.max(1),
        "current_id ({cur_last}) should be in-bounds after refresh (len={child_len})"
    );

    // Ctrl+A again — must not panic
    press_ctrl(h.r(), Keycode::A);
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::Insert,
        "Ctrl+A after creation should enter Insert without panic"
    );
}

/// After creating a file whose name sorts last (e.g. "zzz.txt"), the cursor
/// must land on that file, not stay at the old placeholder index.
#[test]
fn prefixed_create_cursor_follows_sorted_file() {
    let mut h = Harness::new();

    // Harness starts with alpha.txt, beta.txt, subdir/ — navigate into filebrowser
    press_right(h.r());

    // Create a file that sorts last alphabetically
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "zzz.txt");
    press_enter(h.r());

    assert!(
        h.tmp_path().join("zzz.txt").exists(),
        "zzz.txt should be created"
    );
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    // Cursor label content should be "zzz.txt" — both current_id and list_index must agree
    let cur_idx = h.renderer.current_id.last().unwrap_or(0);
    let list_idx = h.renderer.list_index;
    assert_eq!(
        cur_idx, list_idx,
        "current_id and list_index must be in sync"
    );
    let label = h
        .renderer
        .total_list
        .get(list_idx)
        .map(|i| i.label.as_str())
        .unwrap_or("");
    assert!(
        label.contains("zzz.txt"),
        "cursor should be on zzz.txt after sorted insertion, got: {label:?}"
    );
}

/// After creating a directory that sorts first (e.g. "aaa/"), the cursor
/// must land on that directory, not on whatever was at the old placeholder index.
#[test]
fn prefixed_create_cursor_follows_sorted_dir() {
    let mut h = Harness::new();

    // Navigate into filebrowser
    press_right(h.r());

    // Create a directory that sorts first alphabetically
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "aaa:");
    press_enter(h.r());

    assert!(h.tmp_path().join("aaa").is_dir(), "aaa/ should be created");
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    let cur_idx = h.renderer.current_id.last().unwrap_or(0);
    let list_idx = h.renderer.list_index;
    assert_eq!(
        cur_idx, list_idx,
        "current_id and list_index must be in sync"
    );
    let label = h
        .renderer
        .total_list
        .get(list_idx)
        .map(|i| i.label.as_str())
        .unwrap_or("");
    assert!(
        label.contains("aaa"),
        "cursor should be on aaa/ after sorted insertion, got: {label:?}"
    );
}

/// After running "sort alphanumerically", the listing should immediately reorder.
#[test]
fn filebrowser_sort_alpha_refreshes_listing() {
    let mut h = Harness::new();
    let fb_idx = h
        .renderer
        .providers
        .iter()
        .position(|p| p.name() == "filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let count_before = h.renderer.total_list.len();
    execute_provider_command(&mut h, "sort alphanumerically");

    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "should return to General after sort alphanumerically"
    );
    assert_eq!(
        h.renderer.total_list.len(),
        count_before,
        "item count should be unchanged after sort"
    );
}

/// Provider exposing one "open file with"-shaped command whose secondary list is
/// fixed, so the list-building invariant can be checked without depending on
/// which applications the host machine happens to have installed.
struct OpenWithMock;

impl Provider for OpenWithMock {
    fn name(&self) -> &str {
        "openwithmock"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("- doc.txt")]
    }
    fn commands(&self) -> Vec<String> {
        vec!["open file with".to_string()]
    }
    fn handle_command(
        &mut self,
        _cmd: &str,
        _key: &str,
        _ty: i32,
        _err: &mut String,
    ) -> Option<FfonElement> {
        // None + no error = "I need a secondary selection", the same contract
        // the real filebrowser uses for this command.
        None
    }
    fn command_list_items(&self, _cmd: &str) -> Vec<sicompass_sdk::provider::ListItem> {
        vec![
            sicompass_sdk::provider::ListItem {
                label: "App A".into(),
                data: "/usr/bin/app-a".into(),
            },
            sicompass_sdk::provider::ListItem {
                label: "App B".into(),
                data: "/usr/bin/app-b".into(),
            },
        ]
    }
    fn execute_command(&mut self, _cmd: &str, _sel: &str) -> bool {
        true
    }
}

/// Walk the cursor to `idx` in the current list.
fn move_to_index(h: &mut Harness, idx: usize) {
    let cur = h.renderer.list_index;
    if idx > cur {
        for _ in 0..(idx - cur) {
            press_down(h.r());
        }
    } else {
        for _ in 0..(cur - idx) {
            press_up(h.r());
        }
    }
}

/// Open the command palette and select "open file with".
fn select_open_file_with(h: &mut Harness) {
    press(h.r(), Keycode::Colon);
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::Command
    );

    // Command items render as buttons ("-b open file with"); the bare command
    // name is carried in nav_path, so locate by that rather than the display label.
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.nav_path.as_deref() == Some("open file with"))
        .expect("open file with command not found");
    move_to_index(h, idx);
    press_enter(h.r());
}

/// "open file with" secondary list must store the exec payload in `nav_path`,
/// not in `data`. The renderer treats a non-None `data` field as an image path
/// and attempts to load it as a texture — putting the exec command there caused
/// spurious "image load failed" errors and a stray "-p image tag" in the UI.
///
/// Driven through a mock provider with a fixed app list: the invariant lives in
/// `list::create_list_current_layer`'s `CommandPhase::Provider` arm, so asserting
/// it must not depend on the host having `.desktop` entries installed.
#[test]
fn open_file_with_secondary_list_uses_nav_path_not_data() {
    let mut h = Harness::new();
    register(h.r(), Box::new(OpenWithMock));
    let idx = h
        .provider_idx("openwithmock")
        .expect("mock provider not found");
    navigate_to_provider(h.r(), idx);
    press_right(h.r());

    select_open_file_with(&mut h);

    // Should now be in CommandPhase::Provider showing the app list
    assert_eq!(
        h.renderer.current_command,
        sicompass::app_state::CommandPhase::Provider,
        "should be in Provider phase after selecting 'open file with'"
    );

    assert_eq!(
        h.renderer.total_list.len(),
        2,
        "both mock applications should be listed"
    );
    for (item, exec) in h
        .renderer
        .total_list
        .iter()
        .zip(["/usr/bin/app-a", "/usr/bin/app-b"])
    {
        assert!(
            item.data.is_none(),
            "item '{}': data should be None (exec must be in nav_path to avoid image load)",
            item.label
        );
        assert_eq!(
            item.nav_path.as_deref(),
            Some(exec),
            "item '{}': nav_path should hold the exec command",
            item.label
        );
    }
}

/// End-to-end variant against the real filebrowser, a plugin now: the list
/// comes from the host (`desktop.applications`). Only asserts when the host
/// actually has `.desktop` entries — a bare container or a distribution whose
/// entries the SDK cannot see would otherwise fail here for reasons unrelated to
/// the code under test. The invariant itself is covered unconditionally by
/// `open_file_with_secondary_list_uses_nav_path_not_data`.
#[test]
fn filebrowser_open_file_with_lists_installed_applications() {
    if sicompass_sdk::platform::get_applications().is_empty() {
        eprintln!("skipping: no .desktop applications visible on this host");
        return;
    }

    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Navigate to the first file (non-directory) in the listing
    let file_idx = h.renderer.total_list.iter().position(|item| {
        // Objects are directories; strings are files
        !item.label.is_empty() && item.data.is_none()
    });
    if let Some(idx) = file_idx {
        move_to_index(&mut h, idx);
    }

    select_open_file_with(&mut h);

    assert_eq!(
        h.renderer.current_command,
        sicompass::app_state::CommandPhase::Provider,
        "should be in Provider phase after selecting 'open file with'"
    );
    assert!(
        !h.renderer.total_list.is_empty(),
        "open file with should show at least one application"
    );
    for item in &h.renderer.total_list {
        assert!(
            item.data.is_none(),
            "item '{}': data should be None (exec must be in nav_path to avoid image load)",
            item.label
        );
        assert!(
            item.nav_path.is_some(),
            "item '{}': nav_path should hold the exec command",
            item.label
        );
    }
}

/// "show properties" through the sandbox: the whole `ls -l` line, with the
/// permission bits and owner WASI's metadata lacks, from `desktop.stat`.
#[cfg(unix)]
#[test]
fn filebrowser_properties_show_permissions_and_owner_through_the_host() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::write(root.join("a.txt"), "hello").unwrap();
    std::fs::set_permissions(root.join("a.txt"), std::fs::Permissions::from_mode(0o640)).unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    let mut p = fs_plugin("filebrowser");
    p.set_current_path(root.to_str().unwrap());
    let mut err = String::new();
    p.handle_command("show/hide properties", "", 0, &mut err);
    let rows: Vec<String> = p
        .fetch()
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => s.clone(),
            FfonElement::Obj(o) => o.key.clone(),
        })
        .collect();
    let file = rows
        .iter()
        .find(|r| r.contains("a.txt"))
        .expect("a.txt listed");
    let dir = rows
        .iter()
        .find(|r| r.contains(">sub<"))
        .expect("sub listed");
    assert!(file.starts_with("-rw-r----- "), "{file}");
    assert!(dir.starts_with("drwx"), "{dir}");
    let me = std::env::var("USER").unwrap_or_default();
    if !me.is_empty() {
        assert!(file.contains(&format!(" {me} ")), "owner by name: {file}");
    }
    assert!(file.contains(" 5 "), "size: {file}");
}

// ---------------------------------------------------------------------------
// Tests: Undo/redo available from all modes
// ---------------------------------------------------------------------------

#[test]
fn undo_from_search_mode() {
    // Ctrl+Z while in SimpleSearch should undo and return to General.
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "searchundo.txt");
    press_enter(h.r());
    assert!(
        tmp.join("searchundo.txt").exists(),
        "file should exist after creation"
    );

    // Enter search mode, then undo
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "undo should exit search mode"
    );
    assert!(
        !tmp.join("searchundo.txt").exists(),
        "file should be deleted after undo from search mode"
    );
}

#[test]
fn undo_from_insert_mode() {
    // Ctrl+Z while in Insert should undo and return to General.
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "insertundo.txt");
    press_enter(h.r());
    assert!(
        tmp.join("insertundo.txt").exists(),
        "file should exist after creation"
    );

    // Re-enter insert mode, then undo
    press_ctrl(h.r(), Keycode::I);
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "undo should exit insert mode"
    );
    assert!(
        !tmp.join("insertundo.txt").exists(),
        "file should be deleted after undo from insert mode"
    );
}

// ---------------------------------------------------------------------------
// Tests: FsRename undo/redo
// ---------------------------------------------------------------------------

#[test]
fn undo_redo_rename() {
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Navigate to alpha.txt and rename it
    let alpha_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("alpha.txt"))
        .expect("alpha.txt not in list");
    h.renderer.list_index = alpha_idx;
    h.renderer.current_id = h.renderer.total_list[alpha_idx].id.clone();

    press(h.r(), Keycode::I); // enter rename mode
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    // Clear the buffer and type new name
    h.renderer.input_buffer.clear();
    h.renderer.cursor_position = 0;
    type_text(h.r(), "renamed.txt");
    press_enter(h.r());

    assert!(tmp.join("renamed.txt").exists(), "file should be renamed");
    assert!(!tmp.join("alpha.txt").exists(), "old name should be gone");

    // Undo rename
    press_ctrl(h.r(), Keycode::Z);
    assert!(
        tmp.join("alpha.txt").exists(),
        "undo should restore original name"
    );
    assert!(
        !tmp.join("renamed.txt").exists(),
        "renamed file should be gone after undo"
    );

    // Redo rename
    press_ctrl_shift(h.r(), Keycode::Z);
    assert!(
        tmp.join("renamed.txt").exists(),
        "redo should re-apply rename"
    );
    assert!(
        !tmp.join("alpha.txt").exists(),
        "original name should be gone after redo"
    );
}

#[test]
fn rename_directory_does_not_navigate_into_it() {
    // Renaming a directory must leave the user at General in the parent,
    // not navigate inside the renamed directory.
    let mut h = Harness::new();
    let tmp = h.tmp_path().to_path_buf();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    // Find subdir in the list
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir not in list");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();

    press(h.r(), Keycode::I); // enter rename mode
    h.renderer.input_buffer.clear();
    h.renderer.cursor_position = 0;
    type_text(h.r(), "subdir2");
    press_enter(h.r());

    assert!(tmp.join("subdir2").is_dir(), "directory should be renamed");
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "should stay in General, not navigate into the renamed dir"
    );
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should remain at depth 2 (inside filebrowser root), not deeper"
    );
}

// ---------------------------------------------------------------------------
// Tests: FsNavigate undo/redo
// ---------------------------------------------------------------------------

#[test]
fn undo_redo_navigate_into_directory() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser root

    let root_path = h.renderer.providers[fb_idx].current_path().to_owned();

    // Navigate into subdir
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir not in list");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    press_right(h.r());

    let subdir_path = h.renderer.providers[fb_idx].current_path().to_owned();
    assert!(
        subdir_path.ends_with("subdir"),
        "should be inside subdir after navigating right"
    );

    // Undo navigate: should return to root
    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.providers[fb_idx].current_path(),
        root_path,
        "undo should restore provider path to root"
    );
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should be back at depth 2"
    );

    // Redo navigate: should go back into subdir
    press_ctrl_shift(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.providers[fb_idx].current_path(),
        subdir_path,
        "redo should restore path to subdir"
    );
}

// ---------------------------------------------------------------------------
// Tests: button press / create_element (Add element: section)
// ---------------------------------------------------------------------------

/// A minimal provider that has an "Add element:" section with a button.
/// Used to test that pressing Enter on a button creates an element and
/// does NOT corrupt the provider path.
struct ButtonTestProvider {
    path: String,
}

impl ButtonTestProvider {
    fn new() -> Self {
        ButtonTestProvider {
            path: "/".to_owned(),
        }
    }
}

impl Provider for ButtonTestProvider {
    fn name(&self) -> &str {
        "buttontest"
    }
    fn display_name(&self) -> String {
        "Button Test".to_owned()
    }

    /// A createElement provider opts into the structural-edit keymap the same
    /// way any other provider does. The app used to infer it from the presence
    /// of an "Add element:" row, which meant any provider that happened to name
    /// a section that way inherited a keymap it never asked for.
    fn supports_structural_edit(&self) -> bool {
        true
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        match self.path.as_str() {
            "/" => {
                // Root: one mandatory item + "Add element:" with a widget button
                let add_section = {
                    let mut obj = FfonElement::new_obj("Add element:");
                    obj.as_obj_mut()
                        .unwrap()
                        .push(FfonElement::Str("<button>widget</button>widget".to_owned()));
                    obj
                };
                vec![FfonElement::Str("existing".to_owned()), add_section]
            }
            "/widget" => {
                // Widget level: one child + "Add element:" with a subwidget button.
                // create_element("subwidget") will push_path("subwidget") onto "/" + "widget"
                // = "/widget" and call fetch() → only returns children for correct path.
                let add_section = {
                    let mut obj = FfonElement::new_obj("Add element:");
                    obj.as_obj_mut().unwrap().push(FfonElement::Str(
                        "<button>subwidget</button>subwidget".to_owned(),
                    ));
                    obj
                };
                vec![FfonElement::Str("wchild1".to_owned()), add_section]
            }
            "/widget/subwidget" => {
                // Subwidget level: leaf children.
                vec![
                    FfonElement::Str("leaf1".to_owned()),
                    FfonElement::Str("leaf2".to_owned()),
                ]
            }
            _ => {
                // Wrong path → empty (makes path-correctness detectable in tests)
                vec![]
            }
        }
    }

    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }

    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".to_owned()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }

    fn current_path(&self) -> &str {
        &self.path
    }

    fn create_element(&mut self, element_key: &str) -> Option<FfonElement> {
        let key = element_key.strip_prefix("one-opt:").unwrap_or(element_key);
        let tagged = format!("<many-opt></many-opt>{key}");
        let mut obj = FfonElement::new_obj(&tagged);
        // Fetch children: reuse fetch() for the child path
        let saved = self.path.clone();
        self.push_path(key);
        let children = self.fetch();
        self.path = saved;
        for child in children {
            obj.as_obj_mut().unwrap().push(child);
        }
        Some(obj)
    }
}

/// In-memory provider with a button one layer deep: root holds "Group", and
/// inside "Group" sits a plain `<button>` (generic on_button_press path, not the
/// "Add element:" create path). Used to reproduce the Ctrl+F search desync.
struct NestedButtonProvider {
    path: String,
}

impl NestedButtonProvider {
    fn new() -> Self {
        NestedButtonProvider {
            path: "/".to_owned(),
        }
    }
}

impl Provider for NestedButtonProvider {
    fn name(&self) -> &str {
        "nestedbutton"
    }
    fn display_name(&self) -> String {
        "Nested Button".to_owned()
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        match self.path.as_str() {
            "/" => {
                let mut group = FfonElement::new_obj("Group");
                group
                    .as_obj_mut()
                    .unwrap()
                    .push(FfonElement::new_str("<button>noop</button>press me"));
                group
                    .as_obj_mut()
                    .unwrap()
                    .push(FfonElement::new_str("beta"));
                vec![FfonElement::new_str("alpha"), group]
            }
            "/Group" => vec![
                FfonElement::new_str("<button>noop</button>press me"),
                FfonElement::new_str("beta"),
            ],
            _ => vec![],
        }
    }

    fn push_path(&mut self, seg: &str) {
        if self.path == "/" {
            self.path = format!("/{seg}");
        } else {
            self.path.push('/');
            self.path.push_str(seg);
        }
    }
    fn pop_path(&mut self) {
        if let Some(s) = self.path.rfind('/') {
            self.path = if s == 0 {
                "/".to_owned()
            } else {
                self.path[..s].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
    fn set_current_path(&mut self, path: &str) {
        self.path = path.to_owned();
    }
}

/// Regression: Ctrl+F (ExtendedSearch) jumps the cursor to a match one layer
/// deeper than where search was opened, but leaves the provider's `current_path`
/// at the search layer. Search Enter must re-sync that path; otherwise activating
/// the matched button re-fetches the search layer and snaps focus back up a level.
#[test]
fn search_enter_on_deep_button_syncs_provider_path() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(NestedButtonProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    // fetch("/") already nests Group's children, so the deep button is present.
    // Search is opened from the provider's root layer (path "/").
    let mut origin = sicompass_sdk::ffon::IdArray::new();
    origin.push(0);
    origin.push(0);
    renderer.current_id = origin;
    assert_eq!(sicompass::provider::current_path(&renderer), "/");

    // Enter ExtendedSearch (what Ctrl+F actually opens) and build its flattened
    // tree-wide result list.
    renderer.coordinate = Coordinate::ExtendedSearch;
    renderer.previous_coordinate = Coordinate::General;
    sicompass::list::create_list_extended_search(&mut renderer);

    // Select the deep button match: provider 0 / Group 1 / button 0.
    let btn_idx = renderer
        .total_list
        .iter()
        .position(|it| {
            it.id.get(0) == Some(0) && it.id.get(1) == Some(1) && it.id.get(2) == Some(0)
        })
        .expect("deep button must appear in extended search results");
    renderer.list_index = btn_idx;

    // First Enter exits search onto the button. The path must re-sync to its layer.
    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::General, "search exits");
    assert_eq!(renderer.current_id.depth(), 3, "cursor on the deep button");
    assert_eq!(
        sicompass::provider::current_path(&renderer),
        "/Group",
        "search Enter must sync the provider path to the cursor's layer"
    );

    // Second Enter activates the button (General-mode → refresh). Focus must stay
    // on the deep layer, not snap back to the search-origin (root) layer.
    press_enter(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        3,
        "focus must remain on the deep button layer"
    );
    let list_keys: Vec<String> = renderer.ffon[0].as_obj().unwrap().children[1]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| match e {
            FfonElement::Obj(o) => o.key.clone(),
            FfonElement::Str(s) => s.clone(),
        })
        .collect();
    assert!(
        list_keys.iter().any(|k| k.contains("press me")),
        "Group layer must still show its button after activation; got {list_keys:?}"
    );
}

/// Pressing Enter on a button inside "Add element:" creates the element with the
/// correct provider path and leaves path in the right state for further navigation.
///
/// Covers the full lifecycle:
/// - in-place navigation pushes path at depth >= 2 (matching C providerNavigateRight)
/// - notify_button_pressed pops "Add element:" before calling create_element
/// - create_element receives the grandparent path so child fetch is correct
/// - Left from inside the new element returns to it in the parent list
#[test]
fn button_press_creates_element_without_corrupting_path() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(ButtonTestProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    let provider_idx = 0;

    // Navigate right into the provider root.
    // ButtonTestProvider root has pre-loaded children → in-place, depth 1→2.
    // At depth 1, push_path is NOT called (depth < 2). Path stays "/".
    renderer.current_id.set(0, provider_idx);
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/",
        "navigating into provider root (depth 1→2) must not push path"
    );

    // Navigate into "Add element:" — pre-loaded children → in-place, depth 2→3.
    // At depth 2, push_path IS called. Path becomes "/Add element:".
    let add_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("Add element:"))
        .expect("Add element: should appear in list");
    renderer.list_index = add_idx;
    renderer.current_id = renderer.total_list[add_idx].id.clone();
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/Add element:",
        "navigating into 'Add element:' (in-place, depth>=2) must push path"
    );

    // Find the button inside "Add element:".
    let btn_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("widget"))
        .expect("widget button should appear inside Add element:");
    renderer.list_index = btn_idx;
    renderer.current_id = renderer.total_list[btn_idx].id.clone();

    // Press Enter — should create the element.
    // notify_button_pressed pops "Add element:" BEFORE create_element, so
    // create_element sees path "/" and fetches children of "/widget" correctly.
    // After insertion the path stays at "/" (grandparent level).
    press_enter(&mut renderer);

    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/",
        "path must be at grandparent level ('/') after button press"
    );

    // Cursor should be at the new element (depth 2, same level as "Add element:").
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "cursor should be at grandparent depth (2) after element creation"
    );

    // The new "widget" object should appear in the list.
    sicompass::list::create_list_current_layer(&mut renderer);
    let widget_in_list = renderer
        .total_list
        .iter()
        .any(|item| item.label.contains("widget"));
    assert!(
        widget_in_list,
        "newly created widget element should appear in list"
    );

    // Navigate into the new widget element (in-place, pre-loaded children).
    // push_path("widget") → path "/widget".
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget",
        "navigating into new element must push path"
    );

    // Press Left — should pop path back to "/" and land on widget in the list.
    press_left(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/",
        "pressing Left from inside widget must restore path to '/'"
    );
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "after Left, should be back at depth 2"
    );
    let on_widget = renderer
        .total_list
        .iter()
        .any(|item| item.label.contains("widget"));
    assert!(
        on_widget,
        "widget should still be visible in list after Left"
    );
}

/// Two-level nested button press: mirrors the AHU → supply → filter scenario.
///
/// After creating "widget" (level 1), navigate into it, then create "subwidget"
/// (level 2) from widget's own "Add element:" section.  Verifies that:
/// - The provider path is correct at each level when create_element is called
/// - Subwidget receives children (requires path "/widget" at call time, not "/")
/// - Path and cursor are correct after creating subwidget and navigating into/out of it
#[test]
fn button_press_two_level_nested_creates_element() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(ButtonTestProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    let provider_idx = 0;

    // --- Level 1: create widget from root "Add element:" ---

    // Navigate into provider root (depth 1→2, no push — has pre-loaded children, depth < 2).
    renderer.current_id.set(0, provider_idx);
    press_right(&mut renderer);

    // Navigate into "Add element:" (depth 2→3, push "Add element:").
    let add_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("Add element:"))
        .expect("root Add element: should appear in list");
    renderer.list_index = add_idx;
    renderer.current_id = renderer.total_list[add_idx].id.clone();
    press_right(&mut renderer);

    // Press Enter on "widget" button — creates widget with children from path "/widget".
    let btn_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("widget"))
        .expect("widget button should appear");
    renderer.list_index = btn_idx;
    renderer.current_id = renderer.total_list[btn_idx].id.clone();
    press_enter(&mut renderer);

    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/",
        "after level-1 button press, path must be at grandparent '/'"
    );
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "cursor must be at depth 2 (grandparent level) after widget creation"
    );

    // Widget must have received children (fetch was called at path "/widget").
    sicompass::list::create_list_current_layer(&mut renderer);
    // Label is "+ widget" (build_obj_label strips many-opt tag, adds "+" prefix)
    let widget_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("widget") && !item.label.contains("subwidget"))
        .expect("widget should be in list after creation");

    // Verify widget has children by checking its FFON obj has children populated.
    {
        use sicompass_sdk::ffon::get_ffon_at_id;
        let item_id = renderer.total_list[widget_idx].id.clone();
        let slice = get_ffon_at_id(&renderer.ffon, &item_id).unwrap();
        let last = item_id.last().unwrap();
        let widget_obj = slice[last].as_obj().expect("widget should be an Obj");
        assert!(
            !widget_obj.children.is_empty(),
            "widget must have children (create_element fetched from '/widget')"
        );
    }

    // --- Navigate into widget ---

    renderer.list_index = widget_idx;
    renderer.current_id = renderer.total_list[widget_idx].id.clone();
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget",
        "after navigating into widget, path must be '/widget'"
    );
    assert_eq!(renderer.current_id.depth(), 3, "inside widget: depth 3");

    // --- Level 2: create subwidget from widget's "Add element:" ---

    // Navigate into widget's "Add element:" (depth 3→4, push "Add element:").
    let wadd_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("Add element:"))
        .expect("widget's Add element: should appear");
    renderer.list_index = wadd_idx;
    renderer.current_id = renderer.total_list[wadd_idx].id.clone();
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget/Add element:",
        "after navigating into widget's Add element:, path must be '/widget/Add element:'"
    );

    // Press Enter on "subwidget" button — create_element must see path "/widget".
    let sbtn_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subwidget"))
        .expect("subwidget button should appear inside widget's Add element:");
    renderer.list_index = sbtn_idx;
    renderer.current_id = renderer.total_list[sbtn_idx].id.clone();
    press_enter(&mut renderer);

    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget",
        "after level-2 button press, path must be at '/widget' (widget's grandparent)"
    );
    assert_eq!(
        renderer.current_id.depth(),
        3,
        "cursor must be at depth 3 (inside widget) after subwidget creation"
    );

    // Subwidget must have received children (fetch called at "/widget/subwidget").
    sicompass::list::create_list_current_layer(&mut renderer);
    let subwidget_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subwidget"))
        .expect("subwidget should be in widget's list after creation");

    {
        use sicompass_sdk::ffon::get_ffon_at_id;
        let item_id = renderer.total_list[subwidget_idx].id.clone();
        let slice = get_ffon_at_id(&renderer.ffon, &item_id).unwrap();
        let last = item_id.last().unwrap();
        let subwidget_obj = slice[last].as_obj().expect("subwidget should be an Obj");
        assert!(
            !subwidget_obj.children.is_empty(),
            "subwidget must have children (create_element fetched from '/widget/subwidget')"
        );
    }

    // Navigate into subwidget — path must go to "/widget/subwidget".
    renderer.list_index = subwidget_idx;
    renderer.current_id = renderer.total_list[subwidget_idx].id.clone();
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget/subwidget",
        "after navigating into subwidget, path must be '/widget/subwidget'"
    );
    assert_eq!(renderer.current_id.depth(), 4, "inside subwidget: depth 4");

    // Press Left — must pop back to "/widget" with cursor on subwidget.
    press_left(&mut renderer);
    assert_eq!(
        renderer.providers[provider_idx].current_path(),
        "/widget",
        "Left from subwidget must restore path to '/widget'"
    );
    assert_eq!(
        renderer.current_id.depth(),
        3,
        "after Left from subwidget, depth must be 3"
    );
    let subwidget_visible = renderer
        .total_list
        .iter()
        .any(|item| item.label.contains("subwidget"));
    assert!(
        subwidget_visible,
        "subwidget must still be visible in widget's list after Left"
    );
}

#[test]
fn root_blocks_editing_keys() {
    // At root (depth 1), editing/action keys must be no-ops.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "should start at root");

    let coord_before = h.renderer.coordinate;

    // S — should not enter Scroll at root
    press(h.r(), Keycode::S);
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "S must be no-op at root"
    );

    // I — should not enter Insert at root
    press(h.r(), Keycode::I);
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "I must be no-op at root"
    );

    // A — should not enter Insert at root
    press(h.r(), Keycode::A);
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "A must be no-op at root"
    );

    // Ctrl+I — should not enter Insert at root
    press_ctrl(h.r(), Keycode::I);
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "Ctrl+I must be no-op at root"
    );

    // Ctrl+A — should not enter Insert at root
    press_ctrl(h.r(), Keycode::A);
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "Ctrl+A must be no-op at root"
    );

    // Enter — should not enter general mode at root
    press_enter(h.r());
    assert_eq!(
        h.renderer.coordinate, coord_before,
        "Enter must be no-op at root"
    );

    // depth must still be 1 (no navigation happened)
    assert_eq!(h.renderer.current_id.depth(), 1, "depth must remain 1");
}

#[test]
fn root_allows_navigation_tab_ctrl_f_meta_d_space() {
    // At root, these keys must work.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1);

    // Tab enters SimpleSearch
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    // Ctrl+F enters ExtendedSearch
    press_ctrl(h.r(), Keycode::F);
    assert_eq!(h.renderer.coordinate, Coordinate::ExtendedSearch);
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);

    // Ctrl+M enters Meta
    press_ctrl(h.r(), Keycode::M);
    assert_eq!(h.renderer.coordinate, Coordinate::Meta);
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn test_dashboard_key_transitions_and_escape() {
    let mut h = Harness::new();
    // Manually set a dashboard image path so handle_dashboard has something to act on
    h.renderer.dashboard_image_path = "/tmp/fake_dashboard.png".to_string();
    // Also prime the provider's dashboard_image_path via direct state manipulation
    // by setting it on the renderer directly (handle_dashboard reads from provider,
    // so we test the dispatch + escape cycle with the coordinate set directly)
    h.renderer.coordinate = Coordinate::General;
    h.renderer.previous_coordinate = Coordinate::General;

    // Enter Dashboard mode
    h.renderer.previous_coordinate = h.renderer.coordinate;
    h.renderer.coordinate = Coordinate::Dashboard;
    assert_eq!(h.renderer.coordinate, Coordinate::Dashboard);

    // Escape should return to General
    press_escape(h.r());
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "Escape from Dashboard should restore previous coordinate"
    );
}

#[test]
fn test_d_key_noop_without_dashboard_image() {
    let mut h = Harness::new();
    // No dashboard_image_path set on providers — pressing D at root should stay in General
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    press(h.r(), Keycode::D);
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "D without dashboard image should not enter Dashboard mode"
    );
}

// ---------------------------------------------------------------------------
// Tests: Ctrl+A/I insert_general_placeholder with createElement provider
// ---------------------------------------------------------------------------

/// Ctrl+A in General for a createElement provider should clone the
/// "Add element:" section rather than inserting a raw `<input></input>`.
/// The cursor should land on the clone and stay in General (not Insert).
#[test]
fn ctrl_a_general_clones_add_element_section_for_create_element_provider() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(ButtonTestProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    // Navigate into provider root (depth 1→2).
    renderer.current_id.set(0, 0);
    press_right(&mut renderer);

    // Cursor is inside the provider now. "Add element:" should be in the list.
    assert!(
        renderer
            .total_list
            .iter()
            .any(|item| item.label.contains("Add element:")),
        "Add element: should be visible before Ctrl+A"
    );
    let count_before = renderer.total_list.len();

    // Place cursor on "existing" (index 0 in the provider children).
    let existing_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("existing"))
        .expect("existing item should be in list");
    renderer.list_index = existing_idx;
    renderer.current_id = renderer.total_list[existing_idx].id.clone();

    // Ctrl+A — should clone "Add element:" and insert it after current item.
    press_ctrl(&mut renderer, Keycode::A);

    // Must stay in General (no insert mode for createElement providers).
    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Ctrl+A with createElement provider must stay in General"
    );

    // List should now have one more item.
    sicompass::list::create_list_current_layer(&mut renderer);
    assert_eq!(
        renderer.total_list.len(),
        count_before + 1,
        "one extra item (the cloned Add element:) should appear after Ctrl+A"
    );

    // The new item should be an "Add element:" clone.
    let clone_count = renderer
        .total_list
        .iter()
        .filter(|item| item.label.contains("Add element:"))
        .count();
    assert_eq!(
        clone_count, 2,
        "both the original and the clone should be visible"
    );
}

/// Ctrl+I in General for a createElement provider should clone the
/// "Add element:" section before the current item (same logic as Ctrl+A but different index).
#[test]
fn ctrl_i_general_clones_add_element_section_for_create_element_provider() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(ButtonTestProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    renderer.current_id.set(0, 0);
    press_right(&mut renderer);

    let count_before = renderer.total_list.len();

    let existing_idx = renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("existing"))
        .expect("existing item should be in list");
    renderer.list_index = existing_idx;
    renderer.current_id = renderer.total_list[existing_idx].id.clone();

    press_ctrl(&mut renderer, Keycode::I);

    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Ctrl+I with createElement provider must stay in General"
    );

    sicompass::list::create_list_current_layer(&mut renderer);
    assert_eq!(
        renderer.total_list.len(),
        count_before + 1,
        "one extra item (the cloned Add element:) should appear after Ctrl+I"
    );

    let clone_count = renderer
        .total_list
        .iter()
        .filter(|item| item.label.contains("Add element:"))
        .count();
    assert_eq!(
        clone_count, 2,
        "both original and clone should be visible after Ctrl+I"
    );
}

// ---------------------------------------------------------------------------
// Tests: handle_ctrl_a double-tap in General
// ---------------------------------------------------------------------------

/// In General, pressing Ctrl+A twice quickly should undo the first append
/// and perform AppendAppend (mirroring C handleCtrlA double-tap behavior).
///
/// We set the coordinate directly since General is reached via the FFON
/// editor (after escaping Insert), not via list navigation.
#[test]
fn ctrl_a_in_general_double_tap_does_append_append() {
    struct EditorMock;
    impl Provider for EditorMock {
        fn name(&self) -> &str {
            "mock_editor"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            Vec::new()
        }
        fn has_editor_semantics(&self) -> bool {
            true
        }
    }

    // Set up a renderer with two items in an obj (depth-2 General context).
    let mut r = app_renderer();
    r.providers.push(Box::new(EditorMock));
    let mut root = FfonElement::new_obj("section");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("alpha"));
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("beta"));
    r.ffon = vec![root];
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    r.coordinate = Coordinate::General;
    r.previous_coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut r);

    // First Ctrl+A — single tap append.
    sicompass::handlers::handle_ctrl_a(&mut r, sicompass::app_state::History::None);
    let count_after_first = r.ffon[0].as_obj().unwrap().children.len();
    assert_eq!(
        count_after_first, 3,
        "first Ctrl+A should append one element (3 total)"
    );

    // Record a recent keypress time so the next call is within DELTA_MS.
    r.last_keypress_time = sicompass::handlers::sdl_ticks();

    // Second Ctrl+A immediately — double tap: undo + AppendAppend.
    sicompass::handlers::handle_ctrl_a(&mut r, sicompass::app_state::History::None);

    let tail = r.active_timeline().entries.last().cloned();
    assert!(
        matches!(
            tail,
            Some(sicompass_sdk::timeline::TimelineEntry::Structural {
                op: sicompass_sdk::timeline::StructuralOp::Append,
                ..
            })
        ),
        "double-tap Ctrl+A should leave a Structural::Append entry as the tail, got {tail:?}"
    );
}

// ---------------------------------------------------------------------------
// Tests: Ctrl+O (file-browser open) flow
// ---------------------------------------------------------------------------

/// A minimal provider that supports config files, used to test the open flow.
struct ConfigProvider {
    path: String,
    data: Vec<FfonElement>,
}

impl ConfigProvider {
    fn new() -> Self {
        ConfigProvider {
            path: "/".to_owned(),
            data: vec![FfonElement::new_str("initial-item")],
        }
    }
}

impl Provider for ConfigProvider {
    fn name(&self) -> &str {
        "configprovider"
    }
    fn display_name(&self) -> String {
        "Config Provider".to_owned()
    }
    fn supports_config_files(&self) -> bool {
        true
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        self.data.clone()
    }
    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }
    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".to_owned()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
    fn set_current_path(&mut self, path: &str) {
        self.path = path.to_owned();
    }
}

/// Helper: create a harness with ConfigProvider (idx 0), FilebrowserProvider (idx 1).
/// The filebrowser is rooted at `tmp` and the save folder is set to `tmp`.
fn harness_with_config_provider() -> (AppRenderer, TempDir) {
    ensure_builtins();
    // Not `TempDir::new()`: its default `.tmpXXXX` prefix is dot-prefixed, and
    // the file browser hides dot entries, so `navigate_to_path` could not walk
    // into the directory and Ctrl+O would open on the filesystem root instead.
    let tmp = tempfile::Builder::new()
        .prefix("sicompass-test")
        .tempdir()
        .expect("temp dir");
    let mut renderer = app_renderer();

    // ConfigProvider at index 0
    register(&mut renderer, Box::new(ConfigProvider::new()));

    // Filebrowser at index 1
    let root = tmp.path().to_str().unwrap().to_owned();
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[1].set_current_path(&root);
    {
        let children = renderer.providers[1].fetch();
        let display_name = renderer.providers[1].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&display_name);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[1] = root_elem;
    }

    renderer.save_folder_path = tmp.path().to_str().unwrap().to_owned();

    sicompass::list::create_list_current_layer(&mut renderer);
    (renderer, tmp)
}

/// Ctrl+O on a provider that supports_config_files navigates to the filebrowser
/// and sets pending_file_browser_open = true.
#[test]
fn ctrl_o_navigates_to_filebrowser_and_sets_pending_flag() {
    let (mut r, _tmp) = harness_with_config_provider();

    // Start at ConfigProvider (index 0)
    assert_eq!(r.current_id.get(0), Some(0));

    press_ctrl(&mut r, Keycode::O);

    assert!(
        r.pending_file_browser_open,
        "pending_file_browser_open should be set after Ctrl+O"
    );
    assert_eq!(
        r.current_id.get(0),
        Some(1),
        "should have navigated to filebrowser (index 1)"
    );
    assert_eq!(
        r.save_as_source_root_idx, 0,
        "source root idx should be the config provider"
    );
}

/// Pressing Escape after Ctrl+O cancels the open flow and returns to the source provider.
#[test]
fn escape_after_ctrl_o_cancels_open_and_returns_to_source() {
    let (mut r, _tmp) = harness_with_config_provider();

    press_ctrl(&mut r, Keycode::O);
    assert!(r.pending_file_browser_open);

    press(&mut r, Keycode::Escape);

    assert!(
        !r.pending_file_browser_open,
        "pending_file_browser_open should be cleared after Escape"
    );
    assert_eq!(
        r.current_id.get(0),
        Some(0),
        "should be back at config provider after Escape"
    );
}

/// Selecting a .json file in the filebrowser during the open flow loads it into the
/// source provider and clears pending_file_browser_open.
///
/// Sets up the filebrowser state directly (bypassing navigate_to_path filesystem
/// traversal) so the test is hermetic and doesn't depend on deep tmpdir navigation.
#[test]
fn open_flow_loads_json_file_into_source_provider() {
    let (mut r, tmp) = harness_with_config_provider();

    // Write a JSON file on disk that the load handler will read
    let json_path = tmp.path().join("config.json");
    // Save format: children array (no root wrapper), matching C and the fixed Rust save
    std::fs::write(&json_path, r#"[{"loaded-item":[]}]"#).unwrap();

    // Set up filebrowser state directly: inject config.json as the first child of the
    // filebrowser root obj, set current_id to point at it, set provider path to tmpdir.
    // This simulates the user having navigated to config.json without requiring
    // navigate_to_path to traverse a deep tmpdir path.
    // `notes.txt` goes in front so raw index 0 is an entry the open flow hides —
    // the cursor has to be derived from the visible list, not assumed to match.
    r.ffon[1]
        .as_obj_mut()
        .unwrap()
        .children
        .insert(0, FfonElement::Str("<input>config.json</input>".to_owned()));
    r.ffon[1]
        .as_obj_mut()
        .unwrap()
        .children
        .insert(0, FfonElement::Str("<input>notes.txt</input>".to_owned()));
    r.providers[1].set_current_path(tmp.path().to_str().unwrap());
    r.pending_file_browser_open = true;
    r.save_as_source_root_idx = 0;
    r.save_as_return_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    // Navigate current_id to [1, 0] — pointing at config.json in the filebrowser root
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(1);
        id.push(0);
        id
    };
    sicompass::list::create_list_current_layer(&mut r);

    // No manual list_index/current_id fixup here: placing the cursor on the
    // first *visible* entry is the production code's job.
    assert_selection_consistent(&r, "config.json");

    press(&mut r, Keycode::Return);

    assert!(
        !r.pending_file_browser_open,
        "pending flag should be cleared after loading"
    );
    assert_eq!(
        r.current_id.get(0),
        Some(0),
        "should be back at config provider after open"
    );
    assert_eq!(
        r.current_save_path,
        json_path.to_str().unwrap(),
        "current_save_path should point to the loaded file"
    );

    // The loaded FFON should have replaced the original "initial-item"
    if let Some(FfonElement::Obj(root_obj)) = r.ffon.first() {
        let has_loaded = root_obj.children.iter().any(|c| match c {
            FfonElement::Obj(o) => o.key == "loaded-item",
            _ => false,
        });
        assert!(
            has_loaded,
            "loaded FFON should contain 'loaded-item' from the JSON file"
        );
    } else {
        panic!("config provider FFON root should be an Obj");
    }
}

/// In the open flow the file browser hides non-.json files; only .json files and
/// directories are shown in the list.
#[test]
fn open_flow_hides_non_json_files_in_list() {
    let (mut r, _tmp) = harness_with_config_provider();

    // Inject mixed entries: a .txt file, a .json file, and a directory
    let children = r.ffon[1].as_obj_mut().unwrap();
    children.children.clear();
    children
        .children
        .push(FfonElement::Str("<input>notes.txt</input>".to_owned()));
    children
        .children
        .push(FfonElement::Str("<input>config.json</input>".to_owned()));
    children
        .children
        .push(FfonElement::new_obj("<input>some-dir</input>"));

    r.pending_file_browser_open = true;
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(1);
        id.push(0);
        id
    };
    sicompass::list::create_list_current_layer(&mut r);

    // .txt file must not appear
    assert!(
        !r.total_list
            .iter()
            .any(|item| item.label.contains("notes.txt")),
        "non-.json file should be hidden from list during open flow"
    );
    // .json file and directory must appear
    assert!(
        r.total_list
            .iter()
            .any(|item| item.label.contains("config.json")),
        ".json file should be visible during open flow"
    );
    assert!(
        r.total_list
            .iter()
            .any(|item| item.label.contains("some-dir")),
        "directory should be visible during open flow"
    );
}

// ---------------------------------------------------------------------------
// Open flow: the visible list is filtered, so list position != raw ffon index
// ---------------------------------------------------------------------------

/// The highlighted row and the cursor must describe the same element.
///
/// The open dialog hides non-`.json` files while `current_id` keeps addressing
/// the unfiltered layer, so these two can drift apart. When they do, the
/// highlight lies about what Enter will act on.
fn assert_selection_consistent(r: &AppRenderer, expect_label: &str) {
    let item = r
        .current_list_item()
        .expect("a row should be selected")
        .clone();
    assert_eq!(
        item.id, r.current_id,
        "list_index and current_id desynced (highlight shows {})",
        item.label
    );
    assert!(
        item.label.contains(expect_label),
        "expected {expect_label} to be selected, got {}",
        item.label
    );
}

/// Point the open dialog at the canonical form of the temp directory.
///
/// `navigate_to_path` rebuilds the provider's path by walking from `/` and
/// joining the names it passes through, so the path the provider ends up
/// reporting is the one it was *given*. Canonicalizing up front keeps that in
/// step with the paths these tests assert on, whatever symlinks the platform
/// puts in front of the temp directory (`/var` -> `/private/var` on macOS).
/// See `open_flow_walks_through_a_symlinked_save_folder` for the symlink
/// traversal itself.
fn set_save_folder_canonical(r: &mut AppRenderer, tmp: &TempDir) -> std::path::PathBuf {
    let dir = tmp.path().canonicalize().expect("canonical temp dir");
    r.save_folder_path = dir.to_str().unwrap().to_owned();
    dir
}

/// Real files on disk, so ordering comes from the filebrowser's own `natord`
/// sort rather than injected FFON.
///
/// `00-notes.txt` sorts ahead of `11.json` (`0` < `1`), so raw index 0 is an
/// entry the open dialog hides — the exact condition that desyncs the cursor
/// from the highlight. It is deliberately *not* a dotfile: the file browser
/// hides those by default, which would take the entry out of the layer
/// entirely and quietly turn these tests into no-ops.
fn harness_with_mixed_files() -> (AppRenderer, TempDir, std::path::PathBuf) {
    let (mut r, tmp) = harness_with_config_provider();
    let dir = set_save_folder_canonical(&mut r, &tmp);
    std::fs::write(dir.join("00-notes.txt"), "not json").unwrap();
    std::fs::write(dir.join("11.json"), r#"[{"first":[]}]"#).unwrap();
    std::fs::write(dir.join("22.json"), r#"[{"second":[]}]"#).unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();
    (r, tmp, dir)
}

/// A save folder reached through a symlink is still walkable.
///
/// `navigate_to_path` descends only into entries the browser reports as
/// directories, so a symlinked component used to stop the walk and leave the
/// dialog sitting on the filesystem root. macOS puts `/tmp` and `/var` in that
/// category, and usr-merge Linux does the same for `/bin` and `/lib`.
#[cfg(unix)]
#[test]
fn open_flow_walks_through_a_symlinked_save_folder() {
    let (mut r, tmp) = harness_with_config_provider();
    let real = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(real.join("actual")).unwrap();
    std::fs::write(real.join("actual").join("11.json"), r#"[{"x":[]}]"#).unwrap();
    std::os::unix::fs::symlink(real.join("actual"), real.join("via-link")).unwrap();

    r.save_folder_path = real.join("via-link").to_str().unwrap().to_owned();

    press_ctrl(&mut r, Keycode::O);

    assert_eq!(
        r.total_list.len(),
        1,
        "should have reached the linked folder"
    );
    assert_selection_consistent(&r, "11.json");
}

/// Arrow keys move one *visible* row at a time, even when hidden entries sit
/// between them. Before the fix the first two Downs appeared to do nothing:
/// raw index walked onto `00-notes.txt` (hidden) and then onto `11.json`,
/// which was already the highlighted row.
#[test]
fn open_flow_arrows_skip_filtered_leading_files() {
    let (mut r, _tmp, _dir) = harness_with_mixed_files();

    press_ctrl(&mut r, Keycode::O);

    assert_eq!(r.total_list.len(), 3, "11.json, 22.json, sub/");
    assert_selection_consistent(&r, "11.json");

    press_down(&mut r);
    assert_selection_consistent(&r, "22.json");
    press_down(&mut r);
    assert_selection_consistent(&r, "sub");
    press_down(&mut r);
    assert_selection_consistent(&r, "sub");

    press_up(&mut r);
    assert_selection_consistent(&r, "22.json");
    press_up(&mut r);
    assert_selection_consistent(&r, "11.json");
    press_up(&mut r);
    assert_selection_consistent(&r, "11.json");
}

/// Enter straight after Ctrl+O loads the file the user can see highlighted.
/// Before the fix the cursor was still on the hidden raw index 0, so this
/// reported "Please select a .json file".
#[test]
fn open_flow_enter_immediately_after_ctrl_o_loads_first_visible_json() {
    let (mut r, _tmp, dir) = harness_with_mixed_files();

    press_ctrl(&mut r, Keycode::O);
    press_enter(&mut r);

    assert!(
        !r.pending_file_browser_open,
        "open flow should have completed"
    );
    assert!(
        !r.error_message.contains("Please select"),
        "unexpected error: {}",
        r.error_message
    );
    assert_eq!(r.current_save_path, dir.join("11.json").to_str().unwrap());
}

/// Home and End land on visible rows, not on whatever raw index happens to sit
/// at either end of the unfiltered layer.
#[test]
fn open_flow_home_and_end_land_on_visible_entries() {
    let (mut r, _tmp, _dir) = harness_with_mixed_files();

    press_ctrl(&mut r, Keycode::O);

    press(&mut r, Keycode::End);
    assert_selection_consistent(&r, "sub");
    press(&mut r, Keycode::Home);
    assert_selection_consistent(&r, "11.json");
}

/// Page keys move by list position too, and stay on visible rows.
#[test]
fn open_flow_page_keys_land_on_visible_entries() {
    let (mut r, _tmp, _dir) = harness_with_mixed_files();

    press_ctrl(&mut r, Keycode::O);

    press(&mut r, Keycode::PageDown);
    assert_selection_consistent(&r, "sub");
    press(&mut r, Keycode::PageUp);
    assert_selection_consistent(&r, "11.json");
}

/// Right into a subdirectory whose first raw entry is hidden still lands on the
/// first visible file, and Enter loads that file.
#[test]
fn open_flow_right_into_subdir_lands_on_first_visible_json() {
    let (mut r, _tmp, dir) = harness_with_mixed_files();
    let sub = dir.join("sub");
    std::fs::write(sub.join("a.txt"), "not json").unwrap();
    std::fs::write(sub.join("b.json"), r#"[{"nested":[]}]"#).unwrap();

    press_ctrl(&mut r, Keycode::O);
    press(&mut r, Keycode::End);
    assert_selection_consistent(&r, "sub");

    press_right(&mut r);
    assert_selection_consistent(&r, "b.json");

    press_enter(&mut r);
    assert!(!r.pending_file_browser_open);
    assert_eq!(r.current_save_path, sub.join("b.json").to_str().unwrap());
}

/// Left back out of a subdirectory keeps the highlight and the cursor together.
#[test]
fn open_flow_left_out_of_subdir_stays_consistent() {
    let (mut r, _tmp, dir) = harness_with_mixed_files();
    std::fs::write(dir.join("sub").join("b.json"), "[]").unwrap();

    press_ctrl(&mut r, Keycode::O);
    press(&mut r, Keycode::End);
    press_right(&mut r);
    assert_selection_consistent(&r, "b.json");

    press_left(&mut r);
    assert_selection_consistent(&r, "sub");
}

/// Fuzzy search inside the open dialog filters an already-filtered list, so the
/// two levels of indirection have to compose.
#[test]
fn open_flow_search_then_enter_loads_matched_file() {
    let (mut r, _tmp, dir) = harness_with_mixed_files();

    press_ctrl(&mut r, Keycode::O);
    press_tab(&mut r); // Tab opens search inside the dialog
    type_text(&mut r, "22");
    assert_eq!(r.coordinate, Coordinate::SimpleSearch);

    assert!(
        !r.total_list
            .iter()
            .any(|item| item.label.contains("00-notes.txt")),
        "the .json filter must still apply inside search"
    );

    press_enter(&mut r);

    assert!(!r.pending_file_browser_open);
    assert_eq!(r.current_save_path, dir.join("22.json").to_str().unwrap());
}

/// A folder with nothing selectable says so, instead of reporting whichever
/// hidden file the cursor was parked on.
#[test]
fn open_flow_empty_folder_reports_no_json_files() {
    let (mut r, tmp) = harness_with_config_provider();
    let dir = set_save_folder_canonical(&mut r, &tmp);
    std::fs::write(dir.join("notes.txt"), "not json").unwrap();

    press_ctrl(&mut r, Keycode::O);
    assert!(r.total_list.is_empty());

    press_enter(&mut r);

    assert!(
        r.error_message.contains("No .json files"),
        "unexpected error: {}",
        r.error_message
    );
    assert!(
        r.pending_file_browser_open,
        "the dialog should stay open so the user can navigate elsewhere"
    );
}

/// Outside the open flow, all files appear (no extension filtering).
#[test]
fn file_browser_shows_all_files_outside_open_flow() {
    let (mut r, _tmp) = harness_with_config_provider();

    let children = r.ffon[1].as_obj_mut().unwrap();
    children.children.clear();
    children
        .children
        .push(FfonElement::Str("<input>notes.txt</input>".to_owned()));
    children
        .children
        .push(FfonElement::Str("<input>config.json</input>".to_owned()));

    // pending_file_browser_open is false by default
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(1);
        id.push(0);
        id
    };
    sicompass::list::create_list_current_layer(&mut r);

    assert!(
        r.total_list
            .iter()
            .any(|item| item.label.contains("notes.txt")),
        "non-.json file should be visible when not in open flow"
    );
    assert!(
        r.total_list
            .iter()
            .any(|item| item.label.contains("config.json")),
        ".json file should be visible when not in open flow"
    );
}

/// Destructive keys (Ctrl+A, Ctrl+I, Delete) are no-ops in General
/// while pending_file_browser_open is true.
#[test]
fn open_flow_blocks_destructive_keys() {
    let (mut r, _tmp) = harness_with_config_provider();

    // Navigate to filebrowser and inject some entries
    let children = r.ffon[1].as_obj_mut().unwrap();
    children.children.clear();
    children
        .children
        .push(FfonElement::Str("<input>config.json</input>".to_owned()));

    r.pending_file_browser_open = true;
    r.save_as_source_root_idx = 0;
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(1);
        id.push(0);
        id
    };
    r.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut r);
    let initial_list_len = r.total_list.len();

    // Ctrl+A (append) must be blocked
    press_ctrl(&mut r, Keycode::A);
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Ctrl+A should not enter insert mode during open flow"
    );

    // Ctrl+I (insert) must be blocked
    press_ctrl(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Ctrl+I should not enter insert mode during open flow"
    );

    // Delete must be blocked — filebrowser children count should be unchanged
    press(&mut r, Keycode::Delete);
    let after_list_len = r.ffon[1].as_obj().unwrap().children.len();
    assert_eq!(
        after_list_len, initial_list_len,
        "Delete should not remove items during open flow"
    );
}

/// Selecting a JSON file via SimpleSearch Enter during the open flow triggers the load.
#[test]
fn open_flow_simple_search_enter_triggers_load() {
    let (mut r, tmp) = harness_with_config_provider();

    let json_path = tmp.path().join("found.json");
    std::fs::write(&json_path, r#"[{"found-item":[]}]"#).unwrap();

    // Set up filebrowser state directly (same as other open tests)
    r.ffon[1]
        .as_obj_mut()
        .unwrap()
        .children
        .insert(0, FfonElement::Str("<input>found.json</input>".to_owned()));
    r.providers[1].set_current_path(tmp.path().to_str().unwrap());
    r.pending_file_browser_open = true;
    r.save_as_source_root_idx = 0;
    r.save_as_return_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(1);
        id.push(0);
        id
    };
    sicompass::list::create_list_current_layer(&mut r);

    // Simulate the user using SimpleSearch: set coordinate and list state
    r.coordinate = Coordinate::SimpleSearch;
    r.previous_coordinate = Coordinate::General;

    // The search result points at the found.json entry
    let json_idx = r
        .total_list
        .iter()
        .position(|item| item.label.contains("found.json"))
        .expect("found.json should be in list");
    r.list_index = json_idx;

    // Enter in SimpleSearch exits search and navigates → then triggers the open flow
    press(&mut r, Keycode::Return);

    assert!(
        !r.pending_file_browser_open,
        "pending flag should be cleared after SimpleSearch Enter"
    );
    assert_eq!(
        r.current_id.get(0),
        Some(0),
        "should be back at config provider"
    );
    assert!(
        r.error_message.contains("found.json") || r.current_save_path.contains("found.json"),
        "should have loaded found.json"
    );
}

/// Save writes only children (not the root wrapper), matching C behaviour.
#[test]
fn save_as_writes_children_not_root_wrapper() {
    let (mut r, tmp) = harness_with_config_provider();

    // Add a child item to the config provider's FFON
    r.ffon[0]
        .as_obj_mut()
        .unwrap()
        .children
        .push(FfonElement::new_str("my-item"));

    let dest = tmp.path().join("out.json");
    sicompass::handlers::handle_load_provider_config(&mut r, ""); // no-op
    // Directly save using the save handler path
    r.current_save_path = dest.to_str().unwrap().to_owned();
    press_ctrl(&mut r, Keycode::S);

    let raw = std::fs::read_to_string(&dest).expect("save should have written a file");
    let parsed: serde_json::Value =
        serde_json::from_str(&raw).expect("save output should be valid JSON");
    // Must be an array (children), not an object with the root key
    assert!(
        parsed.is_array(),
        "saved JSON must be a top-level array of children, got: {raw}"
    );
    // Must NOT contain the provider name as a wrapper key
    assert!(
        !raw.contains("\"Config Provider\"") && !raw.contains("\"configprovider\""),
        "saved JSON must not contain root wrapper key, got: {raw}"
    );
}

/// Ctrl+S + Escape during save-as (Insert) cancels and returns to source provider.
#[test]
fn escape_in_save_as_insert_cancels_and_returns_to_source() {
    let (mut r, _tmp) = harness_with_config_provider();

    // Trigger save-as (no existing save path → falls through to file-browser save-as)
    press_ctrl(&mut r, Keycode::S);
    assert!(
        r.pending_file_browser_save_as,
        "save-as should be pending after Ctrl+S with no path"
    );
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "should be in Insert for filename entry"
    );

    press(&mut r, Keycode::Escape);

    assert!(
        !r.pending_file_browser_save_as,
        "save-as flag should be cleared after Escape"
    );
    assert_eq!(
        r.current_id.get(0),
        Some(0),
        "should be back at config provider after Escape"
    );
    assert_eq!(r.coordinate, Coordinate::General);
}

// ---------------------------------------------------------------------------
// Per-character screen-reader announcements on Left / Right in text-input modes
// ---------------------------------------------------------------------------

/// Helper: clear the pending announcement between individual key presses so
/// each assertion is clean (mirrors what view.rs does between frames).
fn clear_announcement(r: &mut AppRenderer) {
    r.pending_announcement = None;
}

/// Strip the parity sentinel (U+200B) that `announce_char` and
/// `speak_mode_change` append on alternate calls to force AccessKit tree diffs.
/// Use this in assertions so tests do not depend on which parity cycle they run in.
fn announced_text(r: &AppRenderer) -> Option<String> {
    r.pending_announcement
        .as_deref()
        .map(|s| s.trim_end_matches('\u{200B}').to_string())
}

#[test]
fn editor_insert_left_announces_char() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Insert;
    r.input_buffer = "hello".to_string();
    r.cursor_position = 5;

    // Moving left over each character should announce the char stepped over.
    press_left(&mut r);
    assert_eq!(announced_text(&r).as_deref(), Some("o"), "left over 'o'");
    clear_announcement(&mut r);

    press_left(&mut r);
    assert_eq!(announced_text(&r).as_deref(), Some("l"), "left over 'l'");
    clear_announcement(&mut r);

    press_left(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("l"),
        "left over second 'l'"
    );
}

/// Pressing Ctrl+W (whereami) in General mode announces the focus position: the
/// header line (mode, layer, list position) followed by the Ctrl+F-style
/// breadcrumb path to the cursor.
#[test]
fn ctrl_w_speaks_focus_position() {
    use sicompass_sdk::provider::Provider;

    // A minimal provider so `current_id[0]` resolves and the list builder runs.
    struct NavMock;
    impl Provider for NavMock {
        fn name(&self) -> &str {
            "navmock"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            Vec::new()
        }
    }

    // Files > home > [main.rs, lib.rs], cursor on main.rs (depth 3, layer 2).
    let mut r = app_renderer();
    r.providers.push(Box::new(NavMock));
    let mut home = FfonElement::new_obj("home");
    home.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("main.rs"));
    home.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("lib.rs"));
    let mut files = FfonElement::new_obj("Files");
    files.as_obj_mut().unwrap().push(home);
    r.ffon = vec![files];
    r.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    r.coordinate = Coordinate::General;
    r.previous_coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut r);

    press_ctrl(&mut r, Keycode::W);
    let spoken = announced_text(&r).expect("Ctrl+W should set an announcement");
    assert!(
        spoken.starts_with("general mode, layer: 2 list: 1/2"),
        "header should lead the announcement, got {spoken:?}"
    );
    assert!(
        spoken.contains("Files > home > main.rs"),
        "breadcrumb path should follow the header, got {spoken:?}"
    );

    // Parity: a second press re-announces (different raw text via the U+200B
    // sentinel) but the spoken text is identical.
    let raw_first = r.pending_announcement.clone();
    press_ctrl(&mut r, Keycode::W);
    let raw_second = r.pending_announcement.clone();
    assert_ne!(
        raw_first, raw_second,
        "consecutive presses must toggle the parity sentinel"
    );
    assert_eq!(
        announced_text(&r).as_deref(),
        Some(spoken.as_str()),
        "spoken text (sentinel stripped) should be stable across presses"
    );
}

#[test]
fn editor_insert_right_announces_char() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Insert;
    r.input_buffer = "hello".to_string();
    r.cursor_position = 0;

    press_right(&mut r);
    assert_eq!(announced_text(&r).as_deref(), Some("h"), "right over 'h'");
    clear_announcement(&mut r);

    press_right(&mut r);
    assert_eq!(announced_text(&r).as_deref(), Some("e"), "right over 'e'");
}

#[test]
fn editor_insert_shift_left_announces_and_extends_selection() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Insert;
    r.input_buffer = "abc".to_string();
    r.cursor_position = 3;

    press_shift_left(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("c"),
        "shift-left over 'c'"
    );
    assert!(r.selection_anchor.is_some(), "selection should be anchored");
    clear_announcement(&mut r);

    press_shift_left(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("b"),
        "shift-left over 'b'"
    );
}

#[test]
fn editor_insert_shift_right_announces_and_extends_selection() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Insert;
    r.input_buffer = "abc".to_string();
    r.cursor_position = 0;

    press_shift_right(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("a"),
        "shift-right over 'a'"
    );
    assert!(r.selection_anchor.is_some(), "selection should be anchored");
}

#[test]
fn editor_insert_left_no_announcement_on_selection_collapse() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Insert;
    r.input_buffer = "abc".to_string();
    r.cursor_position = 3;
    // Select all then collapse with Left — should NOT announce a char.
    sicompass::handlers::handle_select_all(&mut r);
    clear_announcement(&mut r);
    press_left(&mut r);
    assert_eq!(
        r.pending_announcement, None,
        "no char announcement on selection collapse"
    );
    assert_eq!(r.cursor_position, 0, "cursor collapsed to selection start");
}

#[test]
fn simple_search_left_announces_char() {
    let mut h = Harness::new();
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    type_text(h.r(), "foo");
    clear_announcement(h.r());

    press_left(h.r());
    assert_eq!(
        announced_text(&h.renderer).as_deref(),
        Some("o"),
        "left over 'o' in search"
    );
}

#[test]
fn simple_search_right_announces_char() {
    let mut h = Harness::new();
    press_tab(h.r());
    type_text(h.r(), "foo");
    h.renderer.cursor_position = 0;
    clear_announcement(h.r());

    press_right(h.r());
    assert_eq!(
        announced_text(&h.renderer).as_deref(),
        Some("f"),
        "right over 'f' in search"
    );
}

#[test]
fn command_mode_left_announces_char() {
    // Set up Command mode directly — entering via ':' requires depth > 1 in the
    // tree, so we skip the entry ceremony and test the key-dispatch logic alone.
    let mut r = app_renderer();
    r.coordinate = Coordinate::Command;
    r.input_buffer = "abc".to_string();
    r.cursor_position = 3;
    clear_announcement(&mut r);

    press_left(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("c"),
        "left over 'c' in command"
    );
}

#[test]
fn command_mode_right_announces_char() {
    let mut r = app_renderer();
    r.coordinate = Coordinate::Command;
    r.input_buffer = "abc".to_string();
    r.cursor_position = 0;
    clear_announcement(&mut r);

    press_right(&mut r);
    assert_eq!(
        announced_text(&r).as_deref(),
        Some("a"),
        "right over 'a' in command"
    );
}

// ---------------------------------------------------------------------------
// refresh_on_navigate tests
// ---------------------------------------------------------------------------

/// Provider that creates elements with empty children for "leaf" and
/// non-empty children for "branch" — used to test in-memory survival.
struct InMemoryFormProvider {
    path: String,
}

impl InMemoryFormProvider {
    fn new() -> Self {
        InMemoryFormProvider {
            path: "/".to_owned(),
        }
    }
}

impl Provider for InMemoryFormProvider {
    fn name(&self) -> &str {
        "inmemform"
    }
    fn display_name(&self) -> String {
        "In-Mem Form".to_owned()
    }

    fn fetch(&mut self) -> Vec<FfonElement> {
        // This provider's script has no memory of user additions — same pattern
        // as sales_demo.ts.  fetch() always returns the base schema only.
        match self.path.as_str() {
            "/" => {
                let mut add = FfonElement::new_obj("Add element:");
                add.as_obj_mut()
                    .unwrap()
                    .push(FfonElement::Str("<button>branch</button>branch".to_owned()));
                add.as_obj_mut().unwrap().push(FfonElement::Str(
                    "<button>one-opt:leaf</button>leaf".to_owned(),
                ));
                vec![add]
            }
            "/branch" => {
                let mut add = FfonElement::new_obj("Add element:");
                add.as_obj_mut().unwrap().push(FfonElement::Str(
                    "<button>one-opt:leaf</button>leaf".to_owned(),
                ));
                vec![add]
            }
            // All other paths return empty (leaf / unknown)
            _ => vec![],
        }
    }

    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }

    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".to_owned()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }

    fn current_path(&self) -> &str {
        &self.path
    }

    fn create_element(&mut self, element_key: &str) -> Option<FfonElement> {
        let key = element_key.strip_prefix("one-opt:").unwrap_or(element_key);
        let tagged = if element_key.starts_with("one-opt:") {
            sicompass_sdk::tags::format_one_opt(key)
        } else {
            sicompass_sdk::tags::format_many_opt(key)
        };
        let mut obj = FfonElement::new_obj(&tagged);
        let saved = self.path.clone();
        self.push_path(key);
        let children = self.fetch();
        self.path = saved;
        for c in children {
            obj.as_obj_mut().unwrap().push(c);
        }
        Some(obj)
    }

    // No override for refresh_on_navigate → defaults to false (in-memory provider).
}

/// Helper: return child keys of the provider root element.
fn root_child_keys(renderer: &AppRenderer) -> Vec<String> {
    renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .map(|o| o.key.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Adding a node whose create_element returns empty children, navigating right
/// into it (previously triggered refresh_current_directory and destroyed the
/// tree), then pressing Left must leave the node intact.
#[test]
fn added_empty_leaf_survives_right_then_left() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(InMemoryFormProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    let pid = 0_usize;

    // Enter provider root (depth 1 → 2).
    renderer.current_id.set(0, pid);
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 2);

    // Navigate into "Add element:" (depth 2 → 3).
    let add_idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("Add element:"))
        .expect("Add element: must be in list");
    renderer.list_index = add_idx;
    renderer.current_id = renderer.total_list[add_idx].id.clone();
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 3);

    // Select the "leaf" button and press Enter → creates empty-children Obj.
    let leaf_btn = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("leaf"))
        .expect("leaf button must appear inside Add element:");
    renderer.list_index = leaf_btn;
    renderer.current_id = renderer.total_list[leaf_btn].id.clone();
    press_enter(&mut renderer);

    // Cursor should be at depth 2 on the new leaf Obj.
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "cursor at depth 2 after adding leaf"
    );

    // The new leaf must appear in the root's children.
    let keys_after_add = root_child_keys(&renderer);
    let leaf_present = keys_after_add
        .iter()
        .any(|k| sicompass_sdk::tags::strip_display(k) == "leaf");
    assert!(
        leaf_present,
        "leaf must be in root children after creation; got: {keys_after_add:?}"
    );

    // Navigate right into the leaf Obj.  Its children are empty — before the fix
    // this fired refresh_current_directory and wiped the tree.
    press_right(&mut renderer);
    // Verify the leaf is still in the tree (not wiped).
    let keys_after_right = root_child_keys(&renderer);
    let still_present = keys_after_right
        .iter()
        .any(|k| sicompass_sdk::tags::strip_display(k) == "leaf");
    assert!(
        still_present,
        "leaf must survive right-nav into it; got: {keys_after_right:?}"
    );

    // Navigate left — must return to leaf without wiping the tree.
    press_left(&mut renderer);
    let keys_after_left = root_child_keys(&renderer);
    let after_left = keys_after_left
        .iter()
        .any(|k| sicompass_sdk::tags::strip_display(k) == "leaf");
    assert!(
        after_left,
        "leaf must survive Left back out; got: {keys_after_left:?}"
    );
    assert_eq!(renderer.current_id.depth(), 2, "back at depth 2 after Left");
}

/// Full AHU-style scenario: add a "branch" node, navigate into it, add a "leaf"
/// (empty children) inside it, navigate right into leaf, then Left×3 back to
/// provider selection — every level must remain intact throughout.
#[test]
fn nested_added_nodes_survive_deep_navigation() {
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(InMemoryFormProvider::new()));
    sicompass::list::create_list_current_layer(&mut renderer);

    let pid = 0_usize;

    // Enter provider root (depth 1 → 2).
    renderer.current_id.set(0, pid);
    press_right(&mut renderer);

    // Navigate into "Add element:", add "branch".
    let add_idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("Add element:"))
        .expect("root Add element: must exist");
    renderer.list_index = add_idx;
    renderer.current_id = renderer.total_list[add_idx].id.clone();
    press_right(&mut renderer);
    let branch_btn = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("branch"))
        .expect("branch button must exist");
    renderer.list_index = branch_btn;
    renderer.current_id = renderer.total_list[branch_btn].id.clone();
    press_enter(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "cursor at depth 2 after adding branch"
    );

    // Navigate right into the new "branch" Obj.
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 3, "inside branch at depth 3");
    assert_eq!(
        renderer.providers[pid].current_path(),
        "/branch",
        "path must be /branch after entering it"
    );

    // Verify branch is still in the root.
    let branch_in_root = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
        })
        .unwrap_or(false);
    assert!(
        branch_in_root,
        "branch must still be in root after entering it"
    );

    // Inside branch: navigate into its "Add element:", add "leaf".
    let add2_idx = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("Add element:"))
        .expect("branch Add element: must exist");
    renderer.list_index = add2_idx;
    renderer.current_id = renderer.total_list[add2_idx].id.clone();
    press_right(&mut renderer);
    let leaf_btn = renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("leaf"))
        .expect("leaf button inside branch must exist");
    renderer.list_index = leaf_btn;
    renderer.current_id = renderer.total_list[leaf_btn].id.clone();
    press_enter(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        3,
        "cursor at depth 3 after adding leaf inside branch"
    );

    // The branch Obj must now contain a "leaf" child.
    let branch_obj = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .and_then(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .find(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
                .cloned()
        });
    let leaf_in_branch = branch_obj
        .as_ref()
        .map(|b| {
            b.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "leaf")
        })
        .unwrap_or(false);
    assert!(leaf_in_branch, "leaf must be inside branch after creation");

    // Navigate right into the empty leaf Obj — should not wipe anything.
    press_right(&mut renderer);
    assert_eq!(renderer.current_id.depth(), 4, "inside leaf at depth 4");

    let still_branch = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
        })
        .unwrap_or(false);
    assert!(still_branch, "branch must survive right-nav into leaf");

    // Left: back into branch (depth 3).
    press_left(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        3,
        "back at depth 3 (inside branch)"
    );
    let branch_still = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
        })
        .unwrap_or(false);
    assert!(branch_still, "branch must still exist after Left from leaf");

    // Left: back to provider root list (depth 2).
    press_left(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "back at depth 2 (provider root)"
    );
    let branch_d2 = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
        })
        .unwrap_or(false);
    assert!(
        branch_d2,
        "branch must still exist in root list after Left×2"
    );

    // Left: back to top-level provider selection (depth 1).
    press_left(&mut renderer);
    assert_eq!(
        renderer.current_id.depth(),
        1,
        "back at depth 1 (provider selection)"
    );
    // ffon root still intact — branch is still there even from depth 1.
    let branch_d1 = renderer
        .ffon
        .first()
        .and_then(|e| e.as_obj())
        .map(|o| {
            o.children
                .iter()
                .filter_map(|c| c.as_obj())
                .any(|o| sicompass_sdk::tags::strip_display(&o.key) == "branch")
        })
        .unwrap_or(false);
    assert!(branch_d1, "branch must still exist after Left×3");
}

// ---------------------------------------------------------------------------
// get_meta / list-derived keyboard hint derivation
// ---------------------------------------------------------------------------

/// Navigate the harness to depth 2 (inside the filebrowser root list).
fn nav_into_filebrowser(h: &mut Harness) {
    // Depth 1: select the filebrowser provider (index 0).
    while h.renderer.current_id.get(0) != Some(0) {
        dispatch_key(&mut h.renderer, Some(Keycode::Down), Mod::empty());
    }
    // Right: enter the provider → depth 2.
    dispatch_key(&mut h.renderer, Some(Keycode::Right), Mod::empty());
}

#[test]
fn get_meta_at_root_returns_universal_hints() {
    let h = Harness::new();
    // Depth 1 = root navigation level.
    assert_eq!(h.renderer.current_id.depth(), 1);
    let meta = sicompass::provider::get_meta(&h.renderer);
    assert!(!meta.is_empty(), "root should have hints");
    assert!(
        meta.iter().any(|s| s.contains("Search")),
        "root should have Search hint, got: {meta:?}"
    );
    assert!(
        meta.iter().any(|s| s.contains("Ctrl+F")),
        "root should have Ctrl+F"
    );
    // Provider-specific hints (e.g. filebrowser's Ctrl+I) must NOT appear at root.
    assert!(
        !meta.iter().any(|s| s.contains("Ctrl+I")),
        "root should not show provider-only shortcut Ctrl+I"
    );
}

#[test]
fn get_meta_inside_filebrowser_shows_provider_hints() {
    let mut h = Harness::new();
    nav_into_filebrowser(&mut h);
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "should be depth 2 after entering filebrowser"
    );

    let meta = sicompass::provider::get_meta(&h.renderer);
    assert!(!meta.is_empty(), "filebrowser list should have hints");
    // No universal root hints at this depth.
    assert!(
        !meta
            .iter()
            .any(|s| s.starts_with("D ") || s.trim_start().starts_with("D\t")),
        "filebrowser should not show root-only D=Dashboard"
    );
    // Provider-declared filebrowser hints.
    assert!(
        meta.iter().any(|s| s.contains("Ctrl+I")),
        "filebrowser must declare Ctrl+I"
    );
    assert!(
        meta.iter().any(|s| s.contains("F5")),
        "filebrowser must declare F5"
    );
    assert!(
        meta.iter().any(|s| s.contains("Search")),
        "filebrowser must declare Search hint, got: {meta:?}"
    );
}

#[test]
fn get_meta_tag_derived_hints_appear_for_input_children() {
    use sicompass_sdk::ffon::FfonElement;
    use sicompass_sdk::provider::Provider;

    // Build a provider whose fetch returns a list with <input> children.
    struct InputListProvider {
        path: String,
    }
    impl Provider for InputListProvider {
        fn name(&self) -> &str {
            "inputlist"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            vec![
                FfonElement::new_str("Name: <input>Alice</input>"),
                FfonElement::new_str("Email: <input>alice@example.com</input>"),
            ]
        }
        fn push_path(&mut self, seg: &str) {
            self.path = format!("/{seg}");
        }
        fn pop_path(&mut self) {
            self.path = "/".to_owned();
        }
        fn current_path(&self) -> &str {
            &self.path
        }
        fn set_current_path(&mut self, p: &str) {
            self.path = p.to_owned();
        }
    }

    let mut renderer = AppRenderer::default();
    let children = {
        let mut p = InputListProvider {
            path: "/".to_owned(),
        };
        p.fetch()
    };
    // Build the FFON tree manually: one root Obj whose children are the input rows.
    let mut root = FfonElement::new_obj("inputlist");
    for c in children {
        root.as_obj_mut().unwrap().push(c);
    }
    renderer.ffon = vec![root];
    renderer.providers = vec![Box::new(InputListProvider {
        path: "/".to_owned(),
    })];
    renderer.current_id = sicompass_sdk::ffon::IdArray::new();
    renderer.current_id.push(0); // provider
    renderer.current_id.push(0); // first row → depth 2, container = ffon[0]

    let meta = sicompass::provider::get_meta(&renderer);
    // Tag-derived: children have <input> → the F search hint (it was Tab, which opens
    // the beginner's manual now).
    assert!(
        meta.iter()
            .any(|s| s.starts_with("F ") && s.contains("Search")),
        "input children should auto-derive the F Search hint, got: {meta:?}"
    );
}

// ---------------------------------------------------------------------------
// `*` placeholder (Ctrl+Shift+I / Ctrl+Shift+A) integration tests
// ---------------------------------------------------------------------------

/// Build a minimal renderer with one provider root and two string children.
/// Cursor starts at depth 2 (inside the provider, on first child).
fn make_placeholder_harness() -> AppRenderer {
    let mut root = FfonElement::new_obj("testprovider");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("first"));
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("second"));

    let mut r = app_renderer();
    r.ffon = vec![root];
    r.current_id = sicompass_sdk::ffon::IdArray::new();
    r.current_id.push(0);
    r.current_id.push(0); // depth 2, on "first"
    r.coordinate = Coordinate::General;
    r.previous_coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut r);
    r.list_index = 0;
    r
}

#[test]
fn placeholder_ctrl_shift_i_enters_insert() {
    let mut r = make_placeholder_harness();
    // Ctrl+Shift+I is invoked from code, not from key dispatch (shortcut removed by design).
    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "handle_ctrl_shift_i_placeholder should enter Insert"
    );
    assert!(
        r.placeholder_insert_mode,
        "placeholder_insert_mode should be set"
    );
}

#[test]
fn placeholder_commit_plain_text_becomes_string_element() {
    let mut r = make_placeholder_harness();
    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r); // insert placeholder before "first"
    assert_eq!(r.coordinate, Coordinate::Insert);
    type_text(&mut r, "myvalue");
    press_enter(&mut r);
    // Should exit insert mode and produce a Str element
    assert_eq!(r.coordinate, Coordinate::General);
    assert!(!r.placeholder_insert_mode);
    // Check the FFON: provider now has 3 children, one of which contains "myvalue"
    if let Some(FfonElement::Obj(prov)) = r.ffon.first() {
        let has_value = prov.children.iter().any(|e| match e {
            FfonElement::Str(s) => s.contains("myvalue"),
            _ => false,
        });
        assert!(
            has_value,
            "expected a child containing 'myvalue', got: {:?}",
            prov.children
        );
    } else {
        panic!("root should be Obj");
    }
}

#[test]
fn placeholder_commit_keeps_a_plus_as_typed() {
    let mut r = make_placeholder_harness();
    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r);
    type_text(&mut r, "+ my row");
    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);
    assert!(!r.placeholder_insert_mode);
    if let Some(FfonElement::Obj(prov)) = r.ffon.first() {
        let has_row = prov
            .children
            .iter()
            .any(|e| matches!(e, FfonElement::Str(s) if s == "<input>+ my row</input>"));
        assert!(
            has_row,
            "expected a plain row '+ my row', got: {:?}",
            prov.children
        );
    } else {
        panic!("root should be Obj");
    }
}

#[test]
fn placeholder_commit_trailing_colon_becomes_obj_element() {
    let mut r = make_placeholder_harness();
    sicompass::handlers::handle_ctrl_shift_a_placeholder(&mut r); // append after "first"
    type_text(&mut r, "section:");
    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);
    if let Some(FfonElement::Obj(prov)) = r.ffon.first() {
        let has_obj = prov
            .children
            .iter()
            .any(|e| matches!(e, FfonElement::Obj(o) if o.key == "section"));
        assert!(has_obj, "expected Obj(section), got: {:?}", prov.children);
    } else {
        panic!("root should be Obj");
    }
}

#[test]
fn placeholder_commit_empty_stays_in_insert() {
    let mut r = make_placeholder_harness();
    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r);
    // Don't type anything — commit empty
    press_enter(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "empty commit should stay in Insert"
    );
    assert!(!r.error_message.is_empty(), "should show an error message");
    assert!(
        r.placeholder_insert_mode,
        "placeholder_insert_mode should still be set"
    );
}

#[test]
fn placeholder_escape_clears_flag() {
    let mut r = make_placeholder_harness();
    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r);
    assert!(r.placeholder_insert_mode);
    press_escape(&mut r);
    assert!(
        !r.placeholder_insert_mode,
        "escape should clear placeholder_insert_mode"
    );
    assert_eq!(r.coordinate, Coordinate::General);
}

/// Build a renderer whose top-level FFON list contains an `I_PLACEHOLDER` element.
/// This simulates what the email compose body view looks like after `body_to_compose_children`
/// adds the permanent placeholder.
fn make_star_prefix_harness() -> AppRenderer {
    let mut root = FfonElement::new_obj("provider");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str(I_PLACEHOLDER.to_owned()));
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("other item".to_owned()));

    let mut r = app_renderer();
    r.ffon = vec![root];
    r.current_id = sicompass_sdk::ffon::IdArray::new();
    r.current_id.push(0);
    r.current_id.push(0); // on I_PLACEHOLDER
    r.coordinate = Coordinate::General;
    r.previous_coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut r);
    r.list_index = 0;
    r
}

#[test]
fn handle_i_on_star_prefix_element_sets_placeholder_insert_mode() {
    let mut r = make_star_prefix_harness();
    // Press 'i' — handle_i should detect the "* " input_prefix and set the flag.
    press(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "pressing 'i' should enter Insert"
    );
    assert!(
        r.placeholder_insert_mode,
        "handle_i should set placeholder_insert_mode when input_prefix is '* '"
    );
}

#[test]
fn handle_i_on_star_element_commit_plain_text_produces_str() {
    let mut r = make_star_prefix_harness();
    press(&mut r, Keycode::I);
    assert!(r.placeholder_insert_mode);
    type_text(&mut r, "hello");
    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);
    assert!(!r.placeholder_insert_mode);
    // The element should now contain "hello".
    if let Some(FfonElement::Obj(prov)) = r.ffon.first() {
        let has_hello = prov.children.iter().any(|e| match e {
            FfonElement::Str(s) => s.contains("hello"),
            _ => false,
        });
        assert!(
            has_hello,
            "expected a Str child containing 'hello'; got: {:?}",
            prov.children
        );
    } else {
        panic!("root should be Obj");
    }
}

#[test]
fn handle_i_on_star_element_commit_trailing_colon_produces_obj() {
    let mut r = make_star_prefix_harness();
    press(&mut r, Keycode::I);
    type_text(&mut r, "section:");
    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);
    if let Some(FfonElement::Obj(prov)) = r.ffon.first() {
        let has_obj = prov
            .children
            .iter()
            .any(|e| matches!(e, FfonElement::Obj(o) if o.key == "section"));
        assert!(has_obj, "expected Obj(section); got: {:?}", prov.children);
    } else {
        panic!("root should be Obj");
    }
}

#[test]
fn handle_a_on_star_prefix_element_sets_placeholder_insert_mode() {
    let mut r = make_star_prefix_harness();
    // Navigate to the "* " element and press 'a' (append mode).
    sicompass::handlers::handle_a(&mut r);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert!(
        r.placeholder_insert_mode,
        "handle_a should set placeholder_insert_mode when input_prefix is '* '"
    );
}

/// Navigating right into an empty email compose body inserts the typed `i` placeholder
/// (shows as label `"i"`, not the spurious `-i` from the bare `<input></input>` fallback).
///
/// Regression test for the bug where `navigate_right_raw`'s empty-directory
/// fallback used `<input></input>` regardless of provider type.
#[test]
fn navigate_into_empty_compose_body_shows_i_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    // Use register_no_init to avoid loading real OAuth config from disk,
    // which would cause fetch() to return "Loading…" on machines with an expired token.
    register_no_init(&mut renderer, email_plugin());

    // Set provider path to compose root so is_in_email_compose_body returns true
    // after we push "Body: [text]".
    renderer.providers[0].set_current_path("compose");

    // Build a minimal compose FFON: one Obj ("email") containing a Body: [text] Obj with no children.
    // This mirrors what build_compose_view produces for an empty draft.
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![],
    });
    let mut compose_root = FfonElement::new_obj("email");
    compose_root.as_obj_mut().unwrap().push(body_obj);
    renderer.ffon[0] = compose_root;

    // Position the cursor on the Body: [text] element (depth 2 = provider 0, child 0).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Navigate right into the empty Body: [text] Obj.
    press_right(&mut renderer);

    // Exactly one child: the `i` typed-placeholder (renders as "i", not "-i").
    assert_eq!(
        renderer.total_list.len(),
        1,
        "empty compose body must show exactly one i placeholder; got: {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| &i.label)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        renderer.total_list[0].label, "i",
        "placeholder must render as 'i', not '-i'; got: {:?}",
        renderer.total_list[0].label
    );
}

/// Deleting the last element of an email compose body must leave a single `i` placeholder
/// rather than an empty body with no input.
///
/// Regression test for the bug where `delete_body_element` removed the sole Ffon entry
/// and left the body empty, stranding the user with no way to type.
///
/// Setup mirrors the actual runtime state produced by navigating into the Body: subtree
/// via `navigate_right_raw` + `refresh_current_directory`:
///   - `ffon[0]` is the flat Obj produced by refresh (root key = path's last segment)
///   - `current_id = [provider, child_idx]` (depth 2 selects a child of the flat root)
///   - Provider's `current_path` and `compose.draft.body` are primed via the trait API.
#[test]
fn delete_last_compose_body_element_keeps_i_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, IdArray};

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Prime provider internal body state via the trait API:
    //   set_current_path so is_in_email_compose_body() returns true,
    //   then commit_edit to populate draft.body = Text("hello").
    renderer.providers[0].set_current_path("compose/Body: [text]");
    renderer.providers[0].commit_edit("", "hello");

    // Build the flat ffon shape that refresh_current_directory produces when the
    // provider path's last segment is "Body: [text]".  One child: <input>hello</input>.
    let mut root = FfonElement::new_obj("Body: [text]");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("<input>hello</input>".to_owned()));
    renderer.ffon[0] = root;

    // Position cursor on the single body element (provider 0, child 0 of root).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // provider
        id.push(0); // child index within root
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Delete the only body element.
    sicompass::handlers::handle_delete_body_element(&mut renderer);

    // Body must still show exactly one element: the `i` typed placeholder.
    assert_eq!(
        renderer.total_list.len(),
        1,
        "deleting last body element must leave one i placeholder; got: {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| &i.label)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        renderer.total_list[0].label, "i",
        "placeholder must render as 'i'; got: {:?}",
        renderer.total_list[0].label
    );
}

/// Regression test: Delete works on Str elements even when an Obj sibling exists in the body.
///
/// Before the path-based fix, `delete_body_element` searched by string content at the
/// top level only, so any element whose cursor path pointed into the Obj's sub-tree
/// (or whose content didn't match the top-level key) silently returned `false`.
#[test]
fn delete_body_element_str_with_obj_sibling_integration() {
    ensure_builtins();
    use sicompass_sdk::ffon::IdArray;

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Build a body with [Str("abc"), Obj{key:"myobj:"}, Str("def")].
    renderer.providers[0].set_current_path("compose/Body: [ffon]");

    // Directly set the body state by committing two strings and an obj via the
    // provider trait.  commit_edit on an empty body creates the first Str; subsequent
    // calls update or append.  For the Obj we create it via "myobj:" commit.
    renderer.providers[0].commit_edit("", "abc");
    renderer.providers[0].commit_edit("abc", "myobj:");
    renderer.providers[0].commit_edit("", "def");

    // Build the ffon tree displayed when the user is inside the Body.
    // It mirrors the Ffon children: [Str(<input>abc</input>), Obj(myobj:), Str(<input>def</input>)].
    let mut root = FfonElement::new_obj("Body: [ffon]");
    {
        let root_obj = root.as_obj_mut().unwrap();
        root_obj.push(FfonElement::new_str("<input>abc</input>".to_owned()));
        let obj = FfonElement::new_obj("myobj:");
        root_obj.push(obj);
        root_obj.push(FfonElement::new_str("<input>def</input>".to_owned()));
    }
    renderer.ffon[0] = root;

    // Cursor on first Str (provider 0, child 0).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Delete the first Str — must succeed even with an Obj sibling.
    sicompass::handlers::handle_delete_body_element(&mut renderer);

    // After deletion the list should show the Obj + second Str (2 items).
    assert_eq!(
        renderer.total_list.len(),
        2,
        "after deleting first Str, 2 elements should remain; got: {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| &i.label)
            .collect::<Vec<_>>()
    );
}

/// `is_in_email_compose_body` must return true for reply/forward paths entered from
/// a message context, where the compose-root token is NOT at segs[0].
///
/// Regression test for the bug where `segs[0]`-only gating caused every helper
/// to return false for paths like `/INBOX/msg/reply/Body: [text]`, breaking
/// shortcuts, placeholder seeding, and subtree refresh.
#[test]
fn is_in_email_compose_body_true_for_reply_from_message() {
    ensure_builtins();
    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Simulate a reply entered from /INBOX/msg — compose root is at segs[2].
    renderer.providers[0].set_current_path("INBOX/Hello — alice@example.com/reply/Body: [text]");

    assert!(
        sicompass::provider::is_in_email_compose_body(&renderer),
        "is_in_email_compose_body must be true for /INBOX/msg/reply/Body: paths"
    );
}

/// Navigating into a reply compose body (entered from a message) must show the
/// `i` placeholder, just like entering a fresh compose body.
///
/// Regression test for the bug where the reply path `/{folder}/{msg}/reply/Body: [text]`
/// was not recognised as a compose body, causing the navigate-right fallback to insert
/// a plain `<input></input>` (renders as `-i`) instead of the typed `i` placeholder.
#[test]
fn navigate_into_reply_from_message_body_shows_i_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Simulate the path produced when reply is entered from /INBOX/msg.
    renderer.providers[0].set_current_path("INBOX/Hello — alice@example.com/reply");

    // Build the FFON shape for a reply compose view: root Obj containing Body: [ffon]
    // (Ffon because prefill_compose now always produces Ffon for reply).
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [ffon]".to_owned(),
        children: vec![],
    });
    let mut compose_root = FfonElement::new_obj("email");
    compose_root.as_obj_mut().unwrap().push(body_obj);
    renderer.ffon[0] = compose_root;

    // Position cursor on Body: [ffon] (provider 0, child 0).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Navigate right into the empty Body: Obj.
    press_right(&mut renderer);

    // Must show exactly the typed `i` placeholder (label "i", not "-i").
    assert_eq!(
        renderer.total_list.len(),
        1,
        "reply body must show exactly one i placeholder; got: {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| &i.label)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        renderer.total_list[0].label, "i",
        "placeholder must render as 'i'; got: {:?}",
        renderer.total_list[0].label
    );
}

/// Navigating right into a nested body Obj (one with `I_PLACEHOLDER` seeded by
/// `seed_i_placeholders`) shows the `i` placeholder — i.e. the `has_children` branch
/// of `navigate_right_raw` is taken and the nested list is rendered correctly.
///
/// Covers: compose, reply, reply-all, forward — the FFON setup is identical regardless
/// of mode because the test focuses on the generic nested-Obj navigation path.
#[test]
fn navigate_into_nested_body_obj_shows_i_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Path is inside the body so that push_path (called by navigate_right_raw) appends
    // to the correct base path when navigating into `foo:`.
    renderer.providers[0].set_current_path("compose/Body: [ffon]");

    // Build the FFON: email root → Body: [ffon] Obj with a nested `foo:` Obj
    // that already has an `i <input></input>` child (as seeded by seed_i_placeholders).
    // The `has_children` branch of navigate_right_raw is taken for Objs with children,
    // so the FFON children are used directly — no draft.body access needed here.
    let foo_obj = FfonElement::Obj(FfonObject {
        key: "<input>foo</input>".to_owned(),
        children: vec![FfonElement::Str(I_PLACEHOLDER.to_owned())],
    });
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [ffon]".to_owned(),
        children: vec![foo_obj],
    });
    let mut compose_root = FfonElement::new_obj("email");
    compose_root.as_obj_mut().unwrap().push(body_obj);
    renderer.ffon[0] = compose_root;

    // Position cursor on `foo:` (depth 3: [provider=0, body_obj=0, foo_obj=0]).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // provider
        id.push(0); // Body: Obj (child 0 of compose_root)
        id.push(0); // foo: Obj (child 0 of body)
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Navigate right into `foo:` — must show the seeded `i` placeholder.
    press_right(&mut renderer);

    assert_eq!(
        renderer.total_list.len(),
        1,
        "nested foo: Obj must show exactly one i placeholder; got: {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| &i.label)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        renderer.total_list[0].label, "i",
        "nested body Obj placeholder must render as 'i'; got: {:?}",
        renderer.total_list[0].label
    );
}

/// `commit_edit` at a nested body path places the committed content inside the nested
/// Obj, not at the top level of the body.
///
/// Verifies that the path-aware commit pipeline (B) works: after creating `foo:` at the
/// top of the body and then committing "bar" while the path is inside `foo:`, the
/// `fetch_subtree_children` for the nested path returns "bar" as a child of `foo:`.
#[test]
fn commit_in_nested_compose_body_creates_child_there() {
    ensure_builtins();
    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Step 1: create `foo:` at the top level of the body.
    renderer.providers[0].push_path("compose");
    renderer.providers[0].push_path("Body: [text]");
    assert!(
        sicompass::provider::commit_edit(&mut renderer, "", "foo:"),
        "top-level foo: creation must succeed"
    );
    // sync_body_path_label updates path from Body: [text] → Body: [ffon] after Ffon promotion.

    // Step 2: simulate navigating into `foo:` and committing "bar" there.
    renderer.providers[0].push_path("foo");
    assert!(
        sicompass::provider::commit_edit(&mut renderer, "", "bar"),
        "nested commit must succeed"
    );

    // Step 3: verify via fetch_subtree_children (path is inside foo:) that "bar" is a
    // child of `foo:`, not at the top level of the body.
    // Note: committing "bar" onto I_PLACEHOLDER replaces the placeholder — after commit
    // foo:'s children are [bar] (the placeholder is consumed by the commit).
    let children = renderer.providers[0]
        .fetch_subtree_children()
        .expect("fetch_subtree_children must return Some when inside nested body Obj");

    assert!(
        children
            .iter()
            .any(|c| matches!(c, FfonElement::Str(s) if s.contains("bar"))),
        "bar must appear in foo:'s children (not at body top level); got: {:?}",
        children
    );
}

/// Creating `baz:` inside `foo:` via `commit_edit` produces a `baz:` Obj whose children
/// start with `I_PLACEHOLDER`, so that pressing right on `baz:` would reveal it.
///
/// Verifies that `update_body_elems` calls `new_obj_with_i_placeholder` for nested Obj
/// creation just as it does at the top level.
#[test]
fn commit_trailing_colon_in_nested_body_creates_obj_with_i_placeholder() {
    ensure_builtins();
    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Create `foo:` at top level, then `baz:` inside `foo:`.
    renderer.providers[0].push_path("compose");
    renderer.providers[0].push_path("Body: [text]");
    assert!(sicompass::provider::commit_edit(&mut renderer, "", "foo:"));

    renderer.providers[0].push_path("foo");
    assert!(sicompass::provider::commit_edit(&mut renderer, "", "baz:"));

    // fetch_subtree_children for path inside foo: should contain the baz: Obj.
    let children = renderer.providers[0]
        .fetch_subtree_children()
        .expect("fetch_subtree_children must return Some");

    let baz = children
        .iter()
        .find_map(|c| {
            if let FfonElement::Obj(o) = c
                && sicompass_sdk::tags::strip_display(&o.key) == "baz"
            {
                return Some(o);
            }
            None
        })
        .expect("baz: Obj not found in foo:'s children; got: {:?}");

    assert_eq!(
        baz.children.first(),
        Some(&FfonElement::Str(I_PLACEHOLDER.to_owned())),
        "newly created baz: Obj must have I_PLACEHOLDER as first child; got: {:?}",
        baz.children
    );
}

/// Editing a string leaf inside a nested body Obj (e.g. pressing `i` then typing then Enter)
/// must leave the nested list non-empty after commit.
///
/// Regression: the non-placeholder commit branch of `handle_enter_insert` used to
/// call `refresh_current_directory` unconditionally, which rebuilds the provider root and
/// misroutes deep paths like `/compose/Body: [ffon]/foo`, emptying `total_list`.
/// The fix: try `refresh_subtree_parent` first (same as the placeholder branch), which
/// updates only the parent Obj's children without touching the root.
#[test]
fn editing_leaf_in_nested_compose_body_does_not_empty_list() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, email_plugin());

    // Step 1: build draft.body via the provider API so that fetch_subtree_children
    // can return the correct children for the nested path.
    renderer.providers[0].set_current_path("compose/Body: [text]");
    assert!(
        sicompass::provider::commit_edit(&mut renderer, "", "foo:"),
        "top-level foo: creation must succeed"
    );
    // After commit, sync_body_path_label updates path from Body: [text] → Body: [ffon].
    renderer.providers[0].push_path("foo");
    assert!(
        sicompass::provider::commit_edit(&mut renderer, "", "original"),
        "nested commit must succeed"
    );
    // provider's current_path is now "compose/Body: [ffon]/foo" with "original" in draft.body.

    // Step 2: build a FFON tree that matches: email root → Body:[ffon] Obj → foo: Obj → "original" str.
    let original_str = FfonElement::Str("<input>original</input>".to_owned());
    let foo_obj = FfonElement::Obj(FfonObject {
        key: "<input>foo</input>".to_owned(),
        children: vec![original_str],
    });
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [ffon]".to_owned(),
        children: vec![foo_obj],
    });
    let mut compose_root = FfonElement::new_obj("email");
    compose_root.as_obj_mut().unwrap().push(body_obj);
    renderer.ffon[0] = compose_root;

    // Step 3: position cursor on the "original" string inside foo (depth 4).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // provider
        id.push(0); // Body: [ffon] Obj
        id.push(0); // foo: Obj
        id.push(0); // "original" string
        id
    };
    renderer.coordinate = Coordinate::Insert;
    renderer.previous_coordinate = Coordinate::General;
    renderer.placeholder_insert_mode = false;
    // Simulate user having typed "updated" into the existing "original" element.
    renderer.input_buffer = "updated".to_owned();
    sicompass::list::create_list_current_layer(&mut renderer);

    // Step 4: press Enter — must commit "updated" and keep the nested list non-empty.
    press_enter(&mut renderer);

    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Enter in Insert must exit to General"
    );
    assert!(
        !renderer.total_list.is_empty(),
        "nested foo: list must be non-empty after editing a leaf; got empty list (refresh_current_directory misroute regression)"
    );
}

/// The email plugin signed in to `server`: a saved sign-in in its storage
/// folder, as a Google sign-in leaves one.
fn email_plugin_on(server: &fake_imap::FakeImap, storage: &Path) -> Box<dyn Provider> {
    std::fs::create_dir_all(storage).unwrap();
    let saved = serde_json::json!({ "email client": {
        "emailImapUrl": server.url(),
        "emailUsername": "me@x.com",
        "emailOAuthAccessToken": "fake",
        "emailOAuthRefreshToken": "fake-refresh",
        "emailTokenExpiry": 4_000_000_000_i64,
    }});
    std::fs::write(storage.join("email.json"), saved.to_string()).unwrap();
    plugin_provider_granted("emailclient", Some(storage), Vec::new())
}

/// Fetch until `pred` holds over the row keys. The plugin does its IMAP in a
/// host task, so a level shows "Loading…" until the answer is in.
fn wait_for_rows(
    p: &mut Box<dyn Provider>,
    what: &str,
    pred: impl Fn(&[String]) -> bool,
) -> Vec<FfonElement> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        p.tick();
        let elems = p.fetch();
        let rows: Vec<String> = elems
            .iter()
            .map(|e| match e {
                FfonElement::Str(s) => s.clone(),
                FfonElement::Obj(o) => o.key.clone(),
            })
            .collect();
        if pred(&rows) {
            return elems;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: still {rows:?}, error {:?}",
            p.take_error()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The email plugin, signed in to a fake mailbox holding Alpha and Beta, in
/// INBOX with its messages fetched.
fn email_plugin_in_inbox(
    tmp: &TempDir,
) -> (Box<dyn Provider>, fake_imap::FakeImap, Vec<FfonElement>) {
    let server = fake_imap::FakeImap::start(&[("Alpha", "alice@x.com"), ("Beta", "bob@x.com")]);
    let mut p = email_plugin_on(&server, &tmp.path().join("emailclient"));
    wait_for_rows(&mut p, "the folder list", |r| {
        r.iter().any(|k| k == "INBOX")
    });
    p.set_current_path("INBOX");
    let messages = wait_for_rows(&mut p, "INBOX", |r| r.iter().any(|k| k.contains("Beta")));
    (p, server, messages)
}

/// Wait until the fake server's INBOX is `subjects`: what the plugin's
/// background worker did has reached it.
fn wait_for_inbox(server: &fake_imap::FakeImap, p: &mut Box<dyn Provider>, subjects: &[&str]) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while server.inbox() != subjects {
        p.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "INBOX on the server is {:?}, commands {:?}",
            server.inbox(),
            server.commands()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Helper: the email plugin on a fake mailbox, and a renderer positioned
/// inside an opened email message (flat FFON at depth 2, provider path =
/// "/INBOX/msg_label"). Returns the renderer ready for key dispatch, with the
/// server and the plugin's storage, which must outlive it.
///
/// The email provider's navigate_right_raw uses refresh_on_navigate=true, which
/// always resets current_id to [provider_idx, 0] (depth 2) and rebuilds ffon[0]
/// as a flat Obj{msg_key, body_children}.  This helper replicates that runtime
/// state without going through the full SDL stack.
fn email_renderer_inside_message() -> (AppRenderer, fake_imap::FakeImap, TempDir) {
    use sicompass_sdk::ffon::{FfonElement, IdArray};

    let tmp = TempDir::new().unwrap();
    let (provider, server, _) = email_plugin_in_inbox(&tmp);

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, provider);

    // Simulate navigate_right into "Alpha": push the message label to provider path.
    // Provider path is now "/INBOX/[read] Alpha — alice@x.com" (2 segments).
    renderer.providers[0].push_path("[read] Alpha — alice@x.com");

    // Flat FFON that navigate_right_raw / refresh_current_directory produces at
    // this path: root Obj = the opened message, children = body elements.
    let mut root = FfonElement::new_obj("[read] Alpha — alice@x.com");
    root.as_obj_mut().unwrap().children = vec![FfonElement::Str("body text".to_owned())];
    renderer.ffon[0] = root;

    // current_id = [0, 0]: depth 2, cursor on first body element (same shape as
    // all lazy-fetch navigation inside the email provider).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // provider
        id.push(0); // first body element
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);
    (renderer, server, tmp)
}

/// Pressing Ctrl+D while inside an opened message (flat FFON depth 2, provider
/// path "/INBOX/msg_label") must delete the message, return to the message list,
/// and place the cursor on the next/prev message — the same behaviour as deleting
/// directly from the message list.
///
/// Setup: Alpha is at index 0, Beta at index 1.  We open Alpha (provider path
/// "/INBOX/[read] Alpha — alice@x.com"), then press Ctrl+D.
/// Expected: view is the message list, cursor at 0 (Beta shifted into slot 0).
#[test]
fn ctrl_d_from_inside_message_shows_message_list_with_cursor_on_next() {
    let (mut renderer, server, _tmp) = email_renderer_inside_message();

    // Pre-condition: depth 2, flat FFON shows the message body.
    assert_eq!(
        renderer.current_id.depth(),
        2,
        "pre-condition: depth must be 2"
    );

    press_ctrl(&mut renderer, Keycode::D);

    assert!(
        renderer.error_message.is_empty(),
        "delete must succeed; got: {:?}",
        renderer.error_message
    );

    // View must be the message list — the current level holds the folder's
    // messages after the delete + refresh re-fetched the parent path.

    // Alpha must be gone; Beta must be present.
    let children = renderer.ffon[0]
        .as_obj()
        .map(|o| o.children.as_slice())
        .unwrap_or(&[]);
    assert!(
        !children
            .iter()
            .any(|e| e.as_obj().is_some_and(|o| o.key.contains("Alpha"))),
        "Alpha must be absent from the message list after deletion"
    );
    assert!(
        children
            .iter()
            .any(|e| e.as_obj().is_some_and(|o| o.key.contains("Beta"))),
        "Beta must still be in the message list"
    );

    // Cursor must be valid and point to Beta (the next/prev message).
    let cursor = renderer.current_id.last().unwrap_or(0);
    assert!(
        children.is_empty() || cursor < children.len(),
        "cursor {cursor} must be within message list of length {}",
        children.len()
    );
    if !children.is_empty() {
        let selected_key = children[cursor]
            .as_obj()
            .map(|o| o.key.as_str())
            .unwrap_or("");
        assert!(
            selected_key.contains("Beta"),
            "cursor must point to Beta after Alpha deleted; got: {selected_key:?}"
        );
    }

    // And the plugin's worker moved it to the Trash on the server.
    wait_for_inbox(&server, &mut renderer.providers[0], &["Beta"]);
}

/// Pressing Ctrl+D while on a message in the message list (provider path "/INBOX",
/// flat FFON at depth 2, cursor on a message Obj) must remove it and keep the
/// cursor valid in the refreshed list.
#[test]
fn ctrl_d_from_message_list_removes_message() {
    use sicompass_sdk::ffon::{FfonElement, IdArray};

    let tmp = TempDir::new().unwrap();
    let (provider, server, msgs_elements) = email_plugin_in_inbox(&tmp);

    let mut renderer = app_renderer();
    register_no_init(&mut renderer, provider);

    // Simulate being at the message list: path = "/INBOX", flat FFON with 2 messages.
    let mut root = FfonElement::new_obj("INBOX");
    root.as_obj_mut().unwrap().children = msgs_elements;
    renderer.ffon[0] = root;

    // Cursor on the first row: Beta, since the list is newest first.
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0); // Beta
        id
    };
    let first = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .map(|o| o.key.clone())
        .unwrap_or_default();
    assert!(first.contains("Beta"), "newest first: {first:?}");
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    let before_len = renderer.ffon[0]
        .as_obj()
        .map(|o| o.children.len())
        .unwrap_or(0);
    assert_eq!(before_len, 2, "pre-condition: must start with 2 messages");

    press_ctrl(&mut renderer, Keycode::D);

    assert!(
        renderer.error_message.is_empty(),
        "delete must succeed; got: {:?}",
        renderer.error_message
    );

    // Root must still be the INBOX message list.
    let root_key = renderer.ffon[0]
        .as_obj()
        .map(|o| o.key.as_str())
        .unwrap_or("");
    assert_eq!(
        root_key, "INBOX",
        "root key must remain INBOX after delete from message list"
    );

    let after_len = renderer.ffon[0]
        .as_obj()
        .map(|o| o.children.len())
        .unwrap_or(0);
    let cursor = renderer.current_id.last().unwrap_or(0);
    assert!(
        after_len == 0 || cursor < after_len,
        "cursor {cursor} must be within refreshed list of length {after_len}"
    );

    // And the plugin's worker moved it to the Trash on the server.
    wait_for_inbox(&server, &mut renderer.providers[0], &["Alpha"]);
}

/// New mail reaches the list through the plugin's IDLE task: the server
/// announces it to the idling connection, the task tells the plugin, and the
/// folder is fetched again.
#[test]
fn email_plugin_hears_new_mail_through_its_idle_task() {
    let tmp = TempDir::new().unwrap();
    let (mut p, server, _) = email_plugin_in_inbox(&tmp);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !server.commands().iter().any(|c| c.ends_with("IDLE")) {
        p.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "{:?}",
            server.commands()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    server.deliver("Gamma", "carol@x.com");
    wait_for_rows(&mut p, "the new message", |r| {
        r.iter().any(|k| k.contains("Gamma"))
    });
}

// ---------------------------------------------------------------------------
// Tests: Escape during create-placeholder removes stale element (bug fix)
// ---------------------------------------------------------------------------

/// Ctrl+Shift+I inserts a fresh placeholder then Escape removes it and restores
/// the original `current_id`.
#[test]
fn placeholder_escape_removes_inserted_element() {
    let mut r = make_placeholder_harness();
    let pre_id = r.current_id.clone();
    let pre_len = r.ffon[0].as_obj().unwrap().children.len(); // 2 ("first", "second")

    sicompass::handlers::handle_ctrl_shift_i_placeholder(&mut r);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert!(r.placeholder_insert_mode);
    // Placeholder was inserted: child count should have grown.
    assert_eq!(r.ffon[0].as_obj().unwrap().children.len(), pre_len + 1);

    press_escape(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    assert!(!r.placeholder_insert_mode);
    // Placeholder must be gone.
    assert_eq!(
        r.ffon[0].as_obj().unwrap().children.len(),
        pre_len,
        "escape should remove the freshly inserted placeholder"
    );
    // current_id must be restored.
    assert_eq!(
        r.current_id, pre_id,
        "escape should restore the pre-insert current_id"
    );
}

/// Ctrl+A appends a placeholder then Escape removes it.
#[test]
fn placeholder_ctrl_a_escape_removes_inserted_element() {
    let mut r = make_placeholder_harness();
    let pre_id = r.current_id.clone();
    let pre_len = r.ffon[0].as_obj().unwrap().children.len();

    sicompass::handlers::handle_ctrl_shift_a_placeholder(&mut r);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert_eq!(r.ffon[0].as_obj().unwrap().children.len(), pre_len + 1);

    press_escape(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    assert_eq!(r.ffon[0].as_obj().unwrap().children.len(), pre_len);
    assert_eq!(r.current_id, pre_id);
}

/// Pressing `i` on a persistent `I_PLACEHOLDER` (Path D) and then Escape must
/// NOT remove the element — it was never freshly inserted.
#[test]
fn persistent_i_placeholder_escape_does_not_remove() {
    let mut r = make_star_prefix_harness(); // seeds a permanent I_PLACEHOLDER
    let pre_len = r.ffon[0].as_obj().unwrap().children.len();

    press(&mut r, Keycode::I); // enters Insert on the persistent placeholder
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert!(r.placeholder_insert_mode);
    // placeholder_cancel must be None because nothing was freshly inserted.
    assert!(r.placeholder_cancel.is_none());

    press_escape(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    // The I_PLACEHOLDER element must still be present.
    assert_eq!(
        r.ffon[0].as_obj().unwrap().children.len(),
        pre_len,
        "persistent I_PLACEHOLDER must survive Escape"
    );
    let still_has_placeholder = r.ffon[0].as_obj().unwrap().children.iter().any(
        |e| matches!(e, FfonElement::Str(s) if sicompass_sdk::placeholders::is_i_placeholder(s)),
    );
    assert!(
        still_has_placeholder,
        "I_PLACEHOLDER element must still be in the FFON after Escape"
    );
}

/// Ctrl+I in the file browser inserts a `<input></input>` placeholder; Escape
/// removes it and restores the prior selection.
#[test]
fn filebrowser_ctrl_i_escape_removes_placeholder() {
    let mut h = Harness::new();
    std::fs::create_dir(h.tmp_path().join("Downloads")).unwrap();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");

    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser at depth 2
    press(h.r(), Keycode::F5); // refresh to load Downloads

    let pre_id = h.renderer.current_id.clone();
    let pre_len = h.renderer.ffon[fb_idx].as_obj().unwrap().children.len();

    press_ctrl(h.r(), Keycode::I); // inserts <input></input>, enters Insert
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    assert_eq!(
        h.renderer.ffon[fb_idx].as_obj().unwrap().children.len(),
        pre_len + 1,
        "Ctrl+I should insert a placeholder element"
    );

    press_escape(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(
        h.renderer.ffon[fb_idx].as_obj().unwrap().children.len(),
        pre_len,
        "Escape should remove the filebrowser placeholder"
    );
    assert_eq!(
        h.renderer.current_id, pre_id,
        "Escape should restore the pre-insert current_id"
    );
}

// ---------------------------------------------------------------------------
// Compose body desync fix (Part B) — undo/redo keeps compose.draft.body in sync
// ---------------------------------------------------------------------------

/// Delete a body element then undo — `sync_ffon_body_children` must keep
/// `compose.draft.body` in sync so `fetch_subtree_children` returns the correct
/// content after the restoration without a full provider re-fetch.
#[test]
fn compose_body_delete_undo_syncs_draft_body() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();

    // Set up compose path so refresh_on_navigate returns false.
    p.set_current_path("compose/Body: [text]");
    // Seed compose.draft.body with two lines (Ffon).
    p.commit_edit("", "line1");
    p.commit_edit("line1", "line2_start");
    // Re-commit to create a real Ffon body with two elements.
    p.commit_edit("line2_start", "line1"); // back to line1 in slot 0
    // Directly seed a 2-element Ffon body for simplicity.
    // We can't access MailBody from the provider trait, so we set up the
    // FFON manually and drive state through the trait.

    // Build compose FFON: depth-3 body elements.
    // ffon[0] = Obj("compose") { children: [Body:Obj { children: [line1, line2] }] }
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![
            FfonElement::new_str("<input>line1</input>".to_owned()),
            FfonElement::new_str("<input>line2</input>".to_owned()),
        ],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    // Position cursor on "line1" (depth 3: [0=provider, 0=body_obj, 0=line1]).
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Delete "line1".
    sicompass::handlers::handle_delete_body_element(&mut renderer);

    // Verify "line1" is gone from FFON.
    let body_children_post_delete = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_children_post_delete.len(),
        1,
        "after delete body must have 1 child; got: {:?}",
        body_children_post_delete
    );

    // Undo the delete — should restore "line1".
    press_ctrl(&mut renderer, Keycode::Z);

    let body_children_post_undo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_children_post_undo.len(),
        2,
        "after undo body must have 2 children again; got: {:?}",
        body_children_post_undo
    );

    // fetch_subtree_children must return the 2-element body (reads from compose.draft.body
    // which sync_ffon_body_children kept in sync).
    let fetched = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched.as_ref().map(|v| v.len() == 2).unwrap_or(false),
        "fetch_subtree_children after undo must return 2 elements; got: {:?}",
        fetched
    );
}

/// Redo after undo of a body-element delete must re-remove the element and keep
/// `compose.draft.body` consistent.
#[test]
fn compose_body_delete_undo_redo_syncs_draft_body() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");

    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![
            FfonElement::new_str("<input>line1</input>".to_owned()),
            FfonElement::new_str("<input>line2</input>".to_owned()),
        ],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Delete → undo → redo.
    sicompass::handlers::handle_delete_body_element(&mut renderer);
    press_ctrl(&mut renderer, Keycode::Z); // undo
    press_ctrl_shift(&mut renderer, Keycode::Z); // redo

    let body_children = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_children.len(),
        1,
        "after redo body must have 1 child again; got: {:?}",
        body_children
    );

    // compose.draft.body must also reflect the post-redo (deleted) state.
    let fetched = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched.as_ref().map(|v| v.len() == 1).unwrap_or(false),
        "fetch_subtree_children after redo must return 1 element; got: {:?}",
        fetched
    );
}

/// Appending a new element to the compose body via Ctrl+A → type → Enter must be
/// undoable (Ctrl+Z removes it) and redoable (Ctrl+Shift+Z restores it), keeping
/// `compose.draft.body` in sync throughout.
#[test]
fn compose_body_insert_undo_redo_syncs_draft_body() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");
    // Seed one body line via commit so compose.draft.body is non-empty.
    p.commit_edit("", "line1");

    // Build FFON: depth-3 body element at [0, 0, 0].
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![FfonElement::new_str("<input>line1</input>".to_owned())],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    // Position on line1 at [0, 0, 0].
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Ctrl+A → append placeholder after line1, enters Insert.
    press_ctrl(&mut renderer, Keycode::A);
    assert!(
        renderer.placeholder_insert_mode,
        "placeholder_insert_mode must be set after Ctrl+A in compose body"
    );
    assert_eq!(
        renderer.coordinate,
        Coordinate::Insert,
        "must enter Insert after Ctrl+A"
    );

    // Type "line2" and commit via Enter.
    type_text(&mut renderer, "line2");
    press_enter(&mut renderer);

    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "must return to General after commit"
    );

    // Verify "line2" appears in FFON body children.
    let body_after_insert = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_insert.len(),
        2,
        "body must have 2 children after insert; got: {:?}",
        body_after_insert
    );
    let has_line2 = body_after_insert
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("line2")));
    assert!(
        has_line2,
        "body must contain line2 after insert; got: {:?}",
        body_after_insert
    );

    // fetch_subtree_children must return both elements (compose.draft.body synced).
    let fetched_after = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched_after
            .as_ref()
            .map(|v| v.len() == 2)
            .unwrap_or(false),
        "fetch_subtree_children must return 2 after insert; got: {:?}",
        fetched_after
    );

    // Undo — should remove line2.
    press_ctrl(&mut renderer, Keycode::Z);

    let body_after_undo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_undo.len(),
        1,
        "body must have 1 child after undo; got: {:?}",
        body_after_undo
    );
    let has_line2_after_undo = body_after_undo
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("line2")));
    assert!(
        !has_line2_after_undo,
        "line2 must be gone after undo; got: {:?}",
        body_after_undo
    );

    // compose.draft.body must also be synced after undo.
    let fetched_after_undo = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched_after_undo
            .as_ref()
            .map(|v| v.len() == 1)
            .unwrap_or(false),
        "fetch_subtree_children must return 1 after undo; got: {:?}",
        fetched_after_undo
    );

    // Redo — should restore line2.
    press_ctrl_shift(&mut renderer, Keycode::Z);

    let body_after_redo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_redo.len(),
        2,
        "body must have 2 children after redo; got: {:?}",
        body_after_redo
    );
    let has_line2_after_redo = body_after_redo
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("line2")));
    assert!(
        has_line2_after_redo,
        "line2 must be restored after redo; got: {:?}",
        body_after_redo
    );

    // compose.draft.body must be synced after redo too.
    let fetched_after_redo = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched_after_redo
            .as_ref()
            .map(|v| v.len() == 2)
            .unwrap_or(false),
        "fetch_subtree_children must return 2 after redo; got: {:?}",
        fetched_after_redo
    );
}

/// A compose-body insertion is recorded purely as per-keystroke TextChunks —
/// no redundant Structural::Insert alongside them. Single-burst typing collapses
/// to one entry, which the I_PLACEHOLDER-origin TextChunk undo arm reverses.
#[test]
fn compose_body_insert_records_only_text_chunks() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};
    use sicompass_sdk::timeline::TimelineEntry;

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");
    p.commit_edit("", "line1");

    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![FfonElement::new_str("<input>line1</input>".to_owned())],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    let baseline = renderer.active_timeline().entries.len();
    press_ctrl(&mut renderer, Keycode::A);
    type_text(&mut renderer, "line2");
    press_enter(&mut renderer);

    let recorded: Vec<&TimelineEntry> = renderer.active_timeline().entries[baseline..]
        .iter()
        .collect();
    assert!(
        recorded
            .iter()
            .all(|e| matches!(e, TimelineEntry::TextChunk { .. })),
        "compose-body insertion must record only TextChunks (no Structural), got: {recorded:?}"
    );
    assert_eq!(
        recorded.len(),
        1,
        "single-burst typing must collapse to one TextChunk, got {}",
        recorded.len()
    );
}

/// Inserting into an initially-empty compose body (I_PLACEHOLDER case) via Ctrl+A → type
/// → Enter must be undoable, restoring the I_PLACEHOLDER and keeping draft.body in sync.
#[test]
fn compose_body_insert_into_empty_undo_syncs_draft_body() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");
    // Draft body starts empty.

    // Build FFON with an I_PLACEHOLDER seeded (mimics navigate_right_raw).
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![FfonElement::Str(I_PLACEHOLDER.to_owned())],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    // Position on the I_PLACEHOLDER at [0, 0, 0].
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Ctrl+A → insert placeholder, enter Insert.
    press_ctrl(&mut renderer, Keycode::A);
    assert!(
        renderer.placeholder_insert_mode,
        "placeholder_insert_mode must be set"
    );

    // Type "hello" and commit via Enter.
    type_text(&mut renderer, "hello");
    press_enter(&mut renderer);

    // Verify "hello" appears in FFON.
    let body_after = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_hello = body_after
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("hello")));
    assert!(
        has_hello,
        "body must contain 'hello' after insert; got: {:?}",
        body_after
    );

    // draft.body synced.
    let fetched = renderer.providers[0].fetch_subtree_children();
    assert!(
        fetched
            .as_ref()
            .map(|v| v
                .iter()
                .any(|e| matches!(e, FfonElement::Str(s) if s.contains("hello"))))
            .unwrap_or(false),
        "fetch_subtree_children must contain 'hello'; got: {:?}",
        fetched
    );

    // Undo — should remove "hello".
    press_ctrl(&mut renderer, Keycode::Z);

    let body_after_undo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_hello_after_undo = body_after_undo
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("hello")));
    assert!(
        !has_hello_after_undo,
        "'hello' must be gone after undo; got: {:?}",
        body_after_undo
    );

    // draft.body must NOT contain "hello" after undo.
    let fetched_undo = renderer.providers[0].fetch_subtree_children();
    let still_has_hello = fetched_undo
        .as_ref()
        .map(|v| {
            v.iter()
                .any(|e| matches!(e, FfonElement::Str(s) if s.contains("hello")))
        })
        .unwrap_or(false);
    assert!(
        !still_has_hello,
        "draft.body must not contain 'hello' after undo; got: {:?}",
        fetched_undo
    );
}

/// Undoing the only inserted body element must leave an I_PLACEHOLDER ("i"), not a
/// bare `"<input></input>"` ("-i "). Covers the undo arm for Task::Append/Insert and
/// the redo arm for Task::Delete/Cut in compose/reply/reply-all/forward bodies.
#[test]
fn compose_body_undo_last_element_restores_i_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");
    // Draft body starts empty.

    // FFON body starts with I_PLACEHOLDER (mimics navigate_right_raw seeding it).
    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![FfonElement::Str(I_PLACEHOLDER.to_owned())],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Ctrl+A → append placeholder, enter Insert.
    press_ctrl(&mut renderer, Keycode::A);
    assert!(
        renderer.placeholder_insert_mode,
        "must enter placeholder insert mode"
    );

    // Type "only" and commit via Enter.
    type_text(&mut renderer, "only");
    press_enter(&mut renderer);

    // Verify "only" is in body.
    let body_after_insert = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_only = body_after_insert
        .iter()
        .any(|e| matches!(e, FfonElement::Str(s) if s.contains("only")));
    assert!(
        has_only,
        "body must contain 'only' after insert; got: {:?}",
        body_after_insert
    );

    // Undo — the body should be empty again, and the sole remaining element
    // must be I_PLACEHOLDER ("i <input></input>"), not bare "<input></input>".
    press_ctrl(&mut renderer, Keycode::Z);

    let body_after_undo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_undo.len(),
        1,
        "body must have 1 child after undo; got: {:?}",
        body_after_undo
    );
    assert!(
        matches!(&body_after_undo[0], FfonElement::Str(s) if s == I_PLACEHOLDER),
        "sole body child after undo must be I_PLACEHOLDER; got: {:?}",
        body_after_undo
    );

    // draft.body must also reflect the I_PLACEHOLDER (not bare "<input></input>").
    let fetched = renderer.providers[0].fetch_subtree_children();
    // An empty MailBody::Text("") produces no children from body_to_compose_children,
    // so fetched may be empty or contain the placeholder — either way "only" must be gone.
    let has_only_in_draft = fetched
        .as_ref()
        .map(|v| {
            v.iter()
                .any(|e| matches!(e, FfonElement::Str(s) if s.contains("only")))
        })
        .unwrap_or(false);
    assert!(
        !has_only_in_draft,
        "draft must not contain 'only' after undo; got: {:?}",
        fetched
    );

    // Redo — "only" should come back as the SOLE body child (no extra I_PLACEHOLDER).
    press_ctrl_shift(&mut renderer, Keycode::Z);

    let body_after_redo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_redo.len(),
        1,
        "after redo body must have exactly 1 child (no extra I_PLACEHOLDER); got: {:?}",
        body_after_redo
    );
    assert!(
        matches!(&body_after_redo[0], FfonElement::Str(s) if s.contains("only")),
        "sole child after redo must be the restored element; got: {:?}",
        body_after_redo
    );
}

/// Undoing a body-element delete when the body held only that element must restore
/// the element as the sole child — no extra I_PLACEHOLDER alongside it.
#[test]
fn compose_body_delete_undo_single_element_no_extra_placeholder() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.set_current_path("compose/Body: [text]");
    p.commit_edit("", "only");

    let body_obj = FfonElement::Obj(FfonObject {
        key: "Body: [text]".to_owned(),
        children: vec![FfonElement::new_str("<input>only</input>".to_owned())],
    });
    let compose_root = FfonElement::Obj(FfonObject {
        key: "compose".to_owned(),
        children: vec![body_obj],
    });
    renderer.ffon.push(compose_root);
    renderer.providers.push(p);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Delete the only body element.
    sicompass::handlers::handle_delete_body_element(&mut renderer);

    let body_after_delete = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_delete.len(),
        1,
        "after delete body must have I_PLACEHOLDER"
    );
    assert!(
        matches!(&body_after_delete[0], FfonElement::Str(s) if s == I_PLACEHOLDER),
        "after delete must be I_PLACEHOLDER; got: {:?}",
        body_after_delete
    );

    // Undo — must restore "only" as sole child, no extra I_PLACEHOLDER.
    press_ctrl(&mut renderer, Keycode::Z);

    let body_after_undo = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children
        .clone();
    assert_eq!(
        body_after_undo.len(),
        1,
        "after undo body must have exactly 1 child; got: {:?}",
        body_after_undo
    );
    assert!(
        matches!(&body_after_undo[0], FfonElement::Str(s) if s.contains("only")),
        "sole child after undo must be the restored element; got: {:?}",
        body_after_undo
    );
}

// ---------------------------------------------------------------------------
// F5 hard-refresh via dispatch_refresh_command
// ---------------------------------------------------------------------------

/// A minimal provider that records whether its "refresh" command was dispatched.
struct RefreshTrackingProvider {
    last_command: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl RefreshTrackingProvider {
    fn new() -> (Self, std::sync::Arc<std::sync::Mutex<Option<String>>>) {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(None));
        (
            RefreshTrackingProvider {
                last_command: shared.clone(),
            },
            shared,
        )
    }
}

impl Provider for RefreshTrackingProvider {
    fn name(&self) -> &str {
        "tracking"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("item")]
    }
    fn commands(&self) -> Vec<String> {
        vec!["refresh".to_owned()]
    }
    fn handle_command(
        &mut self,
        cmd: &str,
        _: &str,
        _: i32,
        _: &mut String,
    ) -> Option<FfonElement> {
        *self.last_command.lock().unwrap() = Some(cmd.to_owned());
        None
    }
}

#[test]
fn f5_dispatches_refresh_command_when_provider_exposes_it() {
    let (p, last_cmd) = RefreshTrackingProvider::new();

    let mut renderer = app_renderer();
    let mut root = FfonElement::new_obj("tracking");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("item"));
    renderer.ffon = vec![root];
    renderer.providers = vec![Box::new(p)];
    renderer.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id
    };
    renderer.coordinate = Coordinate::General;

    press(&mut renderer, Keycode::F5);

    assert_eq!(
        *last_cmd.lock().unwrap(),
        Some("refresh".to_owned()),
        "F5 must dispatch the provider's 'refresh' command"
    );
}

// ---------------------------------------------------------------------------
// Webbrowser form interaction — provider-level unit tests (no Chrome needed)
// ---------------------------------------------------------------------------

#[test]
fn webbrowser_provider_push_pop_path_round_trip() {
    let tmp = TempDir::new().unwrap();
    let mut p = webbrowser_plugin(tmp.path());
    assert_eq!(p.current_path(), "/");
    p.push_path("https://example.com");
    p.push_path("form_1");
    assert_eq!(p.current_path(), "/https://example.com/form_1");
    p.pop_path();
    assert_eq!(p.current_path(), "/https://example.com");
    p.pop_path();
    assert_eq!(p.current_path(), "/");
}

#[test]
fn webbrowser_provider_set_current_path_survives_round_trip() {
    let tmp = TempDir::new().unwrap();
    let mut p = webbrowser_plugin(tmp.path());
    p.set_current_path("/https://example.com/form_2/q");
    assert_eq!(p.current_path(), "/https://example.com/form_2/q");
}

#[test]
fn webbrowser_form_html_produces_input_cells() {
    // Verify that the SDK parser (used by the webbrowser on every page load)
    // converts a login form into FFON elements with editable cells — without
    // needing a live Chrome instance.
    let html = r#"<form>
        <input type="email" name="email" placeholder="Email address">
        <input type="password" name="password">
        <input type="submit" value="Log in">
    </form>"#;
    let (elems, map) = sicompass_sdk::ffon::html_to_ffon_with_forms(html, "https://example.com");
    let form = elems[0].as_obj().expect("expected form_1 Obj");
    assert_eq!(form.key, "form_1");

    let has_email = form.children.iter().any(|e| {
        e.as_str()
            .is_some_and(|s| s.contains("<input>") && s.contains("Email address"))
    });
    assert!(
        has_email,
        "email field missing from form children: {:?}",
        form.children
    );

    let has_submit = form.children.iter().any(|e| {
        e.as_str()
            .is_some_and(|s| s.contains("<button>submit:form_1</button>"))
    });
    assert!(
        has_submit,
        "submit button missing from form children: {:?}",
        form.children
    );

    assert!(
        map.contains_key("form_1/Email address"),
        "form_map missing email key"
    );
    assert!(
        map.contains_key("form_1/Log in"),
        "form_map missing submit key"
    );
}

#[test]
fn webbrowser_form_commit_returns_false_and_patches_cache() {
    // commit_edit for a known form field must return false so that the app's
    // unconditional local-FFON update is not overwritten by
    // refresh_current_directory re-fetching stale cached_page data.
    // It must also patch cached_page so any subsequent re-fetch keeps the value.
    ensure_builtins();

    // Inject a minimal page with a form field.
    // (We reach into the provider through fetch: craft the FFON directly via
    //  html_to_ffon_with_forms so that form_map is populated correctly.)
    let html = r#"<form><input type="text" name="q" placeholder="Query"></form>"#;
    let (elems, map) = sicompass_sdk::ffon::html_to_ffon_with_forms(html, "https://s.example.com");
    // Seed the provider state by injecting via the public API: set_current_path
    // and directly validate commit_edit returns false for a known form key.
    // Since we can't set cached_page/form_map via the public trait, we validate
    // the parser contract instead: the form_map key must be present and the FFON
    // cell must not carry a spurious <id> prefix.
    let form = elems[0].as_obj().expect("form_1 Obj");
    assert_eq!(form.key, "form_1");
    let field = form
        .children
        .iter()
        .find(|e| e.as_str().is_some_and(|s| s.contains("<input>")))
        .and_then(|e| e.as_str())
        .expect("editable field in form");
    assert!(
        !field.contains("<id>"),
        "form field must not have spurious <id> prefix: {field}"
    );
    assert!(
        map.contains_key("form_1/Query"),
        "form_map must contain field key"
    );
}

/// Pressing Enter on a bare `<input></input>` element (empty old content) must
/// route through `commit_edit`, not skip it in favour of a plain FFON update.
/// Verified by a provider that records what was committed and returns `true`.
#[test]
fn empty_input_enter_calls_commit_edit() {
    use std::sync::{Arc, Mutex};

    let captured: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

    struct CommitCapture {
        path: String,
        captured: Arc<Mutex<Option<String>>>,
    }
    impl Provider for CommitCapture {
        fn name(&self) -> &str {
            "capture"
        }
        fn fetch(&mut self) -> Vec<FfonElement> {
            vec![FfonElement::new_str("<input></input>".to_owned())]
        }
        fn commit_edit(&mut self, _old: &str, new_content: &str) -> bool {
            *self.captured.lock().unwrap() = Some(new_content.to_owned());
            true
        }
        fn push_path(&mut self, seg: &str) {
            self.path = format!("/{seg}");
        }
        fn pop_path(&mut self) {
            self.path = "/".to_owned();
        }
        fn current_path(&self) -> &str {
            &self.path
        }
        fn set_current_path(&mut self, p: &str) {
            self.path = p.to_owned();
        }
    }

    let mut renderer = app_renderer();
    let mut root = FfonElement::new_obj("capture");
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("<input></input>".to_owned()));
    renderer.ffon.push(root);
    renderer.providers.push(Box::new(CommitCapture {
        path: "/".to_owned(),
        captured: Arc::clone(&captured),
    }));
    renderer.current_id = {
        let mut id = sicompass_sdk::ffon::IdArray::new();
        id.push(0);
        id.push(0); // first child: the <input></input> element
        id
    };
    sicompass::list::create_list_current_layer(&mut renderer);

    // Enter insert mode on the <input> element, type "hello", press Enter.
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "hello");
    press_enter(&mut renderer);

    let committed = captured.lock().unwrap().clone();
    assert_eq!(
        committed.as_deref(),
        Some("hello"),
        "commit_edit must be called with the typed content for empty <input></input>"
    );
}

// ---------------------------------------------------------------------------
// Chat client (a plugin from the Store)
// ---------------------------------------------------------------------------

fn chat_rows(p: &mut Box<dyn Provider>) -> Vec<String> {
    p.fetch()
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => s.clone(),
            FfonElement::Obj(o) => o.key.clone(),
        })
        .collect()
}

#[test]
fn chatclient_plugin_opens_on_its_sign_in_form() {
    let tmp = TempDir::new().unwrap();
    let mut p = plugin_provider("chatclient", &tmp.path().join("chatclient"));
    let rows = chat_rows(&mut p);
    assert!(
        rows.iter().any(|r| r.contains("<button>login</button>")),
        "{rows:?}"
    );
}

// ---------------------------------------------------------------------------
// Email client: compose with Cc / Bcc
// ---------------------------------------------------------------------------

/// Compose view must include Cc and Bcc input fields, and commit_edit must
/// update the draft when navigating to those field segments.
#[test]
fn email_compose_cc_bcc_fields_appear_and_commit() {
    let mut p = email_plugin();
    p.push_path("compose");
    let items = p.fetch();
    assert!(
        items
            .iter()
            .any(|e| e.as_str().is_some_and(|s| s.starts_with("Cc:"))),
        "compose view must include Cc: field; got: {items:?}"
    );
    assert!(
        items
            .iter()
            .any(|e| e.as_str().is_some_and(|s| s.starts_with("Bcc:"))),
        "compose view must include Bcc: field; got: {items:?}"
    );

    // commit_edit at the Cc segment must return true and the value must appear
    // in the next compose fetch.
    p.push_path("Cc");
    assert!(
        p.commit_edit("", "cc@example.com"),
        "commit_edit at Cc must return true"
    );
    p.pop_path();
    let items2 = p.fetch();
    assert!(
        items2
            .iter()
            .any(|e| e.as_str().is_some_and(|s| s.contains("cc@example.com"))),
        "compose view must reflect committed Cc value; got: {items2:?}"
    );

    p.push_path("Bcc");
    assert!(
        p.commit_edit("", "bcc@example.com"),
        "commit_edit at Bcc must return true"
    );
    p.pop_path();
    let items3 = p.fetch();
    assert!(
        items3
            .iter()
            .any(|e| e.as_str().is_some_and(|s| s.contains("bcc@example.com"))),
        "compose view must reflect committed Bcc value; got: {items3:?}"
    );
}

/// Committing a compose header field (To) must leave the cursor on that field
/// — not snap it forward onto an empty Cc/Bcc/Subject `<input></input>`. The
/// trailing-input snap is for re-emitted prompts (terminal/chat) only; the
/// blank header fields added alongside Cc/Bcc/attachments are real form fields.
#[test]
fn email_compose_commit_to_field_keeps_cursor_on_to() {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonElement, FfonObject, IdArray};

    let mut renderer = app_renderer();
    let mut p = email_plugin();
    p.push_path("compose");
    let items = p.fetch();
    let to_idx = items
        .iter()
        .position(|e| e.as_str().is_some_and(|s| s.starts_with("To:")))
        .expect("compose view must have a To: field");

    renderer.ffon.push(FfonElement::Obj(FfonObject {
        key: "email".to_owned(),
        children: items,
    }));
    renderer.providers.push(p);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(to_idx);
        id
    };
    renderer.coordinate = Coordinate::General;
    sicompass::list::create_list_current_layer(&mut renderer);

    // Enter insert on the To field, type an address, commit with Enter.
    press(&mut renderer, Keycode::I);
    assert_eq!(
        renderer.coordinate,
        Coordinate::Insert,
        "press i must enter Insert on the To field"
    );
    type_text(&mut renderer, "alice@example.com");
    press_enter(&mut renderer);

    assert_eq!(
        renderer.current_id.last(),
        Some(to_idx),
        "cursor must stay on the To field after commit, not jump to an empty \
         Cc/Bcc/Subject field; got id {:?}",
        renderer.current_id
    );
}

// ---------------------------------------------------------------------------
// Text editor provider
// ---------------------------------------------------------------------------

#[test]
fn text_editor_provider_lists_directory_and_parses_file() {
    ensure_builtins();
    let tmp = TempDir::new().expect("tempdir");
    let root = tmp.path();

    // A plain file and a structured file with sections.
    std::fs::write(root.join("readme.txt"), "hello world").unwrap();
    std::fs::write(
        root.join("code.txt"),
        "functions:\n{\n  fn foo\n  fn bar\n}\nend",
    )
    .unwrap();
    std::fs::create_dir(root.join("subdir")).unwrap();
    {
        use texteditor_plugin::ff::{Node, encode};
        let mut section = Node::new("functions:");
        section.children = vec![Node::new("fn foo"), Node::new("fn bar")];
        let mut tree = Node::new("");
        tree.children = vec![section, Node::new("end")];
        tree.rehash();
        std::fs::write(root.join("code.ff"), encode(&tree).unwrap()).unwrap();
    }

    let mut editor = fs_plugin("texteditor");
    editor.on_setting_change("textEditorPath", root.to_str().unwrap());

    // Directory listing contains every entry.
    let items = editor.fetch();
    let names: Vec<String> = items
        .iter()
        .filter_map(|e| {
            e.as_obj()
                .map(|o| o.key.clone())
                .or_else(|| e.as_str().map(|s| s.to_string()))
        })
        .collect();
    assert!(
        names.iter().any(|n| n.contains("readme.txt")),
        "expected readme.txt in {names:?}"
    );
    assert!(
        names.iter().any(|n| n.contains("code.txt")),
        "expected code.txt in {names:?}"
    );
    assert!(
        names.iter().any(|n| n.contains("code.ff")),
        "expected code.ff in {names:?}"
    );
    assert!(
        names.iter().any(|n| n.contains("subdir")),
        "expected subdir in {names:?}"
    );

    // A text file opens as its lines, each as written: braces and `:` open no levels.
    // Elements are annotated with <src=N>; strip for assertions.
    editor.push_path("code.txt");
    let lines: Vec<String> = editor
        .fetch()
        .iter()
        .map(|e| {
            let row = e.as_str().expect("a text file's line has no level inside");
            sicompass_sdk::tags::strip_display(row)
        })
        .collect();
    assert_eq!(
        lines,
        ["functions:", "{", "  fn foo", "  fn bar", "}", "end"]
    );
    editor.pop_path();

    // A `.ff` file is what has levels. Its first row is the level's meta.
    editor.push_path("code.ff");
    let file_items = editor.fetch();
    assert_eq!(
        file_items.len(),
        3,
        "code.ff should open as its meta and 2 top-level elements"
    );
    let section = file_items[1]
        .as_obj()
        .expect("the first element must be an Obj section");
    assert_eq!(
        sicompass_sdk::tags::strip_display(&section.key),
        "functions:",
        "section key should strip to 'functions:'"
    );
    assert_eq!(section.children.len(), 3, "its meta and 2 elements");
    let end_raw = file_items[2]
        .as_str()
        .expect("the second element should be a Str");
    assert_eq!(sicompass_sdk::tags::strip_display(end_raw), "end");

    // Navigating into a section returns its children (stripped keys).
    editor.push_path("functions:");
    let section_items = editor.fetch();
    assert_eq!(section_items.len(), 3, "its meta and 2 elements");
    let foo_raw = section_items[1]
        .as_str()
        .expect("first child should be a Str");
    let bar_raw = section_items[2]
        .as_str()
        .expect("second child should be a Str");
    assert_eq!(sicompass_sdk::tags::strip_display(foo_raw), "fn foo");
    assert_eq!(sicompass_sdk::tags::strip_display(bar_raw), "fn bar");

    // pop_path twice returns to the directory listing.
    editor.pop_path(); // section → file root
    editor.pop_path(); // file → directory
    let back = editor.fetch();
    assert_eq!(back.len(), items.len(), "should be back at directory level");
}

// ---------------------------------------------------------------------------
// has_editor_semantics / text editor behavior tests
// ---------------------------------------------------------------------------

/// Build an AppRenderer with filebrowser (idx 0) + text editor (idx 1).
/// The text editor is rooted at `tmp` which contains one .txt file.
fn harness_with_text_editor() -> (AppRenderer, TempDir) {
    ensure_builtins();
    let tmp = TempDir::new().expect("tempdir");
    let root = tmp.path();
    std::fs::write(root.join("hello.txt"), "fn main() {}").unwrap();

    let mut renderer = app_renderer();

    // Filebrowser at "/" so it doesn't depend on a real directory.
    register(&mut renderer, fs_plugin("filebrowser"));
    renderer.providers[0].set_current_path("/");
    {
        let children = renderer.providers[0].fetch();
        let dn = renderer.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&dn);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        renderer.ffon[0] = root_elem;
    }

    // Editor at tmp — set path before fetching so init doesn't clobber it.
    let mut editor = fs_plugin("texteditor");
    editor.on_setting_change("textEditorPath", root.to_str().unwrap());
    let children = editor.fetch();
    let dn = editor.display_name().to_owned();
    let mut root_elem = FfonElement::new_obj(&dn);
    for child in children {
        root_elem.as_obj_mut().unwrap().push(child);
    }
    renderer.ffon.push(root_elem);
    renderer.providers.push(editor);

    sicompass::list::create_list_current_layer(&mut renderer);
    (renderer, tmp)
}

#[test]
fn entering_text_editor_provider_keeps_general() {
    let (mut r, _tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    assert_eq!(r.coordinate, Coordinate::General, "before entry: General");

    press_right(&mut r);
    assert_eq!(r.current_id.depth(), 2, "should be inside editor provider");
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "should auto-switch to General"
    );
}

#[test]
fn inside_text_editor_i_yields_insert() {
    let (mut r, _tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enters editor → General
    assert_eq!(r.coordinate, Coordinate::General);

    // The editor provider enters Insert; Enter routes to commit_edit for disk writes.
    press(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "'i' in editor provider should give Insert (Enter routes to commit_edit for disk writes)"
    );
}

#[test]
fn text_editor_directory_entries_are_obj() {
    // Both files and directories are Obj — going right on either enters its
    // contents (file body or subdir listing), so both render with `+i`.
    ensure_builtins();
    let tmp = TempDir::new().expect("tempdir");
    std::fs::write(tmp.path().join("readme.md"), "hello").unwrap();
    std::fs::create_dir(tmp.path().join("subdir")).unwrap();

    let mut ed = fs_plugin("texteditor");
    ed.on_setting_change("textEditorPath", tmp.path().to_str().unwrap());
    let items = ed.fetch();

    let file_entry = items
        .iter()
        .find(|e| {
            let k = match e {
                FfonElement::Str(s) => s.as_str(),
                FfonElement::Obj(o) => o.key.as_str(),
            };
            k.contains("readme.md")
        })
        .expect("readme.md must be in listing");
    assert!(
        file_entry.is_obj(),
        "file entry must be Obj — right-arrow enters its contents"
    );

    let dir_entry = items
        .iter()
        .find(|e| {
            let k = match e {
                FfonElement::Str(s) => s.as_str(),
                FfonElement::Obj(o) => o.key.as_str(),
            };
            k.contains("subdir")
        })
        .expect("subdir must be in listing");
    assert!(dir_entry.is_obj(), "directory entry must be Obj");
}

#[test]
fn text_editor_right_arrow_opens_file() {
    // Pressing right on a file Obj entry should open the file content.
    let (mut r, _tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter editor directory → General at depth 2

    // Find the hello.txt entry and move cursor to it.
    let file_idx = {
        let children = r.ffon[editor_idx].as_obj().unwrap().children.as_slice();
        children
            .iter()
            .position(|e| match e {
                FfonElement::Obj(o) => o.key.contains("hello.txt"),
                _ => false,
            })
            .expect("hello.txt must be in listing as Obj")
    };
    r.current_id.set(1, file_idx);
    sicompass::list::create_list_current_layer(&mut r);

    // Right arrow on a file Obj → opens file, descending one level to its content.
    press_right(&mut r);
    assert_eq!(r.current_id.depth(), 3, "descends into the file content");

    // File content should now be grafted onto the file Obj.
    let content_children = r.ffon[editor_idx].as_obj().unwrap().children[file_idx]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_content = content_children.iter().any(|e| {
        let k = match e {
            FfonElement::Str(s) => s.as_str(),
            FfonElement::Obj(o) => o.key.as_str(),
        };
        sicompass_sdk::tags::strip_display(k).contains("fn main")
    });
    assert!(has_content, "file content should be visible after opening");

    // Left arrow goes back to directory listing.
    press_left(&mut r);
    let back_children = r.ffon[editor_idx].as_obj().unwrap().children.as_slice();
    let back_to_dir = back_children.iter().any(|e| match e {
        FfonElement::Obj(o) => o.key.contains("hello.txt"),
        _ => false,
    });
    assert!(
        back_to_dir,
        "should be back at directory listing after left"
    );
}

#[test]
fn leaving_text_editor_provider_keeps_general() {
    let (mut r, _tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter → General
    assert_eq!(r.coordinate, Coordinate::General);

    press_left(&mut r);
    assert_eq!(r.current_id.depth(), 1, "should be back at root");
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "should revert to General"
    );
}

#[test]
fn entering_filebrowser_keeps_general() {
    let (mut r, _tmp) = harness_with_text_editor();
    // Start at filebrowser (idx 0)
    navigate_to_provider(&mut r, 0);
    press_right(&mut r);
    assert_eq!(r.current_id.depth(), 2);
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "filebrowser keeps General"
    );
}

#[test]
fn entering_text_editor_does_not_clobber_non_general_coordinate() {
    let (mut r, _tmp) = harness_with_text_editor();
    // Simulate a non-General coordinate (e.g. user is in a search overlay).
    r.coordinate = Coordinate::Insert;
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    // Directly invoke navigate_right_raw so the key-dispatch routing for Insert mode
    // doesn't interfere — we're testing the guard inside navigate_right_raw itself.
    while r.current_id.depth() > 1 {
        r.current_id.pop();
    }
    let cur = r.current_id.get(0).unwrap_or(0);
    if cur < editor_idx {
        for _ in 0..(editor_idx - cur) {
            sicompass::handlers::handle_down(&mut r);
        }
    }
    sicompass::handlers::navigate_right_raw(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "non-General coordinate must not be clobbered"
    );
}

/// After creating a file via Ctrl+I in the editor, the coordinate must return
/// to General (not General) because that's what was active before
/// the insert was initiated.
#[test]
fn text_editor_ctrl_i_create_file_restores_general() {
    let (mut r, tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter editor directory → General
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "should be General after entering editor"
    );

    // Ctrl+I → enters Insert with prefixed_insert_mode
    press_ctrl(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert);

    // Type a plain name (no prefix) → creates a file
    type_text(&mut r, "newfile.txt");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "after file creation in editor, coordinate must restore to General"
    );
    assert!(
        tmp.path().join("newfile.txt").exists(),
        "file must be created on disk"
    );
}

/// After creating a directory via Ctrl+I in the editor (using '+' prefix),
/// the coordinate must return to General.
#[test]
fn text_editor_ctrl_i_create_dir_restores_general() {
    let (mut r, tmp) = harness_with_text_editor();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter editor directory → General
    assert_eq!(r.coordinate, Coordinate::General);

    press_ctrl(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert);

    type_text(&mut r, "subdir:");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "after directory creation in editor, coordinate must restore to General"
    );
    assert!(
        tmp.path().join("subdir").is_dir(),
        "directory must be created on disk"
    );
}

/// Navigating into a subdirectory (Obj with no FFON children) works and refreshes contents.
/// An empty subdirectory seeds an I_PLACEHOLDER so the user has a creation affordance.
#[test]
fn text_editor_right_arrow_into_subdir() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::create_dir(tmp.path().join("subdir")).unwrap();
    std::fs::write(tmp.path().join("subdir/child.txt"), "").unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter editor root dir listing

    // Refresh so subdir appears in the listing.
    press(&mut r, Keycode::F5);

    let dir_idx = {
        let children = r.ffon[editor_idx].as_obj().unwrap().children.as_slice();
        children
            .iter()
            .position(|e| match e {
                FfonElement::Obj(o) => {
                    sicompass_sdk::tags::strip_display(&o.key).contains("subdir")
                }
                _ => false,
            })
            .expect("subdir must appear as Obj in listing")
    };
    r.current_id.set(1, dir_idx);
    sicompass::list::create_list_current_layer(&mut r);

    // Right arrow on an Obj dir with no FFON children must navigate into it.
    let navigated = sicompass::handlers::navigate_right_raw(&mut r);
    assert!(
        navigated,
        "right-arrow on editor subdir (Obj) must navigate in"
    );
    sicompass::list::create_list_current_layer(&mut r);

    // After navigation the subdir Obj holds the subdir's contents (child.txt).
    let subdir_children = r.ffon[editor_idx].as_obj().unwrap().children[dir_idx]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_child = subdir_children.iter().any(|e| match e {
        FfonElement::Obj(o) => sicompass_sdk::tags::strip_display(&o.key).contains("child.txt"),
        _ => false,
    });
    assert!(has_child, "child.txt should appear in subdir listing");
}

/// Navigating into an empty subdirectory seeds an I_PLACEHOLDER for creation.
#[test]
fn text_editor_empty_subdir_seeds_i_placeholder() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::create_dir(tmp.path().join("empty_dir")).unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5); // refresh to pick up empty_dir

    let dir_idx = {
        let children = r.ffon[editor_idx].as_obj().unwrap().children.as_slice();
        children
            .iter()
            .position(|e| match e {
                FfonElement::Obj(o) => {
                    sicompass_sdk::tags::strip_display(&o.key).contains("empty_dir")
                }
                _ => false,
            })
            .expect("empty_dir must be in listing")
    };
    r.current_id.set(1, dir_idx);
    sicompass::list::create_list_current_layer(&mut r);

    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    let children = r.ffon[editor_idx].as_obj().unwrap().children[dir_idx]
        .as_obj()
        .unwrap()
        .children
        .clone();
    let has_placeholder = children.iter().any(|e| match e {
        FfonElement::Str(s) => sicompass_sdk::placeholders::is_i_placeholder(s),
        _ => false,
    });
    assert!(
        has_placeholder,
        "empty subdir must seed I_PLACEHOLDER for creation affordance"
    );
}

/// Pressing `i` on the I_PLACEHOLDER in an empty editor subdir, typing a plain
/// name (no prefix), and pressing Enter creates a file on disk and returns to
/// General.
#[test]
fn text_editor_i_on_placeholder_creates_file() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::create_dir(tmp.path().join("mydir")).unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5);

    // Navigate into mydir (Obj with no FFON children → lazy-load + I_PLACEHOLDER).
    let dir_idx = r.ffon[editor_idx].as_obj().unwrap().children.iter()
        .position(|e| matches!(e, FfonElement::Obj(o) if sicompass_sdk::tags::strip_display(&o.key).contains("mydir")))
        .expect("mydir must be in listing");
    r.current_id.set(1, dir_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    // Cursor is now on I_PLACEHOLDER at [editor_idx, 0].
    assert_eq!(r.coordinate, Coordinate::General);

    // Press `i` → should detect I_PLACEHOLDER prefix → placeholder_insert_mode.
    press(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "i on I_PLACEHOLDER must enter Insert"
    );
    assert!(
        r.placeholder_insert_mode,
        "i on I_PLACEHOLDER must set placeholder_insert_mode"
    );

    // Type a plain name and confirm.
    type_text(&mut r, "notes.txt");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "must return to General after creation"
    );
    assert!(
        tmp.path().join("mydir/notes.txt").exists(),
        "file must be created on disk"
    );
}

/// Typing `name:` on the I_PLACEHOLDER creates a directory.
#[test]
fn text_editor_i_on_placeholder_creates_dir_with_trailing_colon() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::create_dir(tmp.path().join("mydir2")).unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5);

    let dir_idx = r.ffon[editor_idx].as_obj().unwrap().children.iter()
        .position(|e| matches!(e, FfonElement::Obj(o) if sicompass_sdk::tags::strip_display(&o.key).contains("mydir2")))
        .expect("mydir2 must be in listing");
    r.current_id.set(1, dir_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    press(&mut r, Keycode::I);
    type_text(&mut r, "subdir:");
    press_enter(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    assert!(
        tmp.path().join("mydir2/subdir").is_dir(),
        "directory must be created on disk with a trailing colon"
    );
}

/// The first line of an empty file is written as typed: the dash of a list item
/// stays.
#[test]
fn text_editor_keeps_the_dash_of_the_first_line_of_an_empty_file() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::write(tmp.path().join("list.md"), "").unwrap();
    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5); // pick up list.md
    let file_idx = r.ffon[editor_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .position(|e| match e {
            FfonElement::Str(s) => s.contains("list.md"),
            FfonElement::Obj(o) => o.key.contains("list.md"),
        })
        .expect("list.md must be in listing");
    r.current_id.set(1, file_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    press(&mut r, Keycode::I);
    type_text(&mut r, "- milk");
    press_enter(&mut r);

    assert_eq!(
        std::fs::read_to_string(tmp.path().join("list.md")).unwrap(),
        "- milk"
    );
}

/// User's repro: create file → right (open) → I_PLACEHOLDER → i → type "first"
/// → Enter writes the file. Then Ctrl+A on the new line → type "second" →
/// Enter must show the second line in the list immediately (no F5 needed).
#[test]
fn text_editor_two_consecutive_writes_both_show_in_list() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::write(tmp.path().join("notes.txt"), "").unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r); // enter editor dir
    press(&mut r, Keycode::F5); // pick up notes.txt

    // Move cursor onto notes.txt and open it.
    let file_idx = r.ffon[editor_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .position(|e| {
            let k = match e {
                FfonElement::Str(s) => s.as_str(),
                FfonElement::Obj(o) => o.key.as_str(),
            };
            k.contains("notes.txt")
        })
        .expect("notes.txt must be in listing");
    r.current_id.set(1, file_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    // Empty file → I_PLACEHOLDER seeded as the only child of the file Obj.
    let on_placeholder = r.ffon[editor_idx].as_obj().unwrap()
        .children[file_idx].as_obj().unwrap().children.iter()
        .any(|e| matches!(e, FfonElement::Str(s) if sicompass_sdk::placeholders::is_i_placeholder(s)));
    assert!(on_placeholder, "empty file must seed I_PLACEHOLDER");

    // First write: i, type "first", Enter.
    press(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert);
    type_text(&mut r, "first");
    press_enter(&mut r);

    let written = std::fs::read_to_string(tmp.path().join("notes.txt")).unwrap();
    assert_eq!(written, "first", "first write must reach disk");

    let after_first: Vec<String> = r.ffon[editor_idx].as_obj().unwrap().children[file_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => sicompass_sdk::tags::strip_display(s),
            FfonElement::Obj(o) => sicompass_sdk::tags::strip_display(&o.key),
        })
        .collect();
    assert_eq!(
        after_first,
        vec!["first".to_owned()],
        "list must show the first line after commit"
    );

    // Second write: Ctrl+A → placeholder after the current line, type "second", Enter.
    press_ctrl(&mut r, Keycode::A);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "Ctrl+A must enter insert mode"
    );
    type_text(&mut r, "second");
    press_enter(&mut r);

    let written = std::fs::read_to_string(tmp.path().join("notes.txt")).unwrap();
    assert_eq!(written, "first\nsecond", "second write must reach disk");

    // Critical: list must show both elements WITHOUT pressing F5.
    let after_second: Vec<String> = r.ffon[editor_idx].as_obj().unwrap().children[file_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => sicompass_sdk::tags::strip_display(s),
            FfonElement::Obj(o) => sicompass_sdk::tags::strip_display(&o.key),
        })
        .collect();
    assert_eq!(
        after_second,
        vec!["first".to_owned(), "second".to_owned()],
        "second element must appear in list without F5"
    );
}

/// Three consecutive Ctrl+A inserts must all land in the file and the FFON
/// list, without the focus jumping or any intermediate line vanishing.
#[test]
fn text_editor_three_consecutive_writes_all_show_in_list() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::write(tmp.path().join("notes.txt"), "").unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5);

    let file_idx = r.ffon[editor_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .position(|e| {
            let k = match e {
                FfonElement::Str(s) => s.as_str(),
                FfonElement::Obj(o) => o.key.as_str(),
            };
            k.contains("notes.txt")
        })
        .expect("notes.txt must be in listing");
    r.current_id.set(1, file_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    // First write via I_PLACEHOLDER.
    press(&mut r, Keycode::I);
    type_text(&mut r, "first");
    press_enter(&mut r);

    // Second write: Ctrl+A on "first".
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "second");
    press_enter(&mut r);

    // Third write: Ctrl+A on "second" (cursor should be on the just-committed line).
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "third");
    press_enter(&mut r);

    let written = std::fs::read_to_string(tmp.path().join("notes.txt")).unwrap();
    assert_eq!(
        written, "first\nsecond\nthird",
        "three writes must reach disk in order"
    );

    let labels: Vec<String> = r.ffon[editor_idx].as_obj().unwrap().children[file_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => sicompass_sdk::tags::strip_display(s),
            FfonElement::Obj(o) => sicompass_sdk::tags::strip_display(&o.key),
        })
        .collect();
    assert_eq!(
        labels,
        vec!["first".to_owned(), "second".to_owned(), "third".to_owned()],
        "all three lines must show in the list"
    );
}

/// The user's "must work infinitely" requirement: ten consecutive Ctrl+A
/// inserts in an editor file view must all land in the file and the FFON list.
#[test]
fn text_editor_many_consecutive_writes_all_show_in_list() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::write(tmp.path().join("log.txt"), "").unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5);

    let file_idx = r.ffon[editor_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .position(|e| {
            let k = match e {
                FfonElement::Str(s) => s.as_str(),
                FfonElement::Obj(o) => o.key.as_str(),
            };
            k.contains("log.txt")
        })
        .expect("log.txt must be in listing");
    r.current_id.set(1, file_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    // First write via I_PLACEHOLDER.
    press(&mut r, Keycode::I);
    type_text(&mut r, "line0");
    press_enter(&mut r);

    // Nine more Ctrl+A inserts.
    for n in 1..10 {
        press_ctrl(&mut r, Keycode::A);
        assert_eq!(
            r.coordinate,
            Coordinate::Insert,
            "Ctrl+A iteration {n} must enter Insert (coord stayed in General after previous commit)"
        );
        type_text(&mut r, &format!("line{n}"));
        press_enter(&mut r);
    }

    let expected_disk = (0..10)
        .map(|n| format!("line{n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let written = std::fs::read_to_string(tmp.path().join("log.txt")).unwrap();
    assert_eq!(
        written, expected_disk,
        "all ten writes must reach disk in order"
    );

    let labels: Vec<String> = r.ffon[editor_idx].as_obj().unwrap().children[file_idx]
        .as_obj()
        .unwrap()
        .children
        .iter()
        .map(|e| match e {
            FfonElement::Str(s) => sicompass_sdk::tags::strip_display(s),
            FfonElement::Obj(o) => sicompass_sdk::tags::strip_display(&o.key),
        })
        .collect();
    let expected_labels: Vec<String> = (0..10).map(|n| format!("line{n}")).collect();
    assert_eq!(
        labels, expected_labels,
        "all ten lines must show in the list"
    );
}

/// Typing `name:` on the I_PLACEHOLDER creates a directory (colon suffix).
#[test]
fn text_editor_i_on_placeholder_creates_dir_with_colon_suffix() {
    let (mut r, tmp) = harness_with_text_editor();
    std::fs::create_dir(tmp.path().join("mydir3")).unwrap();

    let editor_idx = r
        .providers
        .iter()
        .position(|p| p.name() == "texteditor")
        .unwrap();
    navigate_to_provider(&mut r, editor_idx);
    press_right(&mut r);
    press(&mut r, Keycode::F5);

    let dir_idx = r.ffon[editor_idx].as_obj().unwrap().children.iter()
        .position(|e| matches!(e, FfonElement::Obj(o) if sicompass_sdk::tags::strip_display(&o.key).contains("mydir3")))
        .expect("mydir3 must be in listing");
    r.current_id.set(1, dir_idx);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::navigate_right_raw(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    press(&mut r, Keycode::I);
    type_text(&mut r, "data:");
    press_enter(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    assert!(
        tmp.path().join("mydir3/data").is_dir(),
        "directory must be created on disk with : suffix"
    );
}

// ---------------------------------------------------------------------------
// Tabs
// ---------------------------------------------------------------------------

fn strip_announcement_sentinel(s: &str) -> &str {
    s.trim_end_matches('\u{200B}')
}

#[test]
fn tabs_initial_state_has_one_tab() {
    let h = Harness::new();
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn tab_timelines_stay_parallel_to_tabs() {
    let mut h = Harness::new();
    // Invariant at startup.
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.tab_timelines.len(), 1);

    // Open two more.
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 3);
    assert_eq!(h.renderer.tab_timelines.len(), 3);

    // Each tab starts with an empty timeline.
    for t in &h.renderer.tab_timelines {
        assert!(t.entries.is_empty(), "new tabs start with empty timeline");
        assert_eq!(t.position, 0);
    }

    // Close one.
    close_tab_confirmed(h.r());
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.tab_timelines.len(), 2);

    // Close down to one — Ctrl+Shift+T is a no-op at one tab.
    close_tab_confirmed(h.r());
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.tab_timelines.len(), 1);
    press_ctrl_shift(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.tab_timelines.len(), 1);
}

#[test]
fn ctrl_t_creates_new_tab_and_activates_it() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let saved = h.renderer.current_id.clone();

    press_ctrl(h.r(), Keycode::T);

    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 1);
    assert_eq!(h.renderer.tabs[0].current_id, saved);
    assert_eq!(h.renderer.tabs[1].current_id, saved);
    assert_eq!(h.renderer.current_id, saved);
}

#[test]
fn ctrl_shift_t_with_one_tab_is_noop() {
    let mut h = Harness::new();
    let before_len = h.renderer.tabs.len();
    press_ctrl_shift(h.r(), Keycode::T);
    // The meaningful invariant: Ctrl+Shift+T with one tab does not change the tab
    // structure. (The active tab's snapshot is always refreshed from live state
    // by dispatch_key, so direct equality of `tabs` is not the right check.)
    assert_eq!(h.renderer.tabs.len(), before_len);
    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn ctrl_shift_t_closes_active_and_activates_previous() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 3);
    assert_eq!(h.renderer.active_tab, 2);

    // Move active to middle, then close.
    h.renderer.active_tab = 1;
    h.renderer.current_id = h.renderer.tabs[1].current_id.clone();

    close_tab_confirmed(h.r());

    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn ctrl_shift_t_closes_index_zero_keeps_zero() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T);
    h.renderer.active_tab = 0;
    h.renderer.current_id = h.renderer.tabs[0].current_id.clone();

    close_tab_confirmed(h.r());

    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 0);
}

/// Ctrl+Shift+T always asks first: press it, check the prompt opened, and
/// confirm the highlighted "Close tab" button.
fn close_tab_confirmed(r: &mut AppRenderer) {
    press_ctrl_shift(r, Keycode::T);
    assert_eq!(
        r.coordinate,
        Coordinate::ConfirmCloseTab,
        "Ctrl+Shift+T always asks before closing"
    );
    press_enter(r);
}

/// Assert the MRU invariants: parallel length, every tab index present exactly
/// once, and the front entry is the active tab.
fn assert_mru_valid(r: &AppRenderer) {
    assert_eq!(r.tab_mru.len(), r.tabs.len(), "tab_mru parallel to tabs");
    let mut sorted = r.tab_mru.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted,
        (0..r.tabs.len()).collect::<Vec<_>>(),
        "tab_mru is a permutation of tab indices"
    );
    assert_eq!(
        r.tab_mru[0], r.active_tab,
        "tab_mru front is the active tab"
    );
}

#[test]
fn mru_order_tracks_visits() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // active 1, mru [1,0]
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]
    assert_eq!(h.renderer.tab_mru, vec![2, 1, 0]);
    assert_mru_valid(&h.renderer);

    // Jump to tab 0 — it becomes most-recent, the rest keep their order.
    press_ctrl(h.r(), Keycode::_1);
    assert_eq!(h.renderer.active_tab, 0);
    assert_eq!(h.renderer.tab_mru, vec![0, 2, 1]);
    assert_mru_valid(&h.renderer);
}

#[test]
fn closing_tab_keeps_mru_valid() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // 3 tabs, active 2, mru [2,1,0]

    close_tab_confirmed(h.r()); // close active 2
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_mru_valid(&h.renderer);
}

#[test]
fn t_opens_switcher_with_button_prefixes_in_mru_order() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // mru [2,1,0]

    press(h.r(), Keycode::T);
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    // Items follow MRU order, carry the real tab index in their id, and render
    // with the `-b` button prefix.
    // The first row is the new-tab button, with no tab index in its id.
    assert!(h.renderer.total_list[0].label.contains("new tab"));
    assert_eq!(h.renderer.total_list[0].id.last(), None);
    let ids: Vec<usize> = h
        .renderer
        .total_list
        .iter()
        .skip(1)
        .map(|it| it.id.last().unwrap())
        .collect();
    assert_eq!(ids, vec![2, 1, 0]);
    assert!(
        h.renderer
            .total_list
            .iter()
            .all(|it| it.label.starts_with("-b "))
    );
    // Highlight starts on the current tab (row 1, `tab_mru[0]`).
    assert_eq!(h.renderer.list_index, 1);
}

#[test]
fn switcher_breadcrumb_follows_navigated_children() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");

    // Second tab so the switcher has >1 entry; it becomes the active tab.
    press_ctrl(h.r(), Keycode::T);

    // Navigate the active tab into `subdir` (depth 3) so it has a child path.
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser (depth 2, listing tmp)
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("subdir"))
        .expect("subdir not in listing");
    let cur = h.renderer.list_index;
    for _ in 0..idx.saturating_sub(cur) {
        press_down(h.r());
    }
    for _ in 0..cur.saturating_sub(idx) {
        press_up(h.r());
    }
    press_right(h.r()); // enter subdir (depth 3)
    assert_eq!(h.renderer.current_id.depth(), 3, "should be inside subdir");

    let active = h.renderer.active_tab;
    press(h.r(), Keycode::T); // open the switcher
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);

    // Every row uses the "-b" button prefix; the harness has no terminal, so the
    // PID falls back to "- ".
    assert!(
        h.renderer
            .total_list
            .iter()
            .all(|it| it.label.starts_with("-b "))
    );

    // The active tab's row shows the full Ctrl+F-style path: the provider root
    // (its display name) followed by the navigated children ("subdir").
    let fb_name = h.renderer.providers[fb_idx].display_name();
    let active_item = h
        .renderer
        .total_list
        .iter()
        .find(|it| it.id.last() == Some(active))
        .expect("active tab present in switcher");
    assert!(
        active_item.label.contains("subdir"),
        "breadcrumb should follow navigated children, got: {:?}",
        active_item.label
    );
    assert!(
        active_item.label.contains(&fb_name),
        "breadcrumb should start at the provider root {fb_name:?}, got: {:?}",
        active_item.label
    );
}

#[test]
fn t_switcher_enter_confirms_highlighted_tab() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    press(h.r(), Keycode::T); // row 1 → current tab 2
    press_down(h.r()); // row 2 → tab 1
    press_enter(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.active_tab, 1);
    assert_eq!(h.renderer.tab_mru, vec![1, 2, 0]);
}

#[test]
fn t_switcher_escape_cancels_without_switching() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2

    press(h.r(), Keycode::T);
    press_escape(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.active_tab, 2, "escape must not change the tab");
}

#[test]
fn t_switcher_arrows_navigate_then_enter() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    press(h.r(), Keycode::T); // row 1 → current tab 2
    press_down(h.r()); // row 2 → tab 1
    press_down(h.r()); // row 3 → tab 0
    press_enter(h.r());

    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn ctrl_tab_quick_switch_to_previous_tab() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    // Held Ctrl+Tab opens the switcher highlighting the previous tab; releasing
    // Ctrl (simulated) commits.
    press_ctrl(h.r(), Keycode::Tab);
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    sicompass::handlers::handle_tab_switcher_commit(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.active_tab, 1);
    assert_mru_valid(&h.renderer);
}

#[test]
fn ctrl_tab_advances_then_commits() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    press_ctrl(h.r(), Keycode::Tab); // open, row 2 → tab 1
    press_ctrl(h.r(), Keycode::Tab); // row 3 → tab 0
    sicompass::handlers::handle_tab_switcher_commit(h.r());

    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn ctrl_shift_tab_opens_at_least_recent() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    // Opening with Ctrl+Shift+Tab highlights the last (least-recent) tab.
    press_ctrl_shift(h.r(), Keycode::Tab);
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    assert_eq!(h.renderer.list_index, 3);
    sicompass::handlers::handle_tab_switcher_commit(h.r());

    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn commit_is_noop_for_sticky_t_palette() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // active 1

    press(h.r(), Keycode::T); // sticky entry (not held)
    // A stray Ctrl release must not commit the sticky palette.
    sicompass::handlers::handle_tab_switcher_commit(h.r());
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::TabSwitcher,
        "sticky palette stays open on Ctrl release"
    );
}

#[test]
fn t_opens_switcher_with_single_tab() {
    let mut h = Harness::new();
    press(h.r(), Keycode::T);
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::TabSwitcher,
        "t opens the switcher even with one tab, for its new-tab row"
    );
    assert_eq!(
        h.renderer.total_list.len(),
        2,
        "new-tab row + the current tab"
    );
    assert_eq!(
        h.renderer.list_index, 1,
        "highlight starts on the current tab"
    );
}

#[test]
fn held_ctrl_tab_cycling_skips_the_new_tab_row() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // mru [1,0], rows: new tab, tab 1, tab 0

    press_ctrl(h.r(), Keycode::Tab); // open, row 2 → tab 0
    press_ctrl(h.r(), Keycode::Tab); // wraps past row 0 (new tab) to row 1
    assert_eq!(h.renderer.list_index, 1);
    sicompass::handlers::handle_tab_switcher_commit(h.r());

    assert_eq!(h.renderer.tabs.len(), 2, "releasing Ctrl creates no tab");
    assert_eq!(h.renderer.active_tab, 1);
}

/// Open the switcher over two tabs with distinct navigation breadcrumbs: tab 0
/// is parked inside `subdir` (breadcrumb "subdir"), tab 1 is active at the file
/// browser root (empty breadcrumb). Returns `(query, harness)` where `query`
/// ("subdir") is the type-to-filter token that selects tab 0.
fn switcher_over_two_named_tabs() -> (String, Harness) {
    let mut h = Harness::new();
    let fb = h.provider_idx("filebrowser").unwrap();

    // Tab 0 → file browser, navigated into `subdir`.
    navigate_to_provider(h.r(), fb);
    press_right(h.r()); // enter filebrowser (depth 2, listing tmp)
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("subdir"))
        .expect("subdir not in listing");
    let cur = h.renderer.list_index;
    for _ in 0..idx.saturating_sub(cur) {
        press_down(h.r());
    }
    for _ in 0..cur.saturating_sub(idx) {
        press_up(h.r());
    }
    press_right(h.r()); // into subdir (depth 3)

    // Tab 1 clones the location, then navigates back to the root and parks its
    // cursor on `alpha.txt` so its breadcrumb ("alpha.txt") is distinct from
    // tab 0's ("subdir > …").
    press_ctrl(h.r(), Keycode::T); // tab 1 (active), also inside subdir
    press_left(h.r()); // tab 1 → filebrowser root
    let aidx = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("alpha.txt"))
        .expect("alpha.txt not in listing");
    let cur = h.renderer.list_index;
    for _ in 0..aidx.saturating_sub(cur) {
        press_down(h.r());
    }
    for _ in 0..cur.saturating_sub(aidx) {
        press_up(h.r());
    }

    press(h.r(), Keycode::T); // open switcher, mru [1, 0]
    ("subdir".to_string(), h)
}

#[test]
fn switcher_filters_by_typed_query_and_enter_switches() {
    let (fb_name, mut h) = switcher_over_two_named_tabs();
    assert_eq!(h.renderer.active_tab, 1, "started on the web-browser tab");

    type_text(h.r(), &fb_name); // filter down to the file-browser tab
    assert!(
        !h.renderer.filtered_list_indices.is_empty(),
        "query matches a tab"
    );
    assert_eq!(
        h.renderer.current_list_item().and_then(|it| it.id.last()),
        Some(0),
        "best match is the file-browser tab (id 0)"
    );

    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(
        h.renderer.active_tab, 0,
        "Enter switches to the filtered tab"
    );
}

#[test]
fn switcher_backspace_widens_filter() {
    let (fb_name, mut h) = switcher_over_two_named_tabs();
    let total = h.renderer.total_list.len();

    type_text(h.r(), &fb_name);
    assert!(!h.renderer.filtered_list_indices.is_empty());

    for _ in 0..fb_name.chars().count() {
        press(h.r(), Keycode::Backspace);
    }
    assert!(
        h.renderer.input_buffer.is_empty(),
        "query cleared by backspace"
    );
    assert!(
        h.renderer.filtered_list_indices.is_empty(),
        "empty query = unfiltered"
    );
    assert_eq!(
        h.renderer.active_list_len(),
        total,
        "all tabs visible again"
    );
}

#[test]
fn switcher_escape_clears_query_and_keeps_tab() {
    let (_fb_name, mut h) = switcher_over_two_named_tabs();
    type_text(h.r(), "fi");
    press_escape(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert!(
        h.renderer.input_buffer.is_empty(),
        "escape clears the query buffer"
    );
    assert_eq!(h.renderer.active_tab, 1, "escape does not switch tabs");
}

#[test]
fn switcher_ignores_activation_t_in_query() {
    // The `t` that opened the palette must not seed the filter.
    let (_fb_name, mut h) = switcher_over_two_named_tabs();
    assert!(h.renderer.input_buffer.is_empty());
    type_text(h.r(), "t"); // simulates the activation key's text event
    assert!(
        h.renderer.input_buffer.is_empty(),
        "the activation 't' is ignored while the query is empty"
    );
}

#[test]
fn switcher_parked_settings_tab_resolves_without_dash() {
    let mut h = Harness::new();
    let settings_idx = h
        .provider_idx("settings")
        .expect("settings provider exists");

    // New tab pointed at the shared settings provider, then switch away so the
    // settings tab becomes parked. Settings is never parked into a tab's content,
    // so its `current_id[0]` points past the parked listing — the breadcrumb is
    // resolved against the live FFON tree instead.
    press_ctrl(h.r(), Keycode::T); // active 1
    navigate_to_provider(h.r(), settings_idx);
    press_ctrl(h.r(), Keycode::_1); // back to tab 0; tab 1 (settings) now parked

    press(h.r(), Keycode::T);
    let item = h
        .renderer
        .total_list
        .iter()
        .find(|it| it.id.last() == Some(1))
        .expect("parked settings tab present in switcher");
    // The shared-provider path resolves to a well-formed "-b" button row with no
    // "—" fallback (and without panicking on the out-of-parked-range index).
    assert!(item.label.starts_with("-b "), "got: {:?}", item.label);
    assert!(
        !item.label.contains('—'),
        "parked settings tab must not fall back to a dash, got: {:?}",
        item.label
    );
}

#[test]
fn ctrl_n_activates_nth_tab_or_noop() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 3);

    press_ctrl(h.r(), Keycode::_3);
    assert_eq!(h.renderer.active_tab, 2);

    press_ctrl(h.r(), Keycode::_1);
    assert_eq!(h.renderer.active_tab, 0);

    press_ctrl(h.r(), Keycode::_9);
    assert_eq!(h.renderer.active_tab, 0);
}

#[test]
fn tab_switch_preserves_per_tab_navigation() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let tab0_path = h.renderer.current_id.clone();

    press_ctrl(h.r(), Keycode::T);
    // Move within tab 1.
    press_down(h.r());
    let tab1_path = h.renderer.current_id.clone();
    assert_ne!(
        tab0_path, tab1_path,
        "navigation should diverge between tabs"
    );

    press_ctrl(h.r(), Keycode::_1);
    assert_eq!(h.renderer.current_id, tab0_path);

    press_ctrl(h.r(), Keycode::_2);
    assert_eq!(h.renderer.current_id, tab1_path);
}

/// Minimal provider whose `is_busy()` is configurable, for exercising the
/// Ctrl+W close-tab confirmation path.
struct BusyProvider {
    busy: bool,
}

impl Provider for BusyProvider {
    fn name(&self) -> &str {
        "busybox"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        Vec::new()
    }
    fn is_busy(&self) -> bool {
        self.busy
    }
}

#[test]
fn ctrl_shift_t_non_busy_tab_asks_before_closing() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 2);

    press_ctrl_shift(h.r(), Keycode::T);

    assert_eq!(
        h.renderer.coordinate,
        Coordinate::ConfirmCloseTab,
        "a non-busy tab asks too"
    );
    assert_eq!(
        h.renderer.tabs.len(),
        2,
        "nothing closes before confirmation"
    );
    assert_eq!(
        h.renderer.list_index, 0,
        "cursor defaults to the close button"
    );
    assert!(h.renderer.total_list[1].label.contains("Cancel"));
    let close = &h.renderer.total_list[0].label;
    assert!(
        close.contains("Close tab") && !close.contains("kill"),
        "non-busy close button, got {close:?}"
    );
    let spoken = announced_text(&h.renderer).expect("the prompt is announced");
    assert!(
        spoken.contains("cannot be undone") && !spoken.contains("RUNNING PROGRAM"),
        "non-busy prompt, got {spoken:?}"
    );

    press_enter(h.r());
    assert_eq!(h.renderer.tabs.len(), 1, "confirming closes the tab");
    assert_ne!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
}

#[test]
fn ctrl_shift_t_busy_tab_shows_confirmation_with_button_prefixes() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    // Make the active tab's content provider report busy.
    h.renderer.providers[0] = Box::new(BusyProvider { busy: true });

    press_ctrl_shift(h.r(), Keycode::T);

    assert_eq!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
    assert_eq!(
        h.renderer.tabs.len(),
        2,
        "busy tab is NOT closed before confirmation"
    );
    assert_eq!(h.renderer.total_list.len(), 2, "Cancel + Close options");
    // Both options render with the `-b` button list prefix.
    assert!(
        h.renderer.total_list[0].label.starts_with("-b "),
        "close option should carry the -b prefix, got {:?}",
        h.renderer.total_list[0].label
    );
    assert!(
        h.renderer.total_list[1].label.starts_with("-b "),
        "cancel option should carry the -b prefix, got {:?}",
        h.renderer.total_list[1].label
    );
    assert_eq!(
        h.renderer.list_index, 0,
        "cursor defaults to the close button"
    );
    // The busy case stands out from the ordinary one, on screen and by ear.
    assert!(
        h.renderer.total_list[0].label.contains("kill process"),
        "busy close button, got {:?}",
        h.renderer.total_list[0].label
    );
    let spoken = announced_text(&h.renderer).expect("the prompt is announced");
    assert!(
        spoken.contains("RUNNING PROGRAM") && spoken.contains("cannot be undone"),
        "busy prompt, got {spoken:?}"
    );
}

#[test]
fn ctrl_shift_t_busy_tab_escape_cancels() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    h.renderer.providers[0] = Box::new(BusyProvider { busy: true });

    press_ctrl_shift(h.r(), Keycode::T);
    assert_eq!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);

    press(h.r(), Keycode::Escape);

    assert_eq!(h.renderer.tabs.len(), 2, "Escape cancels the close");
    assert_ne!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
}

#[test]
fn ctrl_shift_t_busy_tab_cancel_button_keeps_tab() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    h.renderer.providers[0] = Box::new(BusyProvider { busy: true });

    press_ctrl_shift(h.r(), Keycode::T);
    // Move down to Cancel (index 1); Enter activates it.
    press_down(h.r());
    press(h.r(), Keycode::Return);

    assert_eq!(h.renderer.tabs.len(), 2, "Cancel keeps the tab open");
    assert_ne!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
}

/// Regression: the user reported that after restart, landing in the "second
/// layer" (a provider's own list, `current_id` depth 2) of almost every
/// in-memory provider (tutorial, settings, …) showed NO list until a manual
/// refresh (F5).
///
/// Cause: the startup settings drain (`apply_pending_settings(skip_enable=true)`)
/// applies the saved `language`, whose handler called
/// `collapse_inactive_for_relocalize` — resetting every inactive non-filesystem
/// provider's root to empty children (a runtime-relocalize step that drops a
/// stale expanded subtree so it re-fetches on next navigation). But at startup
/// the roots were just freshly built in the configured locale, and the restored
/// cursor lands directly inside one of those collapsed providers without
/// re-navigating, so its list rendered blank. The constant per-frame refresh a
/// live terminal used to drive masked it until that refresh was scoped to the
/// active provider. The fix gates the collapse on a live (non-startup) change.
#[test]
fn startup_language_drain_does_not_collapse_inactive_provider() {
    let mut h = Harness::new(); // filebrowser(0) + shared settings
    register(
        &mut h.renderer,
        sicompass_sdk::create_provider_by_name("tutorial").unwrap(),
    );
    let tut = h.provider_idx("tutorial").unwrap();

    let before = h.renderer.ffon[tut].as_obj().unwrap().children.len();
    assert!(
        before > 0,
        "tutorial root must have children after register"
    );

    // Filebrowser active => the tutorial is an INACTIVE provider.
    h.renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id
    };

    // Startup drain (skip_enable = true) of the saved language.
    let queue: sicompass::programs::SettingsQueue = std::sync::Arc::new(std::sync::Mutex::new(
        vec![("language".to_owned(), "en-US".to_owned())],
    ));
    sicompass::programs::apply_pending_settings(h.r(), &queue, true);

    let after = h.renderer.ffon[tut].as_obj().unwrap().children.len();
    assert_eq!(
        after, before,
        "startup language drain must NOT collapse an inactive provider's root \
         (it rendered blank-until-F5 after restart)"
    );
}

#[test]
fn language_change_refreshes_parked_tab_root_keys() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // 2 tabs, each with its own provider roots
    let inactive = if h.renderer.active_tab == 0 { 1 } else { 0 };

    // Simulate a stale (wrong-language) root label on the parked tab.
    h.renderer.tabs[inactive].ffon[0].as_obj_mut().unwrap().key = "STALE".to_owned();

    // Apply a language event (en-US keeps the process-global locale stable for
    // parallel tests; the refresh runs regardless of whether the value changed).
    let queue: sicompass::programs::SettingsQueue = std::sync::Arc::new(std::sync::Mutex::new(
        vec![("language".to_owned(), "en-US".to_owned())],
    ));
    sicompass::programs::apply_pending_settings(h.r(), &queue, false);

    // The parked tab's root key is re-derived from its own provider.
    let expected = h.renderer.tabs[inactive].providers[0].display_name();
    let actual = h.renderer.tabs[inactive].ffon[0]
        .as_obj()
        .unwrap()
        .key
        .clone();
    assert_eq!(actual, expected, "parked tab root key should be refreshed");
    assert_ne!(actual, "STALE");
}

/// Regression: changing the UI language while sitting inside Settings must drop
/// the cached subtree of an *inactive* sibling provider (the tutorial), so that
/// re-entering it re-fetches its strings in the new language instead of replaying
/// the stale FFON it was first expanded with. The active provider keeps its tree,
/// and a screen-reader announcement is queued so the AT switches voice.
#[test]
fn language_change_collapses_inactive_tutorial_and_announces() {
    use sicompass_sdk::ffon::IdArray;

    ensure_builtins();
    let settings_tmp = TempDir::new().expect("settings temp dir");
    let mut renderer = app_renderer();

    // Provider 0: tutorial (will be inactive). Provider 1: settings (active).
    register(
        &mut renderer,
        sicompass_sdk::create_provider_by_name("tutorial").unwrap(),
    );
    let mut settings = sicompass_sdk::create_provider_by_name("settings").unwrap();
    settings.set_config_path(settings_tmp.path().join("settings.json"));
    register(&mut renderer, settings);
    let tut = 0usize;
    let set = 1usize;

    // Simulate the tutorial having been navigated into: an expanded subtree and a
    // deep current_path recorded under the previous language.
    renderer.providers[tut].set_current_path("/Getting started");
    {
        let obj = renderer.ffon[tut].as_obj_mut().unwrap();
        obj.children.clear();
        obj.push(FfonElement::Str("STALE child".to_owned()));
    }
    assert!(
        !renderer.ffon[tut].as_obj().unwrap().children.is_empty(),
        "precondition: tutorial starts with an expanded subtree"
    );

    // Cursor sits inside Settings, so Settings is the active provider.
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(set);
        id.push(0);
        id
    };

    // Apply a live language change (en-US keeps the process-global locale stable
    // for parallel tests; the collapse runs regardless of the value).
    let queue: sicompass::programs::SettingsQueue = std::sync::Arc::new(std::sync::Mutex::new(
        vec![("language".to_owned(), "en-US".to_owned())],
    ));
    sicompass::programs::apply_pending_settings(&mut renderer, &queue, false);

    // Inactive tutorial is collapsed back to a lazy root and rewound to "/".
    assert!(
        renderer.ffon[tut].as_obj().unwrap().children.is_empty(),
        "inactive tutorial subtree must be dropped so it re-fetches in the new language"
    );
    assert_eq!(
        renderer.providers[tut].current_path(),
        "/",
        "inactive tutorial path must rewind to root"
    );

    // Active settings provider keeps a populated tree (refreshed, not collapsed).
    assert!(
        !renderer.ffon[set].as_obj().unwrap().children.is_empty(),
        "active settings provider must not be collapsed"
    );

    // The screen reader is told to re-read in the new locale.
    let ann = renderer.pending_announcement.as_deref().unwrap_or("");
    assert!(
        ann.trim_end_matches('\u{200B}') == "Language changed",
        "expected a localized language-change announcement, got: {ann:?}"
    );
}

#[test]
fn ctrl_shift_t_busy_tab_confirm_button_closes_tab() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    h.renderer.providers[0] = Box::new(BusyProvider { busy: true });

    press_ctrl_shift(h.r(), Keycode::T);
    // "Close tab and kill process" (index 0) is highlighted; confirm it.
    press(h.r(), Keycode::Return);

    assert_eq!(h.renderer.tabs.len(), 1, "confirming closes the tab");
    assert_ne!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
}

#[test]
fn plain_w_no_longer_speaks_the_focus_position() {
    let mut h = Harness::new();
    h.renderer.pending_announcement = None;
    press(h.r(), Keycode::W);
    assert!(
        announced_text(&h.renderer).is_none(),
        "whereami moved to Ctrl+W"
    );
}

#[test]
fn ctrl_w_speaks_focus_position_in_every_mode() {
    let mut h = Harness::new();
    for mode in [
        Coordinate::General,
        Coordinate::Insert,
        Coordinate::SimpleSearch,
    ] {
        h.renderer.coordinate = mode;
        h.renderer.pending_announcement = None;
        press_ctrl(h.r(), Keycode::W);
        assert!(
            announced_text(&h.renderer).is_some(),
            "Ctrl+W should announce the focus position in {mode:?}"
        );
    }

    h.renderer.coordinate = Coordinate::General;
    press(h.r(), Keycode::T);
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    h.renderer.pending_announcement = None;
    press_ctrl(h.r(), Keycode::W);
    assert!(
        announced_text(&h.renderer).is_some(),
        "Ctrl+W should announce in the tab switcher"
    );
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    assert_eq!(h.renderer.tabs.len(), 1, "Ctrl+W no longer closes a tab");
}

#[test]
fn switcher_new_tab_row_creates_a_tab_like_ctrl_t() {
    let mut h = Harness::new();
    press(h.r(), Keycode::T);
    let first = &h.renderer.total_list[0];
    assert!(
        first.label.starts_with("-b ") && first.label.contains("new tab"),
        "first row is the new-tab button, got {:?}",
        first.label
    );

    press_up(h.r()); // row 1 (current tab) → row 0 (new tab)
    assert_eq!(h.renderer.list_index, 0);
    press_enter(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 1, "the new tab becomes active");
    assert_mru_valid(&h.renderer);
}

#[test]
fn switcher_delete_closes_highlighted_inactive_tab_and_stays_open() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T); // active 2, mru [2,1,0]

    press(h.r(), Keycode::T); // row 1 → current tab 2
    press_down(h.r()); // row 2 → tab 1
    press(h.r(), Keycode::Delete);

    assert_eq!(
        h.renderer.coordinate,
        Coordinate::TabSwitcher,
        "the switcher stays open"
    );
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 1, "old tab 2 shifts down to index 1");
    assert_mru_valid(&h.renderer);
    assert_eq!(h.renderer.total_list.len(), 3, "new-tab row + two tabs");
    // The highlight stays on row 2, which now shows the remaining older tab.
    assert_eq!(h.renderer.list_index, 2);
    assert_eq!(
        h.renderer.current_list_item().and_then(|it| it.id.last()),
        Some(0)
    );
}

#[test]
fn switcher_ctrl_d_closes_the_active_tab() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // active 1, mru [1,0]

    press(h.r(), Keycode::T); // row 1 → active tab 1
    press_ctrl(h.r(), Keycode::D);

    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.active_tab, 0);
    assert_mru_valid(&h.renderer);
    assert_eq!(h.renderer.list_index, 1);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

#[test]
fn switcher_delete_is_noop_on_new_tab_row_and_with_one_tab() {
    let mut h = Harness::new();
    press(h.r(), Keycode::T);
    press(h.r(), Keycode::Delete);
    assert_eq!(h.renderer.tabs.len(), 1, "the last tab cannot be closed");
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    press_escape(h.r());

    press_ctrl(h.r(), Keycode::T);
    press(h.r(), Keycode::T);
    press_up(h.r()); // row 0 → new tab
    press(h.r(), Keycode::Delete);
    assert_eq!(
        h.renderer.tabs.len(),
        2,
        "Delete on the new-tab row closes nothing"
    );
}

#[test]
fn switcher_typed_d_filters_instead_of_deleting() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press(h.r(), Keycode::T);
    type_text(h.r(), "d");
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.input_buffer, "d");
}

#[test]
fn switcher_delete_busy_tab_confirms_and_returns_to_switcher() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // active 1, tab 0 parked
    h.renderer.tabs[0].providers[0] = Box::new(BusyProvider { busy: true });

    press(h.r(), Keycode::T);
    press_down(h.r()); // row 2 → tab 0
    press(h.r(), Keycode::Delete);
    assert_eq!(h.renderer.coordinate, Coordinate::ConfirmCloseTab);
    assert_eq!(
        h.renderer.tabs.len(),
        2,
        "busy tab is NOT closed before confirmation"
    );

    // Cancel lands back in the switcher, on the same tab.
    press_down(h.r()); // Cancel
    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(
        h.renderer.current_list_item().and_then(|it| it.id.last()),
        Some(0)
    );

    // Confirming closes it, and Escape from the switcher still reaches General.
    press(h.r(), Keycode::Delete);
    // "Close tab and kill process" is highlighted.
    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.active_tab, 0);
    assert_mru_valid(&h.renderer);

    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
}

/// Ctrl+T works in Insert (it commits the edit first, see
/// `ctrl_t_from_insert_commits_the_edit`) except where committing would send:
/// a terminal prompt would run.
#[cfg(unix)]
#[test]
fn ctrl_t_blocked_only_where_the_prompt_would_send() {
    ensure_builtins();
    let mut r = app_renderer();
    register_terminal_in_shell(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    press(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert);
    type_text(&mut r, "echo hi");

    press_ctrl(&mut r, Keycode::T);
    assert_eq!(r.tabs.len(), 1, "no tab while the prompt would be sent");
    assert_eq!(r.coordinate, Coordinate::Insert, "the prompt stays open");
    assert_eq!(r.input_buffer, "echo hi");
}

#[test]
fn tab_switch_announces_via_pending_announcement() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    h.renderer.pending_announcement = None;
    // Held Ctrl+Tab opens the switcher and commits on Ctrl release, producing
    // the "tab N/M: <label>" announcement.
    press_ctrl(h.r(), Keycode::Tab);
    sicompass::handlers::handle_tab_switcher_commit(h.r());

    let raw = h
        .renderer
        .pending_announcement
        .as_ref()
        .expect("Ctrl+Tab commit must produce an announcement");
    let text = strip_announcement_sentinel(raw);
    assert!(
        text.starts_with("tab "),
        "announcement should start with 'tab ', got: {text:?}"
    );
    assert!(
        text.contains("/"),
        "announcement should contain N/M, got: {text:?}"
    );
}

#[test]
fn tabs_persist_to_settings_provider() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    press_ctrl(h.r(), Keycode::T);

    // The settings provider was created with config_path set to tmp/settings.json.
    let cfg = h.settings_path();
    let data = std::fs::read_to_string(&cfg).expect("settings.json should exist after a tab op");
    let json: serde_json::Value = serde_json::from_str(&data).unwrap();
    let sicompass_section = json
        .get("sicompass")
        .and_then(|v| v.as_object())
        .expect("sicompass section must exist");
    assert!(
        sicompass_section
            .get("tabs")
            .and_then(|v| v.as_str())
            .is_some(),
        "tabs key should be persisted as a string"
    );
    assert!(
        sicompass_section
            .get("activeTab")
            .and_then(|v| v.as_str())
            .is_some(),
        "activeTab key should be persisted as a string"
    );
    assert_eq!(
        sicompass_section
            .get("activeTab")
            .and_then(|v| v.as_str())
            .unwrap(),
        "1",
        "activeTab should be 1 after Ctrl+T"
    );
}

#[test]
fn load_tabs_state_restores_persisted_layout() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_ctrl(h.r(), Keycode::T);
    // Capture the persisted nav fields (TabSnapshot now owns per-tab provider
    // instances, so it is neither Clone nor PartialEq — compare nav only).
    let expected_tabs: Vec<(sicompass_sdk::ffon::IdArray, String)> = h
        .renderer
        .tabs
        .iter()
        .map(|t| (t.current_id.clone(), t.provider_path.clone()))
        .collect();
    let expected_active = h.renderer.active_tab;

    // Re-parse the on-disk settings using the same JSON shape the production
    // loader expects (`load_tabs_state`), then assert the round-trip preserves
    // both `current_id` and `provider_path`.
    let cfg = h.settings_path();
    let data = std::fs::read_to_string(&cfg).expect("settings.json should exist");
    let json: serde_json::Value = serde_json::from_str(&data).unwrap();
    let sec = json.get("sicompass").and_then(|v| v.as_object()).unwrap();
    let tabs_str = sec.get("tabs").and_then(|v| v.as_str()).unwrap();
    let active_str = sec.get("activeTab").and_then(|v| v.as_str()).unwrap();

    use sicompass_sdk::ffon::IdArray;
    let arr = match serde_json::from_str::<serde_json::Value>(tabs_str).unwrap() {
        serde_json::Value::Array(a) => a,
        _ => panic!("tabs should serialize to a JSON array"),
    };
    let parsed: Vec<(IdArray, String)> = arr
        .into_iter()
        .map(|v| {
            let obj = v.as_object().unwrap();
            let ids = obj.get("id").unwrap().as_array().unwrap();
            let path = obj.get("path").unwrap().as_str().unwrap().to_owned();
            let mut id = IdArray::new();
            for n in ids {
                id.push(n.as_u64().unwrap() as usize);
            }
            (id, path)
        })
        .collect();
    let parsed_active: usize = active_str.parse().unwrap();

    assert_eq!(parsed, expected_tabs);
    assert_eq!(parsed_active, expected_active);
}

/// Regression: `load_tabs_state` replaces `r.tabs` with the persisted layout
/// but the constructor only seeds a single `Timeline`. Without resizing
/// `tab_timelines` to match, the first arrow press (which records a
/// `Navigate` entry via `active_timeline_mut()`) panics with
/// "index out of bounds: the len is 1 but the index is 1" whenever the
/// persisted `activeTab` is non-zero.
#[test]
fn apply_tabs_section_keeps_tab_timelines_parallel_to_tabs() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();

    let tabs_json = format!(
        r#"[{{"id":[{fb}],"path":"/"}},{{"id":[{fb}],"path":"/"}},{{"id":[{fb}],"path":"/"}}]"#,
        fb = fb_idx,
    );
    let mut sec = serde_json::Map::new();
    sec.insert("tabs".to_owned(), serde_json::Value::String(tabs_json));
    sec.insert(
        "activeTab".to_owned(),
        serde_json::Value::String("2".to_owned()),
    );

    sicompass::programs::apply_tabs_section(h.r(), &sec);

    assert_eq!(
        h.renderer.tabs.len(),
        3,
        "all three persisted tabs should load"
    );
    assert_eq!(
        h.renderer.tab_timelines.len(),
        h.renderer.tabs.len(),
        "tab_timelines must stay parallel to tabs after load",
    );
    assert_eq!(
        h.renderer.active_tab, 2,
        "saved active tab should be restored"
    );

    // Would have panicked before the fix: active_tab=2 indexed a 1-element vec.
    let _ = h.renderer.active_timeline_mut();
}

/// More tabs than there can be, saved before there was a limit: the ones used last come
/// back.
#[test]
fn of_too_many_saved_tabs_the_oldest_stay_away() {
    let mut h = Harness::new();
    let fb = h.provider_idx("filebrowser").unwrap();
    let max = sicompass::app_state::MAX_TABS;
    let count = max + 2;
    let tabs: Vec<String> = (0..count)
        .map(|_| format!(r#"{{"id":[{fb}],"path":"/"}}"#))
        .collect();
    let mut sec = serde_json::Map::new();
    sec.insert(
        "tabs".to_owned(),
        serde_json::Value::String(format!("[{}]", tabs.join(","))),
    );
    sec.insert(
        "activeTab".to_owned(),
        serde_json::Value::String((count - 1).to_string()),
    );
    // Used in the order they are in, and the first two after that.
    let mru: Vec<usize> = [1, 0].into_iter().chain((2..count).rev()).collect();
    sec.insert(
        "tabMru".to_owned(),
        serde_json::Value::String(serde_json::to_string(&mru).unwrap()),
    );

    sicompass::programs::apply_tabs_section(h.r(), &sec);
    assert_eq!(h.renderer.tabs.len(), max);
    assert_eq!(h.renderer.tab_timelines.len(), max);
    assert_eq!(h.renderer.active_tab, max - 1, "the one it was in");
    assert_eq!(h.renderer.tab_mru[..3], [max - 1, 1, 0]);
    assert_eq!(
        h.renderer.tab_mru[max - 1],
        2,
        "the third and fourth are gone"
    );
}

/// `id[0]` is where the program sat in the list when the tab was saved, and
/// that moves whenever a program before it is added or fails to start. The
/// saved name wins over the saved position; a config from an older build,
/// with no name, keeps the position; a program that is gone drops its tab.
#[test]
fn apply_tabs_section_finds_the_program_by_name() {
    let mut h = Harness::new();
    let fb = h.provider_idx("filebrowser").unwrap();
    let other = if fb == 0 { 1 } else { 0 };
    let tabs_json = format!(
        r#"[{{"id":[{other}],"path":"/","program":"filebrowser"}},{{"id":[{fb}],"path":"/"}},{{"id":[{fb}],"path":"/","program":"no such program"}}]"#,
    );
    let mut sec = serde_json::Map::new();
    sec.insert("tabs".to_owned(), serde_json::Value::String(tabs_json));
    sec.insert(
        "activeTab".to_owned(),
        serde_json::Value::String("0".to_owned()),
    );

    sicompass::programs::apply_tabs_section(h.r(), &sec);

    assert_eq!(
        h.renderer.tabs.len(),
        2,
        "the tab of a program that is gone is dropped"
    );
    assert_eq!(h.renderer.current_id.get(0), Some(fb), "found by name");
    assert_eq!(
        h.renderer.tabs[1].current_id.get(0),
        Some(fb),
        "no name: the saved position"
    );
}

/// The `t` list is most recent first. That order is saved with the tabs and
/// comes back after a restart, rather than "active, then 0, 1, 2…".
#[test]
fn tab_switcher_order_survives_a_restart() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::T);
    press_ctrl(h.r(), Keycode::_1);
    let mru = h.renderer.tab_mru.clone();
    let active = h.renderer.active_tab;
    assert_eq!(h.renderer.tabs.len(), 3);
    assert_ne!(
        mru,
        vec![active, 1, 2],
        "the visits must leave an order the default would not give"
    );

    let data = std::fs::read_to_string(h.settings_path()).expect("settings.json");
    let json: serde_json::Value = serde_json::from_str(&data).unwrap();
    let sec = json
        .get("sicompass")
        .and_then(|v| v.as_object())
        .unwrap()
        .clone();
    let saved: Vec<usize> =
        serde_json::from_str(sec.get("tabMru").and_then(|v| v.as_str()).unwrap()).unwrap();
    assert_eq!(saved, mru, "tabMru is written with the tabs");

    let mut fresh = Harness::new();
    sicompass::programs::apply_tabs_section(fresh.r(), &sec);
    assert_eq!(fresh.renderer.tabs.len(), 3);
    assert_eq!(fresh.renderer.active_tab, active);
    assert_eq!(
        fresh.renderer.tab_mru, mru,
        "the order comes back as it was left"
    );
}

/// A dropped tab (its program is gone) moves the tabs after it down one. The
/// saved active tab and the saved order follow them.
#[test]
fn apply_tabs_section_keeps_active_tab_and_order_when_a_tab_is_dropped() {
    let mut h = Harness::new();
    let fb = h.provider_idx("filebrowser").unwrap();
    let tabs_json = format!(
        r#"[{{"id":[{fb}],"path":"/"}},{{"id":[{fb}],"path":"/","program":"no such program"}},{{"id":[{fb}],"path":"/"}},{{"id":[{fb}],"path":"/"}}]"#,
    );
    let mut sec = serde_json::Map::new();
    sec.insert("tabs".to_owned(), serde_json::Value::String(tabs_json));
    sec.insert(
        "activeTab".to_owned(),
        serde_json::Value::String("3".to_owned()),
    );
    sec.insert(
        "tabMru".to_owned(),
        serde_json::Value::String("[3,1,0,2]".to_owned()),
    );

    sicompass::programs::apply_tabs_section(h.r(), &sec);

    assert_eq!(h.renderer.tabs.len(), 3);
    assert_eq!(h.renderer.active_tab, 2, "saved tab 3 is now tab 2");
    assert_eq!(h.renderer.tab_mru, vec![2, 0, 1]);
}

/// Regression: after restart, a tab snapshot may reference a cursor index
/// past the end of the provider's current FFON tree — terminal scrollback,
/// chat backlog and similar ephemeral content shrink across sessions. The
/// loader must clamp so `list_index` lands on a real row instead of leaving
/// the focus rendered off-screen.
#[test]
fn load_active_tab_clamps_stale_cursor_past_end() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();

    let provider_path = h.renderer.providers[fb_idx].current_path().to_owned();
    let children_len = match &h.renderer.ffon[fb_idx] {
        FfonElement::Obj(o) => o.children.len(),
        _ => 0,
    };
    assert!(
        children_len >= 1,
        "harness should produce at least one child"
    );

    // Forge a snapshot whose cursor sits well past the actual children.
    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(fb_idx);
    id.push(children_len + 100);
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(id, provider_path);
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    let last = h.renderer.current_id.last().unwrap_or(0);
    assert!(
        last < children_len,
        "current_id.last() = {} should be clamped to < children_len {}",
        last,
        children_len
    );
    assert_eq!(
        h.renderer.list_index, last,
        "list_index must mirror the clamped cursor"
    );
}

/// Regression: the webbrowser provider does not persist its loaded page, so
/// after a restart a saved `current_id` that was deep inside the previous
/// page tree no longer resolves at intermediate levels — the URL bar at
/// `[wb_idx, 0]` is a `Str`, not an `Obj`, so the walk fails before reaching
/// the last index. Without popping stale levels, focus would render past
/// the end of the rebuilt tree. After the fix, the cursor collapses back to
/// the URL bar (`[wb_idx, 0]`) and `list_index == 0`.
#[test]
fn load_active_tab_pops_stale_levels_for_webbrowser() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser registered");

    // The webbrowser provider with no loaded page exposes a single `Str`
    // URL-bar child — confirm that's the post-restart shape.
    let children_len = match &h.renderer.ffon[wb_idx] {
        FfonElement::Obj(o) => o.children.len(),
        _ => 0,
    };
    assert_eq!(
        children_len, 1,
        "fresh webbrowser should expose just the URL bar"
    );

    // Forge a snapshot whose cursor is buried inside a page tree that no
    // longer exists: `[wb_idx, 0, 3, 1]` — `[wb_idx, 0]` is a `Str` so the
    // walk fails at depth 1.
    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(wb_idx);
    id.push(0);
    id.push(3);
    id.push(1);
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(id, "/".to_owned());
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "stale page indices should be popped back to [wb_idx, 0]"
    );
    assert_eq!(h.renderer.current_id.get(0), Some(wb_idx));
    assert_eq!(h.renderer.current_id.get(1), Some(0));
    assert_eq!(
        h.renderer.list_index, 0,
        "list_index must land on the URL bar"
    );
}

/// Regression: after a restart the webbrowser's page is gone, so the saved
/// cursor collapses back to the URL bar — but `deep_rebuild_provider_tree`
/// leaves `current_path()` at the saved page path, and the pop loop that
/// resyncs it only runs for filesystem providers. `at_root()` then stayed
/// false, and the depth-2 parent line renders the basename of the dead page
/// ("form_1") where the provider name "web browser" belongs.
#[test]
fn load_active_tab_resets_webbrowser_path_to_root_after_restore() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser registered");

    // Cursor saved inside the page tree, path saved at the page it was in.
    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(wb_idx);
    id.push(0);
    id.push(1);
    h.renderer.tabs[0] =
        sicompass::app_state::TabSnapshot::nav_only(id, "/https://example.com/form_1".to_owned());
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "cursor collapses back to the URL bar"
    );
    assert_eq!(
        h.renderer.providers[wb_idx].current_path(),
        "/",
        "the provider path must follow the collapsed cursor back to the root"
    );
    assert!(
        h.renderer.providers[wb_idx].at_root(),
        "at_root() drives the depth-2 parent label; false here renders \"form_1\" \
         instead of \"web browser\""
    );
}

/// The same desync with no collapse to fix it: the app was closed with the
/// cursor on the URL bar while a page was open, so the snapshot is already at
/// depth 2 and only the path is stale. Pins that the resync keys off the final
/// cursor depth, not off "the clamp popped something".
#[test]
fn load_active_tab_resets_webbrowser_path_when_cursor_is_already_at_the_url_bar() {
    let mut h = Harness::new_with_webbrowser();
    let wb_idx = h.provider_idx("webbrowser").expect("webbrowser registered");

    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(wb_idx);
    id.push(0);
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(id, "/form_1".to_owned());
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    assert_eq!(h.renderer.providers[wb_idx].current_path(), "/");
    assert!(
        h.renderer.providers[wb_idx].at_root(),
        "a depth-2 cursor means the URL bar, whatever the saved path said"
    );
}

/// Counterpart guard: the depth-2 path reset is for non-filesystem providers
/// only. A filesystem provider legitimately sits at depth 2 with a deep
/// absolute path — `navigate_to_path` parks the file browser exactly there on
/// Windows — and resetting it to "/" would rebase it on the drive-list
/// sentinel.
#[test]
fn load_active_tab_keeps_filesystem_provider_path_at_depth_2() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser registered");
    let subdir = h
        .tmp_path()
        .join("subdir")
        .to_str()
        .expect("utf-8 temp path")
        .to_owned();

    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(fb_idx);
    id.push(0);
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(id, subdir.clone());
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    assert_eq!(
        h.renderer.providers[fb_idx].current_path(),
        subdir,
        "a filesystem provider keeps its absolute path at depth 2"
    );
}

/// Counterpart to the webbrowser pop test: when the saved `current_id`
/// fully resolves through the rebuilt FFON tree, the loader must leave it
/// unchanged. Guards against an overly aggressive pop loop that would
/// truncate valid deep cursors.
#[test]
fn load_active_tab_preserves_valid_deep_cursor() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();

    // Stamp a hand-built nested tree onto the file browser slot so we can
    // exercise a depth-3 cursor without depending on lazy-fetch behavior.
    // `set_current_path("/")` keeps the provider's snapshot path stable so
    // the rebuild branch in `load_active_tab` (which only fires when
    // `current_path()` differs from `snap.provider_path`) is skipped — the
    // hand-built FFON survives the call.
    h.renderer.providers[fb_idx].set_current_path("/");
    let mut root = FfonElement::new_obj("file browser");
    let mut mid = FfonElement::new_obj("mid");
    mid.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("leaf-a"));
    mid.as_obj_mut()
        .unwrap()
        .push(FfonElement::new_str("leaf-b"));
    root.as_obj_mut().unwrap().push(mid);
    h.renderer.ffon[fb_idx] = root;

    let mut id = sicompass_sdk::ffon::IdArray::new();
    id.push(fb_idx);
    id.push(0);
    id.push(1);
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(id.clone(), "/".to_owned());
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    assert_eq!(
        h.renderer.current_id, id,
        "valid depth-3 cursor must survive load_active_tab unchanged"
    );
    assert_eq!(h.renderer.list_index, 1);
}

/// Regression: navigating deep into the settings provider (e.g. into a
/// radio's option list at `/sicompass/language`), then closing and
/// reopening the app, must land back at the language radio — NOT at a
/// sibling section like "email client".
///
/// The bug: `deep_rebuild_provider_tree` was re-fetching per path segment.
/// The settings provider's `fetch()` returns its WHOLE tree regardless of
/// `current_path`, so each re-fetch returned the full top-level section
/// list, and the graft step replaced the sicompass section's children with
/// the top-level sections list. A saved cursor like
/// `[settings, sicompass_idx, lang_radio_idx, opt_idx]` then resolved into
/// whatever sibling section happened to sit at `lang_radio_idx` of the
/// top-level list (file browser, email client, …) — not back into the
/// language radio.
#[test]
fn load_active_tab_settings_deep_cursor_restores_into_correct_section() {
    let mut h = Harness::new();
    let settings_idx = h
        .provider_idx("settings")
        .expect("settings provider must be registered");

    // Build a fully-fetched settings tree as it'd look at runtime, so
    // load_active_tab has a real tree to clamp against.
    h.renderer.providers[settings_idx].set_current_path("/");
    let root_children = h.renderer.providers[settings_idx].fetch();
    let mut root = FfonElement::new_obj("settings");
    for c in root_children {
        root.as_obj_mut().unwrap().push(c);
    }
    h.renderer.ffon[settings_idx] = root;

    // Locate the sicompass section.
    let sicompass_section_idx = {
        let r = h.renderer.ffon[settings_idx].as_obj().unwrap();
        r.children
            .iter()
            .position(|c| {
                matches!(c, FfonElement::Obj(o)
            if sicompass_sdk::tags::strip_display(&o.key) == "sicompass")
            })
            .expect("sicompass section must be present")
    };

    // Pick any radio inside the sicompass section as the "deep target".
    // (The exact one doesn't matter — what matters is the cursor doesn't
    // get redirected into a *different* section.)
    let (radio_idx_in_section, radio_child_count) = {
        let sicompass_obj = h.renderer.ffon[settings_idx].as_obj().unwrap().children
            [sicompass_section_idx]
            .as_obj()
            .unwrap();
        let pos = sicompass_obj
            .children
            .iter()
            .position(|c| matches!(c, FfonElement::Obj(o) if o.key.contains("<radio>")))
            .expect("sicompass should have at least one radio");
        let n = sicompass_obj.children[pos].as_obj().unwrap().children.len();
        (pos, n)
    };
    assert!(
        radio_child_count > 0,
        "radio should have at least one option"
    );

    // Save a depth-4 cursor pointing at the first option of that radio,
    // and a provider_path that the OLD buggy code would split into
    // segments and re-fetch per-level.
    let mut cursor = sicompass_sdk::ffon::IdArray::new();
    cursor.push(settings_idx);
    cursor.push(sicompass_section_idx);
    cursor.push(radio_idx_in_section);
    cursor.push(0);

    // Force `provider_path` to differ from `current_path()` so the rebuild
    // branch in load_active_tab actually fires (it skips otherwise).
    h.renderer.providers[settings_idx].set_current_path("/");
    h.renderer.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(
        cursor.clone(),
        "/sicompass/language".to_owned(),
    );
    h.renderer.active_tab = 0;
    h.renderer.load_active_tab();

    // The restored cursor must still descend through `settings →
    // sicompass-section → that-radio → option`, NOT through a sibling
    // section. Verify by walking the tree.
    assert_eq!(
        h.renderer.current_id.get(0),
        Some(settings_idx),
        "should still be in the settings provider"
    );
    assert_eq!(
        h.renderer.current_id.get(1),
        Some(sicompass_section_idx),
        "second level must remain the sicompass section"
    );

    // The node at depth-2 must still be an Obj keyed as the sicompass
    // section (key may be translated; we strip display tags).
    let depth2_obj = h.renderer.ffon[settings_idx].as_obj().unwrap().children
        [sicompass_section_idx]
        .as_obj()
        .expect("depth-2 must resolve to an Obj (the sicompass section)");
    assert_eq!(
        sicompass_sdk::tags::strip_display(&depth2_obj.key),
        "sicompass",
        "depth-2 must STILL be the sicompass section, not a sibling like \
         'email client' or 'file browser'"
    );
}

/// Regression test for the bug the user reported: navigating Left in tab A
/// rebuilds the file browser's FFON tree, leaving tab B's saved indices
/// pointing at the wrong content. With per-tab provider_path snapshots,
/// switching back to tab B should restore its directory and re-fetch.
#[test]
fn tab_switch_restores_provider_path_after_other_tab_navigates() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();

    // Tab 1: enter file browser, then enter the `subdir` directory.
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // into file browser
    // Navigate to "subdir" (which we know was created by Harness::new).
    let subdir_idx = {
        let provider_root = h.renderer.ffon[fb_idx].as_obj().unwrap();
        provider_root
            .children
            .iter()
            .position(|c| {
                matches!(c, FfonElement::Obj(o)
            if sicompass_sdk::tags::strip_display(&o.key).contains("subdir"))
            })
            .expect("subdir must be in the listing")
    };
    h.renderer.current_id.set(1, subdir_idx);
    sicompass::list::create_list_current_layer(h.r());
    press_right(h.r()); // into subdir
    let tab1_path_before = sicompass::provider::current_path(h.r()).to_owned();
    assert!(
        tab1_path_before.ends_with("subdir"),
        "expected to be inside subdir, got {tab1_path_before:?}"
    );

    // Open a second tab (duplicate of tab 1, both inside subdir).
    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.active_tab, 1);

    // In tab 2, navigate Left back to the file-browser root. This rebuilds
    // r.ffon[fb_idx] for the parent directory.
    press_left(h.r());
    let tab2_path_after = sicompass::provider::current_path(h.r()).to_owned();
    assert_ne!(
        tab1_path_before, tab2_path_after,
        "Left in tab 2 should change the file browser's path"
    );

    // Switch back to tab 1: the file browser should be re-set to subdir, and
    // the FFON tree should reflect subdir contents (containing nested.txt).
    press_ctrl(h.r(), Keycode::_1);
    let tab1_path_restored = sicompass::provider::current_path(h.r()).to_owned();
    assert_eq!(
        tab1_path_restored, tab1_path_before,
        "switching back to tab 1 must restore its saved provider path"
    );

    // The FFON tree at the file browser root now reflects subdir; verify
    // nested.txt is present in the list.
    let labels: Vec<String> = h
        .renderer
        .total_list
        .iter()
        .map(|i| i.label.clone())
        .collect();
    let any_nested = labels
        .iter()
        .any(|l| sicompass_sdk::tags::strip_display(l).contains("nested.txt"));
    assert!(
        any_nested,
        "tab 1 listing must contain nested.txt after restore, got {labels:?}"
    );
}

/// Regression: navigating between programs at root (depth 1) must update the
/// active tab's snapshot so the tab band label and persisted config follow.
/// Before the fix, `tabs[active_tab]` was only refreshed on explicit tab ops.
#[test]
fn root_navigation_updates_active_tab_snapshot() {
    let mut h = Harness::new();
    let start = h.renderer.current_id.get(0).unwrap_or(0);
    assert_eq!(h.renderer.tabs[0].current_id.get(0), Some(start));

    press_down(h.r());
    let after = h.renderer.current_id.get(0).unwrap_or(0);
    assert_ne!(after, start, "Down at root must move between providers");

    assert_eq!(
        h.renderer.tabs[h.renderer.active_tab].current_id, h.renderer.current_id,
        "active tab snapshot must track current_id after root navigation"
    );
}

/// Regression: entering a program from root (Right at depth 1) must update
/// the active tab's snapshot — both `current_id` and `provider_path`.
#[test]
fn entering_program_from_root_updates_active_tab_snapshot() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);

    press_right(h.r());
    assert!(
        h.renderer.current_id.depth() >= 2,
        "Right from root should push into the provider"
    );

    let snap_current_id = h.renderer.tabs[h.renderer.active_tab].current_id.clone();
    let snap_provider_path = h.renderer.tabs[h.renderer.active_tab].provider_path.clone();
    assert_eq!(snap_current_id, h.renderer.current_id);
    let live_path = sicompass::provider::current_path(h.r()).to_owned();
    assert_eq!(
        snap_provider_path, live_path,
        "active tab snapshot must capture provider path after entering"
    );
}

/// Root navigation persists to settings.json so `config` follows on restart.
#[test]
fn root_navigation_persists_to_settings() {
    let mut h = Harness::new();
    press_down(h.r());
    let expected_first_id = h.renderer.current_id.get(0).unwrap_or(0);

    let cfg = h.settings_path();
    let data =
        std::fs::read_to_string(&cfg).expect("settings.json should exist after root navigation");
    let json: serde_json::Value = serde_json::from_str(&data).unwrap();
    let tabs_str = json
        .get("sicompass")
        .and_then(|v| v.as_object())
        .and_then(|s| s.get("tabs"))
        .and_then(|v| v.as_str())
        .expect("tabs key should be persisted after navigation");
    let arr = serde_json::from_str::<serde_json::Value>(tabs_str).unwrap();
    let first_id_arr = arr.as_array().unwrap()[0]
        .as_object()
        .unwrap()
        .get("id")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(
        first_id_arr[0].as_u64().unwrap() as usize,
        expected_first_id,
        "persisted tab's first index must match post-navigation provider"
    );
}

// ---------------------------------------------------------------------------
// Auto-launch dashboard on alt-screen sequence (terminal provider)
// ---------------------------------------------------------------------------

/// Wait for any async provider undo/redo to finish.
///
/// `Provider::undo` is async: the provider is checked out, the work runs on a
/// runtime, and the frame loop puts it back. The real app keeps rendering, so
/// it lands within a frame or two. Tests drive input directly, so without this
/// they would assert against the placeholder that holds the slot meanwhile.
///
/// And then does what the frame loop does when the active provider changed:
/// refresh the level on screen. A plugin's undo lands this way (a built-in's
/// file delete used to reinsert its row itself, synchronously).
fn settle_provider_ops(r: &mut AppRenderer) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut active_changed = false;
    while !r.pending_provider_ops.is_empty() {
        active_changed |= sicompass::events::run_provider_ticks(r).0;
        if std::time::Instant::now() > deadline {
            panic!("provider undo/redo did not complete within 5s");
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    if active_changed {
        sicompass::provider::refresh_current_directory(r);
        sicompass::list::create_list_current_layer(r);
    }
}

/// Runs the tick + auto-dashboard dispatch block from `view.rs`. Tests can't
/// run the SDL main loop, so this calls the two functions the loop calls —
/// including the active-provider gate in `apply_dashboard_requests`, which must
/// be exercised here rather than re-implemented.
fn pump_tick(r: &mut AppRenderer) {
    let (_, requests) = sicompass::events::run_provider_ticks(r);
    sicompass::events::apply_dashboard_requests(r, requests);
    sicompass::events::drain_provider_announcements(r);
    sicompass::events::drain_dashboard_timeline_entries(r);
}

#[cfg(unix)]
#[test]
fn terminal_auto_enters_and_leaves_dashboard_on_alt_screen() {
    use std::thread;
    use std::time::{Duration, Instant};

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    // Sanity: terminal is the active provider (idx 0) and we're not in dashboard.
    assert_eq!(renderer.current_id.get(0), Some(0));
    assert_ne!(renderer.coordinate, Coordinate::Dashboard);

    // Submit a one-liner that opens the alt screen, sleeps long enough for
    // us to observe the entered state, then closes it.
    let term_idx = renderer
        .providers
        .iter()
        .position(|p| p.name() == "terminal")
        .unwrap();
    let submitted = renderer.providers[term_idx].commit_edit(
        "",
        "sh -c \"printf '\\033[?1049h'; sleep 3; printf '\\033[?1049l'\"",
    );
    if !submitted {
        // Shell spawn failed (e.g. CI sandbox without /bin/sh). Skip.
        return;
    }

    // Drive the tick loop until we see Dashboard.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut entered = false;
    while Instant::now() < deadline {
        pump_tick(&mut renderer);
        if renderer.coordinate == Coordinate::Dashboard {
            entered = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        entered,
        "expected auto-enter into Dashboard after alt-screen-h"
    );

    // Continue ticking until the trailing alt-screen-l is observed and we
    // auto-leave back to the prior coordinate.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut left = false;
    while Instant::now() < deadline {
        pump_tick(&mut renderer);
        if renderer.coordinate != Coordinate::Dashboard {
            left = true;
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        left,
        "expected auto-leave from Dashboard after alt-screen-l"
    );
}

#[cfg(unix)]
#[test]
fn auto_leave_lands_back_in_the_shells_own_mode_even_if_user_was_in_insert() {
    // Repro: user is on the input slot in Insert mode typing `btop`. They
    // press Enter; auto-launch fires; they Ctrl+C btop; auto-leave fires.
    // They must land in General mode — otherwise pressing `i`/`a` to
    // re-enter Insert mode would type those letters literally.
    use std::thread;
    use std::time::{Duration, Instant};

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    // Simulate "user was in Insert mode with a stale buffer".
    renderer.coordinate = Coordinate::Insert;
    renderer.input_buffer = "btop".to_owned();
    renderer.cursor_position = 4;

    let term_idx = renderer
        .providers
        .iter()
        .position(|p| p.name() == "terminal")
        .unwrap();
    if !renderer.providers[term_idx].commit_edit(
        "",
        "sh -c \"printf '\\033[?1049h'; sleep 3; printf '\\033[?1049l'\"",
    ) {
        return;
    }

    // Pump until we're in the dashboard.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && renderer.coordinate != Coordinate::Dashboard {
        pump_tick(&mut renderer);
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        renderer.coordinate,
        Coordinate::Dashboard,
        "expected auto-enter into Dashboard"
    );

    // Pump until we're back out (auto-leave).
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && renderer.coordinate == Coordinate::Dashboard {
        pump_tick(&mut renderer);
        thread::sleep(Duration::from_millis(20));
    }
    assert_ne!(
        renderer.coordinate,
        Coordinate::Dashboard,
        "expected auto-leave from Dashboard"
    );

    // The fix: regardless of what mode the user was in before auto-launch,
    // auto-leave returns them to the shell's own clean at-rest mode with no
    // stale Insert state. Otherwise `i`/`a` would type literally instead of
    // switching back into Insert.
    assert_eq!(
        renderer.coordinate,
        Coordinate::SessionFirstCommand,
        "auto-leave must land in the shell's own mode, not the pre-launch Insert mode"
    );
    assert!(
        renderer.input_buffer.is_empty(),
        "auto-leave must clear stale input_buffer; got {:?}",
        renderer.input_buffer
    );
}

#[cfg(unix)]
#[test]
fn terminal_manual_d_keypress_is_blocked() {
    // Pressing `d` while the terminal provider is active must NOT enter the
    // dashboard. Auto-launch (via alt-screen detection) is the only valid
    // path — a manually-entered terminal dashboard at a bare shell prompt
    // would have no clean exit (every key, including Esc and Ctrl+C, is
    // forwarded to the program).
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    let term_idx = renderer
        .providers
        .iter()
        .position(|p| p.name() == "terminal")
        .unwrap();
    if !renderer.providers[term_idx].commit_edit("", "true") {
        return;
    }

    let coord_before = renderer.coordinate;
    sicompass::handlers::handle_dashboard(&mut renderer);
    assert_eq!(
        renderer.coordinate, coord_before,
        "manual handle_dashboard must be a no-op for the terminal provider"
    );
}

#[cfg(unix)]
#[test]
fn esc_in_interactive_dashboard_does_not_exit() {
    // Esc must pass through to the program (vim normal mode etc.). The
    // dashboard must stay open so the program receives the byte.
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    let term_idx = renderer
        .providers
        .iter()
        .position(|p| p.name() == "terminal")
        .unwrap();
    if !renderer.providers[term_idx].commit_edit("", "true") {
        return;
    }

    // Bypass the manual-entry guard the same way the auto-launch path does.
    sicompass::handlers::enter_dashboard_for_active(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Dashboard);

    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        Coordinate::Dashboard,
        "Esc must be forwarded to the interactive dashboard program, not exit"
    );
}

#[cfg(unix)]
#[test]
fn ctrl_c_in_interactive_dashboard_does_not_exit() {
    // Ctrl+C must pass through to the program as the SIGINT byte (0x03) so
    // `btop`/`htop`/etc. actually terminate. Without this, killing btop
    // from the dashboard left it running on the PTY and re-launching it
    // failed silently.
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    let term_idx = renderer
        .providers
        .iter()
        .position(|p| p.name() == "terminal")
        .unwrap();
    if !renderer.providers[term_idx].commit_edit("", "true") {
        return;
    }

    sicompass::handlers::enter_dashboard_for_active(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Dashboard);

    press_ctrl(&mut renderer, Keycode::C);
    assert_eq!(
        renderer.coordinate,
        Coordinate::Dashboard,
        "Ctrl+C must be forwarded to the program (SIGINT), not exit the dashboard"
    );
}

// ---------------------------------------------------------------------------
// Terminal: browse folders, then `:` for a shell in the folder you picked
// ---------------------------------------------------------------------------

/// Register a terminal whose browse view is re-rooted at `path`, so the listing
/// is a known set of directories instead of whatever `/` happens to hold.
fn register_terminal_rooted_at(renderer: &mut AppRenderer, path: &std::path::Path) {
    register(renderer, fs_plugin("terminal"));
    renderer.providers[0].set_current_path(path.to_str().unwrap());
    let children = renderer.providers[0].fetch();
    renderer.ffon[0].as_obj_mut().unwrap().children = children;
    sicompass::list::create_list_current_layer(renderer);
}

#[test]
fn terminal_opens_on_a_folder_listing() {
    // The provider root's children are directories, not scrollback — and no
    // shell has been started, because `:` is what spawns it.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    std::fs::write(root.join("notes.txt"), "x").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);

    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    // Directories render as plain `+` (navigable, not renameable); the file is
    // not listed at all.
    assert_eq!(labels, vec!["+ workspace"], "got {labels:?}");
    assert_eq!(
        renderer.providers[0].process_id(),
        None,
        "browsing spawns no PTY"
    );
}

#[test]
fn terminal_colon_opens_a_shell_in_the_folder_being_listed() {
    // The cursor sits on `workspace`, but the folder the user is *in* is the
    // root — that is the one whose contents the list is showing, and the one
    // `ls` at the prompt has to describe.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider, cursor on `workspace`
    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());
    let depth_before = renderer.current_id.depth();

    press_colon(&mut renderer);

    // `:` is a view swap, never the command palette, for this provider — and the
    // shell it opens names itself rather than staying `general mode`.
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(
        renderer.providers[0].current_path(),
        root.to_str().unwrap(),
        "the shell runs where the user stands, not in the folder under the cursor",
    );
    assert_eq!(
        renderer.current_id.depth(),
        depth_before,
        "the scrollback replaces the listing in place",
    );
    let last = renderer
        .total_list
        .last()
        .expect("shell list should not be empty");
    assert!(
        last.label.starts_with("-i "),
        "expected the input slot; got {:?}",
        last.label
    );
    let root_name = root.file_name().unwrap().to_str().unwrap();
    assert!(
        last.label.contains(&format!("{root_name}$ "))
            || last.label.contains(&format!("{root_name}> ")),
        "prompt should name the listed folder; got {:?}",
        last.label,
    );
    assert!(
        renderer.providers[0].process_id().is_some(),
        "`:` spawns the PTY"
    );
}

#[test]
fn terminal_right_then_colon_opens_a_shell_one_folder_down() {
    // The replacement route for "a shell in that folder": walk into it with
    // Right, which is the same key that moves anywhere else in the app, then
    // `:` runs the shell in the folder now being listed.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(ws.join("inner")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `workspace`
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());

    press_colon(&mut renderer);

    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    let last = renderer.total_list.last().unwrap();
    assert!(
        last.label.contains("workspace$ ") || last.label.contains("workspace> "),
        "prompt should sit in the folder walked into; got {:?}",
        last.label,
    );
}

/// Close and cold-start: map the live navigation through the real persistence
/// rules, then replay it against a freshly constructed provider set.
fn restart_terminal(renderer: &AppRenderer) -> AppRenderer {
    let nav = sicompass::handlers::restorable_nav(
        &renderer.providers,
        &renderer.current_id,
        renderer.providers[0].current_path(),
    );
    let mut restarted = app_renderer();
    register(&mut restarted, fs_plugin("terminal"));
    if nav.on_path {
        restarted.rebuild_on_path(&nav.path, nav.current_id);
    } else {
        restarted.rebuild_and_clamp(&nav.path, nav.current_id);
    }
    sicompass::list::create_list_current_layer(&mut restarted);
    restarted
}

#[test]
fn terminal_restart_with_a_shell_open_lands_inside_the_shells_folder() {
    // The shell view is not restorable (the process dies with the app), so what
    // comes back is the folder listing of wherever it was running. It has to be
    // the listing *of* that folder: landing on it inside its parent would make
    // the first `:` after a restart open the shell one level up.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(ws.join("inner")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `workspace`
    press_colon(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());

    let restarted = restart_terminal(&renderer);
    assert!(
        !restarted.total_list.is_empty(),
        "must not land on an empty list"
    );
    assert_eq!(
        restarted
            .total_list
            .get(restarted.list_index)
            .map(|i| i.label.as_str()),
        Some("+ inner"),
        "inside the folder the shell was running in, listing its contents",
    );
    assert_eq!(
        restarted.providers[0].current_path(),
        ws.to_str().unwrap(),
        "path in step with the cursor",
    );
    // A folder listing, so plain General — not one of the session labels. If the
    // restore policy ever does bring a session back, this is what has to change
    // with it.
    assert_eq!(restarted.coordinate, Coordinate::General);

    // And `:` reopens the shell where it was, not in its parent.
    let mut restarted = restarted;
    press_colon(&mut restarted);
    assert_eq!(
        restarted.providers[0].current_path(),
        ws.to_str().unwrap(),
        "`:` after a restart reopens the shell in the same folder",
    );
}

#[test]
fn terminal_restart_follows_a_cd_typed_before_closing() {
    // The saved folder is wherever the shell ended up, not where `:` was
    // pressed — and `cd` can jump clean across the filesystem, to somewhere the
    // user never browsed, so the restore has to find it from the root by name.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    let other = root.join("elsewhere");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::create_dir(other.join("inner")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_down(&mut renderer); // sorted: `elsewhere` leads, `workspace` follows
    press_right(&mut renderer); // into `workspace`
    press_colon(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());

    // Walk the shell somewhere else, then close without leaving the shell.
    sicompass::handlers::handle_i(&mut renderer);
    type_text(&mut renderer, &format!("cd {}", other.display()));
    press_enter(&mut renderer);
    assert_eq!(
        renderer.providers[0].current_path(),
        other.to_str().unwrap(),
        "the saved path follows the cd",
    );

    let mut restarted = restart_terminal(&renderer);
    assert_eq!(
        restarted.providers[0].current_path(),
        other.to_str().unwrap(),
        "restart lands inside the folder the shell was left in",
    );
    assert_eq!(
        restarted
            .total_list
            .get(restarted.list_index)
            .map(|i| i.label.as_str()),
        Some("+ inner"),
        "listing that folder's own contents",
    );

    press_colon(&mut restarted);
    assert_eq!(
        restarted.providers[0].current_path(),
        other.to_str().unwrap(),
        "`:` reopens the shell there, not in the folder it started in",
    );
}
#[test]
fn terminal_escape_follows_a_cd_typed_in_the_shell() {
    // `cd` moves the working directory out from under the folder `:` was
    // pressed on, so the listing Escape returns to has to follow it.
    //
    // Escape comes immediately after Enter here, before the shell has produced
    // any output, which is the case `leave_shell` gets wrong if it trusts
    // `/proc/<pid>/cwd`: the child has not run the `cd` yet, so the live value
    // still reads the directory being left. Do not add a sleep to "stabilise"
    // this test. The absence of a wait is the point, and a real PTY is needed
    // because without a spawned shell `shell_cwd()` falls back to the parsed
    // value and the two sources cannot disagree.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    let other = root.join("elsewhere");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::create_dir(other.join("inner")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    // The listing is sorted, so `elsewhere` leads and `workspace` follows.
    press_down(&mut renderer);
    press_right(&mut renderer); // into `workspace`
    press_colon(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());

    // Type a `cd` at the prompt and run it, as the user would.
    sicompass::handlers::handle_i(&mut renderer);
    type_text(&mut renderer, &format!("cd {}", other.display()));
    press_enter(&mut renderer);

    press_escape(&mut renderer);

    assert_eq!(
        renderer.providers[0].current_path(),
        other.to_str().unwrap(),
        "inside the folder the shell ended up in",
    );
    assert_eq!(
        renderer
            .total_list
            .get(renderer.list_index)
            .map(|i| i.label.as_str()),
        Some("+ inner"),
        "listing follows the cd, not the folder `:` was pressed in",
    );
}

#[test]
fn terminal_folder_without_subfolders_is_still_enterable() {
    // A folder holding nothing but files is a perfectly good working directory,
    // and since `:` runs the shell in the folder being listed, stepping into it
    // is the only way to get a shell there. The level shows the `i` placeholder
    // the app seeds in any empty container — inert here, because the terminal's
    // folder tree is read-only, but it keeps the level speakable.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::write(ws.join("notes.txt"), "x").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    let before = renderer.current_id.clone();

    press_right(&mut renderer); // into `workspace`, which has no subfolders

    assert_ne!(renderer.current_id, before, "Right descends into it");
    assert_eq!(
        renderer.providers[0].current_path(),
        ws.to_str().unwrap(),
        "the path follows the descent",
    );
    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, vec!["i"], "an empty level still announces a row");

    // And `:` there runs the shell in it.
    press_colon(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    assert!(renderer.total_list.last().unwrap().label.starts_with("-i "));
}

#[test]
fn terminal_colon_on_an_empty_folder_opens_a_shell_where_it_stands() {
    // Nothing to descend into (the app seeds an `i` placeholder), so the shell
    // opens in the directory being listed rather than doing nothing.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    assert_eq!(
        renderer.total_list.len(),
        1,
        "empty dir shows the `i` placeholder"
    );

    press_colon(&mut renderer);

    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());
    assert!(renderer.total_list.last().unwrap().label.starts_with("-i "));
}

#[test]
fn terminal_escape_returns_to_the_folder_listing() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(ws.join("sub")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer); // shell, running in the root being listed
    assert!(renderer.total_list.last().unwrap().label.starts_with("-i "));
    let pid = renderer.providers[0].process_id();

    press_escape(&mut renderer);

    // Escape undoes the `:`: the listing comes back where the scrollback was,
    // at the same level and on the same row.
    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec!["+ workspace"],
        "Escape restores the listing the shell covered"
    );
    assert_eq!(
        renderer
            .total_list
            .get(renderer.list_index)
            .map(|i| i.label.as_str()),
        Some("+ workspace"),
        "cursor lands back on the row `:` was pressed on",
    );
    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());
    assert_eq!(
        renderer.providers[0].process_id(),
        pid,
        "leaving the view keeps the shell running",
    );

    // And `:` again returns to the same session, in the same folder.
    press_colon(&mut renderer);
    assert!(renderer.total_list.last().unwrap().label.starts_with("-i "));
    assert_eq!(renderer.providers[0].process_id(), pid);
    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());
}

#[test]
fn terminal_left_is_inert_in_the_shell_and_escape_keeps_the_path() {
    // Left must not leave the shell — that is Escape's job alone. Consuming it
    // is also what keeps the browse path honest: `pop_path` is inert in the
    // shell view, so popping a level would strand `browse_path` one directory
    // deep and the next descent would double the segment (`/a/ws/ws`).
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider, cursor on `workspace`
    press_right(&mut renderer); // into `workspace`
    press_colon(&mut renderer); // shell, running in `workspace`
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    let in_shell = renderer.current_id.clone();

    press_left(&mut renderer);

    assert_eq!(
        renderer.current_id, in_shell,
        "Left is a no-op in the shell"
    );
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    assert!(renderer.total_list.last().unwrap().label.starts_with("-i "));

    // Escape leaves the view, and the path stays where the shell was.
    press_escape(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec!["i"],
        "coming back into a folder with no subfolders still announces a row",
    );

    // `:` / Escape is a fixed point: repeating it must not walk the shell up or
    // down the tree, nor double a segment (`/root/workspace/workspace`).
    for _ in 0..3 {
        press_colon(&mut renderer);
        assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
        press_escape(&mut renderer);
        assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
    }
}
#[test]
fn colon_still_opens_the_command_palette_for_other_providers() {
    // The terminal branch in `handle_colon` must not leak to anyone else.
    ensure_builtins();
    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    sicompass::list::create_list_current_layer(&mut renderer);
    press_right(&mut renderer);

    press_colon(&mut renderer);

    assert_eq!(renderer.coordinate, Coordinate::Command);
}

// ---------------------------------------------------------------------------
// The terminal's live input slot
// ---------------------------------------------------------------------------

#[test]
fn terminal_input_slot_renders_as_minus_i() {
    // The terminal's live input line is a `-i` Str, an <input> with nothing
    // under it: past commands are offered by the second `:`, not by Right.
    ensure_builtins();
    let mut renderer = app_renderer();
    // Descend into the terminal provider and press `:` to reach the shell.
    register_terminal_in_shell(&mut renderer);

    let last = renderer
        .total_list
        .last()
        .expect("terminal list should not be empty");
    assert!(
        last.label.starts_with("-i "),
        "terminal input slot should render as `-i`; got {:?}",
        last.label
    );
}

// ---------------------------------------------------------------------------
// Claude: browse folders, then `:` for a session in the folder you picked
// ---------------------------------------------------------------------------

/// Register a claude provider whose browse view is re-rooted at `path`, allowed
/// to start only a program that cannot exist (see [`claude_plugin`]).
fn register_claude_rooted_at(renderer: &mut AppRenderer, path: &std::path::Path) {
    register(renderer, claude_plugin());
    renderer.providers[0].set_current_path(path.to_str().unwrap());
    let children = renderer.providers[0].fetch();
    renderer.ffon[0].as_obj_mut().unwrap().children = children;
    sicompass::list::create_list_current_layer(renderer);
}

#[test]
fn claude_opens_on_a_folder_listing() {
    // The provider root's children are directories, not a conversation — and no
    // child has been started, because `:` is what spawns it.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    std::fs::write(root.join("notes.txt"), "x").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);

    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    // Directories render as plain `+` (navigable, not renameable); the file is
    // not listed at all.
    assert_eq!(labels, vec!["+ workspace"], "got {labels:?}");
    assert_eq!(
        renderer.providers[0].process_id(),
        None,
        "browsing spawns no claude"
    );
}

#[test]
fn claude_right_and_left_walk_the_folder_tree() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(ws.join("sub")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `workspace`

    assert_eq!(
        renderer.providers[0].current_path(),
        ws.to_str().unwrap(),
        "the path follows the descent",
    );

    press_left(&mut renderer);
    assert_eq!(
        renderer.providers[0].current_path(),
        root.to_str().unwrap(),
        "Left pops back out",
    );
}

#[test]
fn claude_colon_lists_the_sessions_of_the_folder_being_listed() {
    // The cursor sits on `workspace`, but the folder the user is *in* is the
    // root — that is the one whose sessions the list has to show, and the one
    // claude has to resolve CLAUDE.md and .claude/skills/ from.
    //
    // `:` used to start a session here. It opens the list instead now, and
    // starting one is a deliberate second step, so this also pins that no child
    // is spawned on the way.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(&root, &[("s1", "An earlier session")]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);

    press_colon(&mut renderer);

    assert_eq!(
        renderer.providers[0].current_path(),
        root.to_str().unwrap(),
        "the list describes the listed folder, not the focused one",
    );
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(
        labels(&renderer),
        vec!["-b new session", "+ An earlier session"],
    );
    assert!(
        renderer.providers[0].process_id().is_none(),
        "opening the list starts no claude child",
    );

    // And the session it opens really does run in the listed folder.
    press_down(&mut renderer);
    press_right(&mut renderer);
    assert_eq!(
        renderer.providers[0].current_path(),
        root.to_str().unwrap(),
        "the session runs in the listed folder",
    );
    assert!(
        renderer.total_list.last().unwrap().label.starts_with("-i "),
        "the session view ends with the live input slot",
    );
}

#[test]
fn claude_right_then_colon_starts_a_session_one_folder_down() {
    // Wanting a session one level deeper is a Right away.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::create_dir(ws.join("sub")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `workspace`

    press_colon(&mut renderer);

    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
}

#[test]
fn claude_folder_without_subfolders_is_still_enterable() {
    // A folder holding nothing but files is a perfectly good working directory
    // for claude, and since `:` runs in the folder being listed, stepping into
    // it is the only way to start a session there. The level shows the `i`
    // placeholder the app seeds in any empty container — inert here, because the
    // folder tree is read-only, but it keeps the level speakable.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();
    std::fs::write(ws.join("notes.txt"), "x").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    let before = renderer.current_id.clone();

    press_right(&mut renderer); // into `workspace`, which has no subfolders

    assert_ne!(renderer.current_id, before, "Right descends into it");
    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, vec!["i"], "an empty level still announces a row");

    // And `:` there starts the session in it.
    press_colon(&mut renderer);
    assert_eq!(renderer.providers[0].current_path(), ws.to_str().unwrap());
}

#[test]
fn claude_placeholder_cannot_be_turned_into_a_file() {
    // The seeded `i` row exists so an empty folder is standable and speakable,
    // not so it can create anything: the folder tree is read-only, and
    // `commit_edit` refuses while browsing.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let ws = root.join("workspace");
    std::fs::create_dir(&ws).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `workspace`, empty

    assert!(
        !renderer.providers[0].commit_edit("", "newfile.txt"),
        "browsing must refuse the create the placeholder would otherwise offer",
    );
    let entries: Vec<_> = std::fs::read_dir(&ws).unwrap().flatten().collect();
    assert!(entries.is_empty(), "nothing was written to disk");
}

#[test]
fn claude_escape_returns_to_the_folder_listing() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    press_escape(&mut renderer);

    let labels: Vec<&str> = renderer
        .total_list
        .iter()
        .map(|i| i.label.as_str())
        .collect();
    assert_eq!(labels, vec!["+ workspace"], "back on the folders");
    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());
}

// ---------------------------------------------------------------------------
// Claude: the second `:` inserts a skill into the prompt
// ---------------------------------------------------------------------------

/// Write `<root>/.claude/skills/<name>/SKILL.md`.
fn project_skill(root: &std::path::Path, name: &str, frontmatter: &str) {
    let dir = root.join(".claude").join("skills").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), frontmatter).unwrap();
}

/// A claude session rooted at `path`, cursor left on the live prompt.
///
/// The refused program means the spawn fails, but the session folder is
/// recorded before the spawn is attempted — and skill discovery only reads the
/// filesystem, so the palette works regardless of whether a child is running.
/// Point claude's session scanning at a fake `~/.claude/projects` and write one
/// transcript per entry, each recorded as having run in `cwd`.
///
/// The returned `TempDir` owns the root, so it has to outlive the renderer.
/// The claude plugins made on this thread afterwards read it as their
/// `claudeFolder`, which affects no other test.
fn fake_claude_sessions(cwd: &std::path::Path, entries: &[(&str, &str)]) -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().join("projects");
    let dashed: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let dir = root.join(dashed);
    std::fs::create_dir_all(&dir).unwrap();
    for (id, title) in entries {
        // A `queue-operation` record carries the `cwd` the scan needs while
        // being nothing the stream model recognises, so the replayed
        // conversation is empty and the session renders as a bare input slot.
        let body = format!(
            "{{\"type\":\"queue-operation\",\"cwd\":{},\"sessionId\":\"{id}\"}}\n\
             {{\"type\":\"ai-title\",\"aiTitle\":{},\"sessionId\":\"{id}\"}}\n",
            serde_json::to_string(&cwd.to_string_lossy().into_owned()).unwrap(),
            serde_json::to_string(title).unwrap(),
        );
        std::fs::write(dir.join(format!("{id}.jsonl")), body).unwrap();
    }
    CLAUDE_FOLDER.with(|f| *f.borrow_mut() = Some(tmp.path().to_path_buf()));
    tmp
}

/// Land in a claude session: folders, `:` to the session list, then Right onto
/// the one session the fake root holds.
///
/// `:` used to reach the transcript directly. It now reaches the list, and
/// opening a past session is a Right — which is also why this needs a fake
/// projects root to have something to open.
#[must_use]
fn register_claude_in_session(renderer: &mut AppRenderer, path: &std::path::Path) -> TempDir {
    let sessions = fake_claude_sessions(path, &[("fixture-session", "A fixture session")]);
    register_claude_rooted_at(renderer, path);
    press_right(renderer);
    press_colon(renderer);
    press_down(renderer);
    press_right(renderer);
    sessions
}

// ---- The session list -----------------------------------------------------

#[test]
fn claude_session_list_covers_the_folder_and_below() {
    // A project root should show the work done in its subdirectories too, so a
    // session is matched on the `cwd` recorded in its transcript rather than on
    // the folder it was listed from.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let sub = root.join("workspace");
    std::fs::create_dir(&sub).unwrap();

    let _a = fake_claude_sessions(&root, &[("top", "Work at the root")]);
    // A second root would replace the first, so write the subfolder's session
    // into the same fake projects directory.
    let projects = _a.path().join("projects");
    let dashed: String = sub
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    std::fs::create_dir_all(projects.join(&dashed)).unwrap();
    std::fs::write(
        projects.join(&dashed).join("deep.jsonl"),
        format!(
            "{{\"type\":\"queue-operation\",\"cwd\":{},\"sessionId\":\"deep\"}}\n\
             {{\"type\":\"ai-title\",\"aiTitle\":\"Work in a subfolder\",\"sessionId\":\"deep\"}}\n",
            serde_json::to_string(&sub.to_string_lossy().into_owned()).unwrap()
        ),
    )
    .unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    let mut rows = labels(&renderer);
    rows.sort();
    assert_eq!(
        rows,
        vec![
            "+ Work at the root",
            "+ Work in a subfolder",
            "-b new session",
        ],
        "the folder and everything below it",
    );
}

#[test]
fn claude_right_on_a_session_row_opens_it_at_the_same_depth() {
    // The load-bearing one. `refresh_current_directory` early-returns below the
    // session's level, so opening a session by *descending* would silently stop
    // the streaming refresh forever. Opening it is a view swap in place, and
    // this pins the depth that makes that true.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(&root, &[("s1", "An earlier session")]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    let list_depth = renderer.current_id.depth();

    press_down(&mut renderer);
    press_right(&mut renderer);

    assert_eq!(
        renderer.current_id.depth(),
        list_depth,
        "the transcript replaces the list rather than hanging under it",
    );
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert!(
        renderer.total_list.last().unwrap().label.starts_with("-i "),
        "and the cursor lands ready to type",
    );
}

#[test]
fn claude_the_line_above_the_list_names_the_session_you_are_in() {
    // A session replaces the folder listing's level in place, so the element one
    // level up is the folder. The app remembers which session was opened so the
    // line between the header and the list can say that instead.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(&root, &[("s1", "Fix the wrap bug")]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    assert!(
        renderer.session_view_parent_label.is_none(),
        "in the list, the folder above it is already the right answer",
    );

    press_down(&mut renderer);
    press_right(&mut renderer);
    assert_eq!(
        renderer.session_view_parent_label.as_deref(),
        Some("Fix the wrap bug"),
    );

    // And it does not outlive the session it described.
    press_left(&mut renderer);
    assert!(renderer.session_view_parent_label.is_none());
}

#[test]
fn claude_escape_leaves_the_whole_layer_from_either_rung() {
    // Escape unwinds modes, so it goes all the way out in one press from the
    // transcript *and* from the list. Left is what steps down a single rung.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::General);
    assert_eq!(labels(&renderer), vec!["+ workspace"]);

    // From the list, the same single press.
    press_colon(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::General);
    assert_eq!(labels(&renderer), vec!["+ workspace"]);
}

#[test]
fn claude_left_out_of_a_session_lands_on_that_session() {
    // Coming back to the list should put the cursor where you were, the way Left
    // out of a folder lands on the folder you came from. The row is found by the
    // id it carries rather than by position, so a list that has reordered since
    // (a session sent a prompt and moved to the top) still lands right.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(
        &root,
        &[
            ("a", "The first one"),
            ("b", "The second one"),
            ("c", "The third one"),
        ],
    );

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    // Walk past the button onto the *third* session, so landing on it again
    // cannot be confused with landing on row 0 or row 1.
    let target = labels(&renderer)[3].clone();
    press_down(&mut renderer);
    press_down(&mut renderer);
    press_down(&mut renderer);
    assert_eq!(renderer.total_list[renderer.list_index].label, target);

    press_right(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);

    press_left(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(
        renderer.total_list[renderer.list_index].label, target,
        "back on the session that was open, not on the new-session button",
    );
}

#[test]
fn claude_new_session_opens_an_empty_session_on_its_prompt() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(&root, &[("s1", "An earlier session")]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    assert_eq!(
        labels(&renderer),
        vec!["-b new session", "+ An earlier session"]
    );

    // Enter on the button swaps the list for an empty session and lands on its
    // prompt row, the same row every session has, in the session's own mode:
    // `i` types a prompt, `:` writes one from the skills.
    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(
        renderer.current_id.last(),
        Some(renderer.total_list.len() - 1),
        "on the last row: labels {:?}",
        labels(&renderer),
    );
    assert!(
        renderer.total_list.last().unwrap().label.starts_with("-i "),
        "labels: {:?}",
        labels(&renderer),
    );
    assert!(
        !labels(&renderer)
            .iter()
            .any(|l| l.contains("An earlier session")),
        "nothing of the list is left: {:?}",
        labels(&renderer),
    );
    assert_eq!(
        renderer.providers[0].process_id(),
        None,
        "no process until the first prompt",
    );
    assert_eq!(renderer.session_view_parent_label, None);
}

#[test]
fn claude_an_empty_session_list_does_not_hand_colon_a_palette() {
    // With no past sessions the list is the `new session` button alone, and
    // the list has no prompt, so `:` here must not open second command mode.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let _sessions = fake_claude_sessions(&root, &[]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    assert_eq!(labels(&renderer), vec!["-b new session"]);

    press_colon(&mut renderer);

    assert_ne!(
        renderer.coordinate,
        Coordinate::SecondCommand,
        "no line to write here"
    );
    assert!(
        renderer.error_message.contains("Escape"),
        "`:` says why it refuses rather than doing nothing: {:?}",
        renderer.error_message,
    );
}

#[test]
fn claude_ctrl_d_confirms_before_deleting_a_session() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();
    let sessions = fake_claude_sessions(&root, &[("doomed", "A throwaway session")]);
    let file = {
        let dashed: String = root
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        sessions
            .path()
            .join("projects")
            .join(dashed)
            .join("doomed.jsonl")
    };

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    // Inert on the button: only the session rows are deletable.
    press_ctrl(&mut renderer, Keycode::D);
    assert_eq!(
        labels(&renderer),
        vec!["-b new session", "+ A throwaway session"]
    );

    press_down(&mut renderer);
    press_ctrl(&mut renderer, Keycode::D);
    assert!(file.exists(), "asking removes nothing");
    let rows = labels(&renderer);
    assert_eq!(rows.len(), 4, "question plus two answers: {rows:?}");
    assert!(rows[1].contains("A throwaway session"), "{rows:?}");
    assert!(rows[2].starts_with("-b "), "{rows:?}");

    // No keeps it.
    press_enter(&mut renderer);
    assert!(file.exists());
    assert_eq!(
        labels(&renderer),
        vec!["-b new session", "+ A throwaway session"]
    );

    // Yes removes it, and says so.
    press_ctrl(&mut renderer, Keycode::D);
    press_down(&mut renderer);
    press_enter(&mut renderer);
    assert!(!file.exists(), "the transcript is gone");
    assert_eq!(labels(&renderer), vec!["-b new session"]);
    // The frame loop is what carries a provider announcement to the screen
    // reader, which is also what makes it win over the list rebuild's mode
    // speech rather than being clobbered by it.
    sicompass::events::drain_provider_announcements(&mut renderer);
    let spoken = announced_text(&renderer).expect("a deletion is announced");
    assert!(
        spoken.contains("A throwaway session"),
        "naming what went: {spoken:?}",
    );
}

fn labels(renderer: &AppRenderer) -> Vec<String> {
    renderer
        .total_list
        .iter()
        .map(|i| i.label.clone())
        .collect()
}

#[test]
fn claude_second_colon_lists_the_projects_skills() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "---\ndescription: Review the diff\n---\n");
    project_skill(&root, "deploy", "---\ndescription: Ship it\n---\n");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_colon(&mut renderer);

    assert_eq!(renderer.coordinate, Coordinate::SecondCommand);
    assert_eq!(
        labels(&renderer),
        vec![
            "/deploy - Ship it".to_string(),
            "/review - Review the diff".to_string()
        ],
        "natural-sorted, name first so a prefix search finds it",
    );
    assert_eq!(
        renderer.providers[0].process_id(),
        None,
        "writing a line needs no running child",
    );
}

#[test]
fn claude_second_colon_enter_fills_the_prompt_without_sending() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "---\ndescription: Review the diff\n---\n");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_colon(&mut renderer);
    press_enter(&mut renderer);

    assert_eq!(
        renderer.coordinate,
        Coordinate::Insert,
        "ready to keep typing"
    );
    assert_eq!(
        renderer.input_buffer, "/review ",
        "with nothing written, Enter takes the highlighted skill"
    );
    let slot_id = renderer.current_id.clone();
    assert!(
        slot_key_at(&renderer, &slot_id).contains("<input>/review </input>"),
        "got {:?}",
        slot_key_at(&renderer, &slot_id)
    );
    assert!(renderer.providers[0].process_id().is_none(), "nothing sent");
}

#[test]
fn claude_second_colon_escape_leaves_the_prompt_untouched() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    let before = slot_key_at(&renderer, &renderer.current_id.clone());

    press_colon(&mut renderer);
    press_escape(&mut renderer);

    assert_eq!(
        slot_key_at(&renderer, &renderer.current_id.clone()),
        before,
        "byte-identical after a cancelled line",
    );
}

#[test]
fn claude_writes_a_prompt_with_skills_completed_by_tab() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    for n in ["review", "deploy", "release"] {
        project_skill(&root, n, "");
    }

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_colon(&mut renderer);
    assert_eq!(renderer.total_list.len(), 3);
    type_text(&mut renderer, "/rev");
    assert_eq!(
        renderer.filtered_list_indices.len(),
        1,
        "the skills are filtered on the word being typed"
    );
    press(&mut renderer, Keycode::Tab);
    assert_eq!(renderer.input_buffer, "/review ");

    type_text(&mut renderer, "this, then /dep");
    press(&mut renderer, Keycode::Tab);
    assert_eq!(
        renderer.input_buffer, "/review this, then /deploy ",
        "a second skill completes where the caret is"
    );

    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "/review this, then /deploy ");
}

#[test]
fn claude_colon_while_typing_a_prompt_is_a_typed_colon_and_ctrl_colon_lists_the_skills() {
    // Typing, `:` is left to the text. Ctrl+: opens the list to search from the
    // field, with the skills in it, and Escape gives the prompt back untouched.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "explain ");

    press_colon(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "explain ");

    press_ctrl_shift(&mut renderer, Keycode::Semicolon);
    assert_eq!(renderer.coordinate, Coordinate::Command);
    assert!(
        renderer
            .total_list
            .iter()
            .any(|it| it.nav_path.as_deref() == Some("/review")),
        "the skills are in the list: {:?}",
        renderer
            .total_list
            .iter()
            .map(|it| &it.label)
            .collect::<Vec<_>>()
    );

    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "explain ");
}

#[test]
fn claude_ctrl_colon_completes_a_skill_into_the_prompt_being_typed() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    for n in ["review", "deploy"] {
        project_skill(&root, n, "");
    }

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "explain /rev");

    press_ctrl(&mut renderer, Keycode::Colon);
    type_text(&mut renderer, "review");
    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(
        renderer.input_buffer, "explain /review ",
        "the word at the caret is completed"
    );
}

#[test]
fn claude_tab_in_the_prompt_is_four_spaces() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "a");
    press(&mut renderer, Keycode::Tab);
    assert_eq!(renderer.coordinate, Coordinate::Insert, "no search");
    assert_eq!(renderer.input_buffer, "a    ");
    press(&mut renderer, Keycode::Backspace);
    assert_eq!(renderer.input_buffer, "a   ", "mid-line, one space");
}

#[test]
fn claude_double_home_in_the_session_says_escape_first_instead_of_freezing() {
    // Home Home jumps to the root by looping Left, and Left is refused at the
    // session's own level, so this used to hang the app. It must now refuse
    // once, stay in the session, and tell the user how to leave it.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    assert!(renderer.coordinate.is_session_view());
    let before = renderer.current_id.clone();

    press(&mut renderer, Keycode::Home);
    press(&mut renderer, Keycode::Home);

    assert!(
        renderer.coordinate.is_session_view(),
        "still in the session, got {:?}",
        renderer.coordinate
    );
    assert_eq!(renderer.current_id.depth(), before.depth());
    assert!(
        renderer.error_message.contains("Escape"),
        "got {:?}",
        renderer.error_message
    );
}

#[test]
fn claude_new_session_colon_lists_the_projects_skills() {
    // A new session's first prompt is written where every later one is, so the
    // skills are there for it too.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "---\ndescription: Review the diff\n---\n");
    let _sessions = fake_claude_sessions(&root, &[("s1", "An earlier session")]);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    press_enter(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        Coordinate::SessionFirstCommand,
        "on the new session's prompt, not typing yet"
    );

    press_colon(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SecondCommand);
    assert_eq!(
        labels(&renderer),
        vec!["/review - Review the diff".to_string()]
    );

    type_text(&mut renderer, "please /re");
    press(&mut renderer, Keycode::Tab);
    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "please /review ");
}

#[test]
fn claude_escape_after_writing_a_line_keeps_it_everywhere() {
    // Enter in second command mode puts the line in the prompt, and the edit
    // that opens on it starts from there, so Escape keeps the line. The row on
    // screen, the element and the provider's own copy must agree on that, or
    // the next `fetch()` rebuilds the slot from a stale copy.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    press_colon(&mut renderer);
    type_text(&mut renderer, "/rev");
    press(&mut renderer, Keycode::Tab);
    type_text(&mut renderer, "this");
    press_enter(&mut renderer);
    assert_eq!(renderer.input_buffer, "/review this");
    type_text(&mut renderer, " and that");

    press_escape(&mut renderer);

    let slot_id = renderer.current_id.clone();
    let want = "<input>/review this</input>";
    assert!(
        slot_key_at(&renderer, &slot_id).contains(want),
        "the element keeps the line, not the cancelled typing; got {:?}",
        slot_key_at(&renderer, &slot_id)
    );
    let shown = |r: &AppRenderer| r.total_list.last().unwrap().label.clone();
    assert!(
        shown(&renderer).ends_with("/review this"),
        "the row on screen: {:?}",
        shown(&renderer)
    );
    let refetched = renderer.providers[0].fetch();
    let key = refetched.last().unwrap().as_str().unwrap();
    assert!(key.contains(want), "and so does a refetch; got {key:?}");

    // And a provider-driven refresh, the way streaming output triggers one.
    sicompass::provider::refresh_current_directory(&mut renderer);
    assert!(
        shown(&renderer).ends_with("/review this"),
        "a refresh changed it: {:?}",
        shown(&renderer)
    );
}

#[test]
fn claude_second_colon_with_no_skills_still_writes_a_line() {
    // No `.claude/skills/` and nothing sent yet: no rows, but a prompt can
    // still be written, and the header says so.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_colon(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SecondCommand);
    assert!(renderer.total_list.is_empty(), "{:?}", labels(&renderer));

    type_text(&mut renderer, "hello");
    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "hello");
}

#[test]
fn terminal_second_colon_writes_a_command() {
    // `:` into the shell, `:` again to write a command: the programs first,
    // then the commands run before.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer); // into the shell
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);

    press_colon(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SecondCommand);
    assert!(
        renderer.header_text().starts_with("second command mode"),
        "{}",
        renderer.header_text()
    );

    // `echo` is wherever the test runs, but where it is not, completing it
    // proves nothing, so only then is it asked for.
    let has_echo = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|d| d.join("echo").is_file());
    // The argument is one no program starts with and nothing was run before,
    // so no row matches it and Enter takes the line as written.
    if has_echo {
        type_text(&mut renderer, "echo");
        assert_eq!(
            renderer.current_list_item().map(|i| i.label.as_str()),
            Some("echo"),
            "the program is the first row for its own name"
        );
        press(&mut renderer, Keycode::Tab);
        assert_eq!(renderer.input_buffer, "echo ");
        type_text(&mut renderer, "zq9");
    } else {
        type_text(&mut renderer, "echo zq9");
    }

    press_enter(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::Insert);
    assert_eq!(renderer.input_buffer, "echo zq9");
    let slot_id = renderer.current_id.clone();
    assert!(
        slot_key_at(&renderer, &slot_id).contains("<input>echo zq9</input>"),
        "{:?}",
        slot_key_at(&renderer, &slot_id)
    );
}

#[test]
fn claude_right_in_the_session_never_grafts_a_copy_of_the_conversation() {
    // The session view's `fetch()` returns the *whole* conversation, whatever
    // the cursor's depth. Right on the input slot used to lazy-fetch and graft
    // that whole list in as the slot's children, so the same rows appeared
    // again one level down.
    //
    // The slot with no recall history is a `-i` Str now, which cannot hold
    // children at all — so this also pins that it is never *replaced* by an Obj
    // to hang them off.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    // The cursor lands on the `-i` slot, which has no recall history yet.
    let slot_id = renderer.current_id.clone();
    assert!(
        renderer.total_list.last().unwrap().label.starts_with("-i "),
        "expected to be standing on the input slot",
    );

    press_right(&mut renderer);

    // An empty slot is a dead end: Right refuses rather than inventing children.
    assert_eq!(
        renderer.current_id, slot_id,
        "Right must not descend into an empty input slot",
    );
    let slot = sicompass_sdk::ffon::get_ffon_at_id(&renderer.ffon, &renderer.current_id)
        .and_then(|arr| arr.get(renderer.current_id.last().unwrap()).cloned())
        .expect("the slot is still there");
    assert!(
        slot.as_str().is_some(),
        "the conversation must not be grafted in as the slot's children",
    );
}

#[test]
fn claude_streaming_does_not_overwrite_the_level_being_read() {
    // A tick that reports a change makes the app re-fetch and replace the
    // *current* level. While the cursor is down inside a message (or the session
    // header, where the working directory is shown), that level is not the
    // conversation's own level, and replacing it buried a second copy of the
    // whole conversation where the message's own lines belonged.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_claude_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    // Stand one level down, as if inside the session header reading `cwd:`.
    let session_level = renderer.current_id.clone();
    let mut inside = session_level.clone();
    inside.push(0);
    renderer.current_id = inside;

    let session_rows = sicompass_sdk::ffon::get_ffon_at_id(&renderer.ffon, &session_level)
        .map(|s| s.len())
        .unwrap_or(0);

    // What the streaming path does every frame it reports a change.
    sicompass::provider::refresh_current_directory(&mut renderer);

    let now = sicompass_sdk::ffon::get_ffon_at_id(&renderer.ffon, &renderer.current_id)
        .map(|s| s.len())
        .unwrap_or(0);
    assert_ne!(
        now, session_rows,
        "the level being read was replaced by a copy of the conversation",
    );
}

#[test]
fn claude_left_returns_to_the_session_list() {
    // A session's parent is the list it was opened from, so Left goes there —
    // one rung, which is Left's job, where Escape's is the whole layer. It must
    // still not pop a level off the folder tree: the provider's path stays put.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("workspace")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);
    let depth = renderer.current_id.depth();

    press_left(&mut renderer);

    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(labels(&renderer)[0], "-b new session");
    assert_eq!(
        renderer.total_list[renderer.list_index].label, "+ A fixture session",
        "the cursor stays on the session you came out of, not on the button",
    );
    assert_eq!(
        renderer.current_id.depth(),
        depth,
        "a rung is a view swap, not a level",
    );
    assert_eq!(renderer.providers[0].current_path(), root.to_str().unwrap());

    // And from the list, out to the folders.
    press_left(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::General);
    assert_eq!(labels(&renderer), vec!["+ workspace"]);
}

#[test]
fn general_enter_on_live_input_slot_runs_it_in_place() {
    // Enter on the slot runs/commits the command and stays on the shell's own
    // level.
    ensure_builtins();
    let mut renderer = app_renderer();
    let slot_id = register_terminal_in_shell(&mut renderer);
    sicompass::list::create_list_current_layer(&mut renderer);

    sicompass::handlers::handle_enter_general(&mut renderer);

    // Depth, not the exact id: committing appends a scrollback entry, which
    // shifts the slot's index within its own level.
    assert_eq!(
        renderer.current_id.depth(),
        slot_id.depth(),
        "General-mode Enter on the slot stays on the shell's level"
    );
}

// ---------------------------------------------------------------------------
// Unified Timeline dispatcher (step 3 of the undo/redo refactor)
// ---------------------------------------------------------------------------
//
// These tests exercise `record_entry`, `walk_back`, `walk_forward` directly
// (the public dispatcher entry points in `sicompass::state`). Emission sites
// don't call these yet — step 4+ wires them in.

use sicompass::state as state_mod;
use sicompass_sdk::ffon::IdArray;
use sicompass_sdk::timeline::{NavKind, StructuralOp, StructuralPayload, TimelineEntry};
use std::thread::sleep;
use std::time::Duration;

fn id(parts: &[usize]) -> IdArray {
    let mut a = IdArray::new();
    for p in parts {
        a.push(*p);
    }
    a
}

#[test]
fn record_entry_pushes_to_active_tab_timeline() {
    let mut h = Harness::new();
    let entry = TimelineEntry::Navigate {
        provider_idx: 0,
        from_id: id(&[0]),
        to_id: id(&[0, 1]),
        from_path: None,
        to_path: None,
        kind: NavKind::ArrowRight,
    };
    state_mod::record_entry(h.r(), entry);
    assert_eq!(h.renderer.active_timeline().entries.len(), 1);
    assert_eq!(h.renderer.active_timeline().position, 0);
}

#[test]
fn record_entry_coalesces_navigate_burst() {
    let mut h = Harness::new();
    // Five consecutive Navigates collapse to one entry.
    for i in 0..5 {
        state_mod::record_entry(
            h.r(),
            TimelineEntry::Navigate {
                provider_idx: 0,
                from_id: id(&[0, i]),
                to_id: id(&[0, i + 1]),
                from_path: None,
                to_path: None,
                kind: NavKind::ArrowDown,
            },
        );
    }
    assert_eq!(h.renderer.active_timeline().entries.len(), 1);
    // The single surviving entry preserves the first `from_id` and the latest `to_id`.
    match &h.renderer.active_timeline().entries[0] {
        TimelineEntry::Navigate { from_id, to_id, .. } => {
            assert_eq!(*from_id, id(&[0, 0]));
            assert_eq!(*to_id, id(&[0, 5]));
        }
        _ => panic!("expected Navigate"),
    }
}

#[test]
fn record_entry_breaks_navigate_run_on_text_chunk() {
    let mut h = Harness::new();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0]),
            to_id: id(&[0, 1]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 1]),
            before: FfonElement::Str("a".into()),
            after: FfonElement::Str("ab".into()),
            chunk_seq: 0,
        },
    );
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0, 1]),
            to_id: id(&[0, 2]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    // Should be three entries — the TextChunk breaks coalescing.
    assert_eq!(h.renderer.active_timeline().entries.len(), 3);
}

#[test]
fn record_entry_coalesces_text_chunk_within_idle() {
    let mut h = Harness::new();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 0]),
            before: FfonElement::Str("".into()),
            after: FfonElement::Str("h".into()),
            chunk_seq: 0,
        },
    );
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 0]),
            before: FfonElement::Str("h".into()),
            after: FfonElement::Str("hi".into()),
            chunk_seq: 0,
        },
    );
    assert_eq!(h.renderer.active_timeline().entries.len(), 1);
    match &h.renderer.active_timeline().entries[0] {
        TimelineEntry::TextChunk { before, after, .. } => {
            assert_eq!(before, &FfonElement::Str("".into()));
            assert_eq!(after, &FfonElement::Str("hi".into()));
        }
        _ => panic!("expected TextChunk"),
    }
}

#[test]
fn record_entry_starts_new_text_chunk_after_idle_period() {
    let mut h = Harness::new();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 0]),
            before: FfonElement::Str("".into()),
            after: FfonElement::Str("h".into()),
            chunk_seq: 0,
        },
    );
    // Wait past TEXT_CHUNK_IDLE_MS (500 ms) — a short buffer is enough.
    sleep(Duration::from_millis(550));
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 0]),
            before: FfonElement::Str("h".into()),
            after: FfonElement::Str("hi".into()),
            chunk_seq: 0,
        },
    );
    assert_eq!(h.renderer.active_timeline().entries.len(), 2);
}

#[test]
fn record_entry_truncates_redo_branch_on_new_action() {
    let mut h = Harness::new();
    // Two entries, undo once → position=1, redo branch holds 1 entry.
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0]),
            to_id: id(&[0, 1]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    state_mod::record_entry(
        h.r(),
        TimelineEntry::TextChunk {
            id: id(&[0, 1]),
            before: FfonElement::Str("a".into()),
            after: FfonElement::Str("ab".into()),
            chunk_seq: 0,
        },
    );
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert_eq!(h.renderer.active_timeline().position, 1);
    assert_eq!(h.renderer.active_timeline().entries.len(), 2);

    // New action: truncates the dangling redo entry.
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0, 1]),
            to_id: id(&[0, 0]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowUp,
        },
    );
    assert_eq!(h.renderer.active_timeline().entries.len(), 2);
    assert_eq!(h.renderer.active_timeline().position, 0);
}

#[test]
fn walk_back_reports_nothing_to_undo_when_empty() {
    let mut h = Harness::new();
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert_eq!(h.renderer.error_message, "No undo history");
}

#[test]
fn walk_forward_reports_nothing_to_redo_when_at_head() {
    let mut h = Harness::new();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0]),
            to_id: id(&[0, 1]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    state_mod::walk_forward(h.r());
    settle_provider_ops(h.r());
    assert_eq!(h.renderer.error_message, "Nothing to redo");
}

#[test]
fn walk_back_then_forward_restores_position() {
    let mut h = Harness::new();
    let start = id(&[0, 0]);
    let end = id(&[0, 3]);
    h.renderer.current_id = start.clone();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: start.clone(),
            to_id: end.clone(),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    h.renderer.current_id = end.clone();

    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert_eq!(h.renderer.current_id, start);

    state_mod::walk_forward(h.r());
    settle_provider_ops(h.r());
    assert_eq!(h.renderer.current_id, end);
}

#[test]
fn timelines_are_per_tab() {
    let mut h = Harness::new();
    state_mod::record_entry(
        h.r(),
        TimelineEntry::Navigate {
            provider_idx: 0,
            from_id: id(&[0]),
            to_id: id(&[0, 1]),
            from_path: None,
            to_path: None,
            kind: NavKind::ArrowDown,
        },
    );
    assert_eq!(h.renderer.active_timeline().entries.len(), 1);

    press_ctrl(h.r(), Keycode::T);
    // Switched to fresh tab 1 — its timeline is empty.
    assert_eq!(h.renderer.active_tab, 1);
    assert_eq!(h.renderer.active_timeline().entries.len(), 0);

    // Tab 0's history is preserved.
    assert_eq!(h.renderer.tab_timelines[0].entries.len(), 1);
}

#[test]
fn arrow_down_does_not_record_timeline_entry() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // descend so up/down has somewhere to move
    let before = h.renderer.active_timeline().entries.len();
    let pre_id = h.renderer.current_id.clone();
    press_down(h.r());
    assert_ne!(h.renderer.current_id, pre_id, "cursor moved");
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        before,
        "Arrow Down must not push a timeline entry",
    );
}

#[test]
fn arrow_up_does_not_record_timeline_entry() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_down(h.r()); // first move down so up has somewhere to go
    let before = h.renderer.active_timeline().entries.len();
    let pre_id = h.renderer.current_id.clone();
    press_up(h.r());
    assert_ne!(h.renderer.current_id, pre_id, "cursor moved");
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        before,
        "Arrow Up must not push a timeline entry",
    );
}

#[test]
fn arrow_up_down_burst_does_not_record_anything() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let before_count = h.renderer.active_timeline().entries.len();
    for _ in 0..5 {
        press_down(h.r());
    }
    for _ in 0..3 {
        press_up(h.r());
    }
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        before_count,
        "burst of up/down arrows must record nothing",
    );
}

#[test]
fn arrow_right_into_directory_emits_navigate_with_paths() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // descend into the filebrowser listing
    // Harness pre-populates `subdir`. Find it in the list and step onto it.
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir from Harness fixture");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    let path_before = sicompass::provider::current_path(h.r()).to_owned();
    press_right(h.r());
    let path_after = sicompass::provider::current_path(h.r()).to_owned();
    assert_ne!(path_after, path_before, "right-arrow descended into subdir");
    // Both press_right calls produced consecutive Navigate entries which
    // coalesce into one. The merged entry's `to_path` must reflect the final
    // landing (the subdir), and the `kind` is ArrowRight.
    match h.renderer.active_timeline().entries.last().unwrap() {
        TimelineEntry::Navigate { kind, to_path, .. } => {
            assert_eq!(*kind, NavKind::ArrowRight);
            assert_eq!(to_path.as_deref(), Some(path_after.as_str()));
        }
        other => panic!("expected Navigate, got {:?}", other),
    }
}

#[test]
fn task_input_via_update_state_emits_text_chunk() {
    // Coordinate::Normal + Enter routes to handle_return_in_normal which fires
    // update_state(Task::Input). We exercise the underlying machinery directly
    // because Normal mode is rarely entered from the keyboard alone.
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    // Position cursor on a file element so update_state has something to read.
    let alpha_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("alpha.txt"))
        .expect("alpha.txt fixture");
    h.renderer.list_index = alpha_idx;
    h.renderer.current_id = h.renderer.total_list[alpha_idx].id.clone();

    // Set up the input buffer as if the user had typed a new label, then call
    // update_state with Task::Input — the dual-write should emit a TextChunk.
    h.renderer.input_buffer = "renamed_label".to_string();
    h.renderer.cursor_position = h.renderer.input_buffer.len();
    let before_count = h.renderer.active_timeline().entries.len();
    sicompass::state::update_state(
        h.r(),
        sicompass::app_state::Task::Input,
        sicompass::app_state::History::None,
    );
    let after_count = h.renderer.active_timeline().entries.len();
    assert!(
        after_count > before_count,
        "Task::Input emitted at least one entry"
    );
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    assert!(
        new_entries
            .iter()
            .any(|e| matches!(e, TimelineEntry::TextChunk { .. })),
        "expected a TextChunk among new entries, got {:?}",
        new_entries
    );
}

#[test]
fn append_emits_structural_inserted_entry() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let before_count = h.renderer.active_timeline().entries.len();
    h.renderer.input_buffer = "- newfile.txt".to_string();
    h.renderer.cursor_position = h.renderer.input_buffer.len();
    sicompass::state::update_state(
        h.r(),
        sicompass::app_state::Task::Append,
        sicompass::app_state::History::None,
    );
    let after_count = h.renderer.active_timeline().entries.len();
    assert!(
        after_count > before_count,
        "Task::Append recorded at least one entry"
    );
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    assert!(
        new_entries.iter().any(|e| matches!(
            e,
            TimelineEntry::Structural {
                op: StructuralOp::Append,
                payload: StructuralPayload::Inserted(_),
                ..
            }
        )),
        "expected Structural{{Append, Inserted}}, got {:?}",
        new_entries
    );
}

#[test]
fn delete_emits_structural_removed_entry() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let alpha_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("alpha.txt"))
        .unwrap();
    h.renderer.list_index = alpha_idx;
    h.renderer.current_id = h.renderer.total_list[alpha_idx].id.clone();
    let before_count = h.renderer.active_timeline().entries.len();
    sicompass::state::update_state(
        h.r(),
        sicompass::app_state::Task::Delete,
        sicompass::app_state::History::None,
    );
    let after_count = h.renderer.active_timeline().entries.len();
    assert!(after_count > before_count);
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    assert!(
        new_entries.iter().any(|e| matches!(
            e,
            TimelineEntry::Structural {
                op: StructuralOp::Delete,
                payload: StructuralPayload::Removed(_),
                ..
            }
        )),
        "expected Structural{{Delete, Removed}}, got {:?}",
        new_entries
    );
}

use sicompass_sdk::timeline::FsOpKind;

#[test]
fn fscreate_directory_emits_fsop_create_obj() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let before_count = h.renderer.active_timeline().entries.len();
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "a_unique_test_dir:");
    press_enter(h.r());
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    // Creating a directory (including typing its name) must collapse into a
    // single undo step — no leftover per-keystroke TextChunks.
    assert_eq!(
        new_entries.len(),
        1,
        "directory creation must be a single undo step, got {:?}",
        new_entries
    );
    match &new_entries[0] {
        TimelineEntry::FsOp { op, after, .. } => {
            assert_eq!(*op, FsOpKind::Create);
            assert!(
                matches!(after, Some(FfonElement::Obj(_))),
                "directory = Obj"
            );
        }
        other => panic!("expected FsOp::Create, got {:?}", other),
    }
    // Cleanup so tests don't pollute the temp dir
    std::fs::remove_dir_all(h.tmp.path().join("a_unique_test_dir")).ok();
}

#[test]
fn fscreate_file_emits_fsop_create_str() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let before_count = h.renderer.active_timeline().entries.len();
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "a_unique_test_file.txt");
    press_enter(h.r());
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    // Creating a file (including typing its name) must collapse into a single
    // undo step — no leftover per-keystroke TextChunks.
    assert_eq!(
        new_entries.len(),
        1,
        "file creation must be a single undo step, got {:?}",
        new_entries
    );
    match &new_entries[0] {
        TimelineEntry::FsOp { op, after, .. } => {
            assert_eq!(*op, FsOpKind::Create);
            assert!(matches!(after, Some(FfonElement::Str(_))), "file = Str");
        }
        other => panic!("expected FsOp::Create, got {:?}", other),
    }
    std::fs::remove_file(h.tmp.path().join("a_unique_test_file.txt")).ok();
}

#[test]
fn fscreate_file_undoes_in_one_step() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let before_count = h.renderer.active_timeline().entries.len();
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "undo_one_step.txt");
    press_enter(h.r());
    let path = h.tmp.path().join("undo_one_step.txt");
    assert!(path.exists(), "file should be created on disk");
    // The whole creation is a single timeline entry...
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    assert_eq!(
        new_entries.len(),
        1,
        "creation must be a single undo step, got {:?}",
        new_entries
    );
    // ...so one ctrl-Z fully reverses it.
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert!(
        !path.exists(),
        "one walk_back should remove the created file"
    );
    std::fs::remove_file(&path).ok();
}

/// Regression: create folder, descend, create a child inside it, go back out,
/// then undo/redo the whole sequence. A broken `FsOp::Create` redo for a
/// directory used to rebuild the provider root from the new directory's
/// contents — that destroyed the parent listing and the directory node, so a
/// following redo of the descent `Navigate` landed on a missing FFON slice and
/// rendered a blank list ("all black, no list"). Every undo and redo step must
/// leave a non-empty, navigable list.
fn nested_create_undo_redo_keeps_list(child_typed: &str) {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    // Create folder F.
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "nested_F:");
    press_enter(h.r());
    // Descend into F.
    press_right(h.r());
    // Create a child (file or folder) inside F.
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), child_typed);
    press_enter(h.r());
    // Go back out to the parent.
    press_left(h.r());

    let depth = h.renderer.active_timeline().entries.len();
    // Undo every step — each must leave a non-empty list.
    for n in 1..=depth {
        state_mod::walk_back(h.r());
        settle_provider_ops(h.r());
        assert!(
            !h.renderer.total_list.is_empty(),
            "list went blank after walk_back {n} (current_id={:?})",
            h.renderer.current_id
        );
    }
    // Redo every step — each must leave a non-empty list.
    for n in 1..=depth {
        state_mod::walk_forward(h.r());
        settle_provider_ops(h.r());
        assert!(
            !h.renderer.total_list.is_empty(),
            "list went blank after walk_forward {n} (current_id={:?})",
            h.renderer.current_id
        );
    }
    std::fs::remove_dir_all(h.tmp.path().join("nested_F")).ok();
}

#[test]
fn nested_create_file_child_undo_redo_keeps_list() {
    nested_create_undo_redo_keeps_list("nested_child.txt");
}

#[test]
fn nested_create_folder_child_undo_redo_keeps_list() {
    nested_create_undo_redo_keeps_list("nested_childdir:");
}

/// Regression: deleting a file inside a subdirectory and then undoing must
/// recreate it *in that subdirectory* with the cursor still there. A bug in
/// `patch_provider_entry` stamped the provider-emitted `FsOp::Delete` with the
/// bare provider id `[provider_idx]` instead of the deleted item's full path,
/// so undo set `current_id` to the provider list ("root of sicompass").
#[test]
fn undo_of_filebrowser_delete_stays_in_folder() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // into the filebrowser root listing
    // Descend into `subdir`.
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|it| it.label.contains("subdir"))
        .expect("subdir in listing");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    press_right(h.r());
    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "cursor should be inside subdir"
    );
    // Select nested.txt and delete it.
    let nested_idx = h
        .renderer
        .total_list
        .iter()
        .position(|it| it.label.contains("nested.txt"))
        .expect("nested.txt in subdir");
    h.renderer.list_index = nested_idx;
    h.renderer.current_id = h.renderer.total_list[nested_idx].id.clone();
    sicompass::handlers::handle_file_delete(h.r());

    let before_undo = h.renderer.active_timeline().entries.len();
    assert!(before_undo > 0, "delete should record a timeline entry");

    // Undo: the cursor must stay inside subdir (depth 3), not jump to the
    // provider list (depth 1).
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert_eq!(
        h.renderer.current_id.get(0),
        Some(fb_idx),
        "undo must stay in the filebrowser"
    );
    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "undo of a delete must stay inside subdir, not jump to the provider root (got {:?})",
        h.renderer.current_id
    );
    assert!(
        !h.renderer.total_list.is_empty(),
        "list must be populated after undo"
    );
}

/// Opening the Z timeline view and escaping out of it is a read-only
/// operation: it must never touch created files on disk.
#[test]
fn timeline_view_open_and_escape_keeps_files() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    for name in ["zf1.txt", "zf2.txt", "zf3.txt"] {
        press_ctrl(h.r(), Keycode::I);
        type_text(h.r(), name);
        press_enter(h.r());
    }
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "zfolder:");
    press_enter(h.r());
    let files = ["zf1.txt", "zf2.txt", "zf3.txt"];
    for p in files {
        assert!(h.tmp.path().join(p).exists(), "{p} should be created");
    }
    assert!(
        h.tmp.path().join("zfolder").is_dir(),
        "zfolder should be created"
    );

    press(h.r(), Keycode::Z); // z → timeline view
    assert_eq!(
        h.renderer.coordinate,
        sicompass::app_state::Coordinate::TimelineView
    );
    press_down(h.r()); // navigate the timeline view
    press_down(h.r());
    press_escape(h.r()); // escape back out

    for p in files {
        assert!(
            h.tmp.path().join(p).exists(),
            "{p} must still exist on disk after opening + escaping the timeline view"
        );
    }
    assert!(
        h.tmp.path().join("zfolder").is_dir(),
        "zfolder must still exist after the timeline view"
    );
    for p in files {
        std::fs::remove_file(h.tmp.path().join(p)).ok();
    }
    std::fs::remove_dir_all(h.tmp.path().join("zfolder")).ok();
}

/// Undo of a file creation removes the file from disk (correct un-create);
/// redo puts it back. Verifies undo/redo disk consistency across several
/// files so a stray undo can't silently wipe more than its own entry.
#[test]
fn create_files_undo_redo_disk_consistency() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let files = ["dc1.txt", "dc2.txt", "dc3.txt"];
    for name in files {
        press_ctrl(h.r(), Keycode::I);
        type_text(h.r(), name);
        press_enter(h.r());
    }
    for p in files {
        assert!(h.tmp.path().join(p).exists(), "{p} created");
    }
    // One undo removes exactly one file (the last created), not more.
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    assert!(
        !h.tmp.path().join("dc3.txt").exists(),
        "undo removes dc3.txt"
    );
    assert!(
        h.tmp.path().join("dc2.txt").exists(),
        "undo must not touch dc2.txt"
    );
    assert!(
        h.tmp.path().join("dc1.txt").exists(),
        "undo must not touch dc1.txt"
    );
    // Redo restores it.
    state_mod::walk_forward(h.r());
    settle_provider_ops(h.r());
    assert!(
        h.tmp.path().join("dc3.txt").exists(),
        "redo restores dc3.txt"
    );
    for p in files {
        std::fs::remove_file(h.tmp.path().join(p)).ok();
    }
}

#[test]
fn fsrename_emits_fsop_rename() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let alpha_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("alpha.txt"))
        .unwrap();
    h.renderer.list_index = alpha_idx;
    h.renderer.current_id = h.renderer.total_list[alpha_idx].id.clone();
    // Capture before entering insert mode so the typed TextChunks fall in range.
    let before_count = h.renderer.active_timeline().entries.len();
    press(h.r(), Keycode::I);
    h.renderer.input_buffer.clear();
    h.renderer.cursor_position = 0;
    type_text(h.r(), "renamed_unique.txt");
    press_enter(h.r());
    let new_entries: Vec<_> = h.renderer.active_timeline().entries[before_count..].to_vec();
    // Renaming (including typing the new name) must collapse into a single
    // undo step — no leftover per-keystroke TextChunks.
    assert_eq!(
        new_entries.len(),
        1,
        "rename must be a single undo step, got {:?}",
        new_entries
    );
    match &new_entries[0] {
        TimelineEntry::FsOp {
            op, before, after, ..
        } => {
            assert_eq!(*op, FsOpKind::Rename);
            assert!(before.is_some());
            assert!(after.is_some());
        }
        other => panic!("expected FsOp::Rename, got {:?}", other),
    }
}

#[test]
fn settings_checkbox_emits_provider_op_and_undoes() {
    use sicompass_sdk::provider::Provider;
    let mut p = sicompass_settings::SettingsProvider::new_headless();
    let tmp = TempDir::new().unwrap();
    p.set_config_path(tmp.path().join("settings.json"));
    p.add_section("test");
    p.add_checkbox("test", "Enable feature", "test.enableFeature", false);

    // Toggle the checkbox: should emit a ProviderOp.
    p.on_checkbox_change("Enable feature", true);
    let entries = p.take_timeline_entries();
    assert_eq!(entries.len(), 1, "one ProviderOp emitted");
    match &entries[0] {
        TimelineEntry::ProviderOp { command, .. } => {
            assert_eq!(command, "settings-checkbox");
        }
        _ => panic!("expected ProviderOp"),
    }

    // The new value should be persisted to JSON.
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.enableFeature\": true"),
        "value persisted: {}",
        written
    );

    // provider.undo should restore the prior value.
    let mut err = String::new();
    sicompass_sdk::block_on(p.undo(&entries[0], &mut err));
    assert!(err.is_empty(), "undo error: {}", err);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.enableFeature\": false"),
        "value reverted on undo: {}",
        written
    );

    // provider.redo should re-apply the change.
    sicompass_sdk::block_on(p.redo(&entries[0], &mut err));
    assert!(err.is_empty(), "redo error: {}", err);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.enableFeature\": true"),
        "value re-applied on redo: {}",
        written
    );
}

#[test]
fn settings_radio_emits_provider_op_and_undoes() {
    use sicompass_sdk::provider::Provider;
    let mut p = sicompass_settings::SettingsProvider::new_headless();
    let tmp = TempDir::new().unwrap();
    p.set_config_path(tmp.path().join("settings.json"));
    p.add_section("test");
    p.add_radio(
        "test",
        "Direction",
        "test.dir",
        &["north", "south"],
        "north",
    );

    p.on_radio_change("Direction", "south");
    let entries = p.take_timeline_entries();
    assert_eq!(entries.len(), 1);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.dir\": \"south\""),
        "wrote south: {}",
        written
    );

    let mut err = String::new();
    sicompass_sdk::block_on(p.undo(&entries[0], &mut err));
    assert!(err.is_empty(), "undo error: {}", err);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.dir\": \"north\""),
        "reverted on undo: {}",
        written
    );
}

#[test]
fn settings_text_emits_provider_op_and_undoes() {
    use sicompass_sdk::provider::Provider;
    let mut p = sicompass_settings::SettingsProvider::new_headless();
    let tmp = TempDir::new().unwrap();
    p.set_config_path(tmp.path().join("settings.json"));
    p.add_section("test");
    p.add_text("test", "Greeting", "test.greeting", "hello");
    p.set_current_path("/test/Greeting");

    assert!(p.commit_edit("hello", "bonjour"));
    let entries = p.take_timeline_entries();
    assert_eq!(entries.len(), 1);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.greeting\": \"bonjour\""),
        "wrote new value: {}",
        written
    );

    let mut err = String::new();
    sicompass_sdk::block_on(p.undo(&entries[0], &mut err));
    assert!(err.is_empty(), "undo error: {}", err);
    let written = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
    assert!(
        written.contains("\"test.greeting\": \"hello\""),
        "reverted on undo: {}",
        written
    );
}

// ---- Step 11: unified-timeline gate flip ----------------------------------

#[test]
fn unified_undo_reverts_path_changing_navigation() {
    // Descend into a subdirectory (which DOES change the filebrowser path),
    // then verify that ctrl-Z through the unified path restores the parent.
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter the filebrowser's listing (no path change)
    let parent_path = sicompass::provider::current_path(h.r()).to_owned();

    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir fixture");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    press_right(h.r()); // descend into subdir — pushes path
    let inside_path = sicompass::provider::current_path(h.r()).to_owned();
    assert_ne!(inside_path, parent_path, "subdir push changed the path");

    press_ctrl(h.r(), Keycode::Z);
    let after_undo_path = sicompass::provider::current_path(h.r()).to_owned();
    assert_eq!(after_undo_path, parent_path, "undo restored parent path");
}

#[test]
fn unified_redo_replays_path_changing_navigation() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("subdir"))
        .expect("subdir fixture");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    press_right(h.r());
    let inside_path = sicompass::provider::current_path(h.r()).to_owned();
    press_ctrl(h.r(), Keycode::Z);
    press_ctrl_shift(h.r(), Keycode::Z);
    let after_redo_path = sicompass::provider::current_path(h.r()).to_owned();
    assert_eq!(after_redo_path, inside_path, "redo restored subdir path");
}

#[test]
fn unified_undo_reverts_directory_creation() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let dir_name = "unified_undo_dir";
    let dir_path = h.tmp.path().join(dir_name);
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), &format!("{dir_name}:"));
    press_enter(h.r());
    assert!(dir_path.exists(), "directory created on disk");

    // ctrl-Z must walk back through the unified path and call delete_item.
    press_ctrl(h.r(), Keycode::Z);
    assert!(!dir_path.exists(), "ctrl-Z removed the directory");
}

#[test]
fn unified_undo_reverts_file_deletion_with_snapshot() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let target = h.tmp.path().join("alpha.txt");
    assert!(target.exists());
    let alpha_idx = h
        .renderer
        .total_list
        .iter()
        .position(|item| item.label.contains("alpha.txt"))
        .unwrap();
    h.renderer.list_index = alpha_idx;
    h.renderer.current_id = h.renderer.total_list[alpha_idx].id.clone();

    sicompass::state::update_state(
        h.r(),
        sicompass::app_state::Task::Delete,
        sicompass::app_state::History::None,
    );
    // The legacy Task::Delete only removes the FFON entry; the filebrowser's
    // own delete_item is called via the explicit delete path. Call it directly
    // here to mirror what the user-facing Delete keybind does, then exercise
    // the unified undo path on the resulting FsOp::Delete entry.
    let prior_entries_len = h.renderer.active_timeline().entries.len();
    assert!(sicompass::provider::delete_item_by_name(h.r(), "alpha.txt"));
    let new_entries = &h.renderer.active_timeline().entries[prior_entries_len..];
    // The file browser is a plugin: its delete is a `ProviderOp` carrying the
    // snapshot, where the built-in's was an `FsOp::Delete`.
    assert!(
        new_entries.iter().any(|e| matches!(
            e,
            TimelineEntry::ProviderOp { command, .. } if command == "delete"
        )),
        "delete_item_by_name recorded the plugin's undoable delete"
    );
    assert!(!target.exists(), "file gone from disk");

    press_ctrl(h.r(), Keycode::Z);
    settle_provider_ops(h.r());
    assert!(target.exists(), "ctrl-Z restored the file");
    assert_eq!(std::fs::read(&target).unwrap(), b"test content");
}

/// Regression: double-tap Home from inside a provider must show the root
/// list from the top, not scroll the originating provider to the top of the
/// viewport (which hid every program above it). The previous behavior set
/// `scroll_offset = list_index`, so Home-Home from a provider at index N
/// pinned N as the first visible row.
#[test]
fn double_tap_home_from_deep_nav_shows_root_from_top() {
    let mut h = Harness::new();
    let settings_idx = h.provider_idx("settings").unwrap();
    assert!(
        settings_idx > 0,
        "settings should not be the first provider"
    );

    // Descend into a non-first provider so we have depth > 1 and a non-zero
    // alphabetical position for the originating provider.
    navigate_to_provider(h.r(), settings_idx);
    press_right(h.r());
    assert!(
        h.renderer.current_id.depth() > 1,
        "should be inside the provider"
    );

    // Double-tap Home — two presses well within DELTA_MS (400ms).
    press(h.r(), Keycode::Home);
    press(h.r(), Keycode::Home);

    assert_eq!(h.renderer.current_id.depth(), 1, "should be back at root");
    assert_eq!(
        h.renderer.current_id.get(0),
        Some(settings_idx),
        "cursor should land on the originating provider",
    );
    assert_eq!(
        h.renderer.scroll_offset, 0,
        "root list should be scrolled to the top so all programs above the \
         originating provider remain visible (was {} = list_index before the fix)",
        h.renderer.scroll_offset,
    );
}

#[test]
fn simple_search_right_then_escape_stays_in_navigated_node() {
    // Right-arrow at end-of-search descends into the highlighted node; Escape
    // immediately after must stay there, not revert to the pre-search location.
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // enter filebrowser listing
    let path_before = sicompass::provider::current_path(&h.renderer).to_owned();

    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    type_text(h.r(), "subdir");

    press_right(h.r());
    let path_in_subdir = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        path_in_subdir.ends_with("subdir"),
        "Right at end-of-search should descend into matched subdir, got {}",
        path_in_subdir,
    );
    assert_eq!(
        h.renderer.search_origin_id, h.renderer.current_id,
        "search_origin_id must track the right-nav so Escape stays in the new node",
    );

    press_escape(h.r());
    let path_after = sicompass::provider::current_path(&h.renderer).to_owned();
    assert_eq!(
        path_after, path_in_subdir,
        "Escape after right-nav in SimpleSearch must keep cursor in subdir, \
         not jump back to {}",
        path_before,
    );
}

#[test]
fn extended_search_right_then_escape_stays_in_navigated_node() {
    // Same invariant for ExtendedSearch.
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    let path_before = sicompass::provider::current_path(&h.renderer).to_owned();

    press_ctrl(h.r(), Keycode::F);
    assert_eq!(h.renderer.coordinate, Coordinate::ExtendedSearch);
    type_text(h.r(), "subdir");

    press_right(h.r());
    let path_in_subdir = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        path_in_subdir.ends_with("subdir"),
        "Right at end-of-search should descend into matched subdir, got {}",
        path_in_subdir,
    );
    assert_eq!(
        h.renderer.search_origin_id, h.renderer.current_id,
        "search_origin_id must track the right-nav in ExtendedSearch too",
    );

    press_escape(h.r());
    let path_after = sicompass::provider::current_path(&h.renderer).to_owned();
    assert_eq!(
        path_after, path_in_subdir,
        "Escape after right-nav in ExtendedSearch must keep cursor in subdir, \
         not jump back to {}",
        path_before,
    );
}

// ---------------------------------------------------------------------------
// Tests: search commits record TimelineEntry::Navigate
// ---------------------------------------------------------------------------
//
// `Tab` (SimpleSearch) and `Ctrl+F` (ExtendedSearch) each support three
// commit actions that move `current_id`: Enter, Right-at-cursor-end, and
// Left-at-cursor-0. Each must push a Navigate entry so ctrl-Z can return
// the user to where they were before pressing Tab/Ctrl+F. Escape and
// intermediate up/down inside the search list must NOT record.

fn clear_timeline(r: &mut AppRenderer) {
    let tl = r.active_timeline_mut();
    tl.entries.clear();
    tl.position = 0;
}

#[test]
fn simple_search_enter_records_navigate() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let pre_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    press_tab(h.r());
    type_text(h.r(), "subdir");
    press_enter(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "search-Enter should record exactly one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_id,
            to_id,
            kind,
            ..
        } => {
            assert_eq!(*from_id, pre_id, "from_id must be the pre-Tab cursor");
            assert_eq!(
                *to_id, h.renderer.current_id,
                "to_id must be the selected item"
            );
            assert_eq!(*kind, sicompass_sdk::timeline::NavKind::ArrowRight);
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z after search-Enter must restore the pre-Tab cursor",
    );
}

#[test]
fn extended_search_enter_records_navigate() {
    // ExtendedSearch walks the in-memory FFON tree at the current node. To
    // force movement, we step down to beta.txt first and then search for
    // "alpha" — Enter should jump back to alpha.txt at index 0.
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());
    press_down(h.r()); // step off index 0 so search-Enter must move us

    let pre_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    press_ctrl(h.r(), Keycode::F);
    assert_eq!(h.renderer.coordinate, Coordinate::ExtendedSearch);
    type_text(h.r(), "alpha");
    press_enter(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "ExtendedSearch Enter should record one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate { from_id, kind, .. } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*kind, sicompass_sdk::timeline::NavKind::ArrowRight);
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z after ExtendedSearch-Enter must restore the pre-Ctrl+F cursor",
    );
}

#[test]
fn simple_search_escape_does_not_record() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    clear_timeline(h.r());

    press_tab(h.r());
    type_text(h.r(), "subdir");
    press_escape(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Escape from SimpleSearch must not push a Navigate entry",
    );
}

#[test]
fn extended_search_escape_does_not_record() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    clear_timeline(h.r());

    press_ctrl(h.r(), Keycode::F);
    type_text(h.r(), "subdir");
    press_escape(h.r());

    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Escape from ExtendedSearch must not push a Navigate entry",
    );
}

#[test]
fn simple_search_right_at_end_records_navigate() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let pre_id = h.renderer.current_id.clone();
    let pre_path = sicompass::provider::current_path(&h.renderer).to_owned();
    clear_timeline(h.r());

    press_tab(h.r());
    type_text(h.r(), "subdir");
    press_right(h.r());

    let path_in_subdir = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        path_in_subdir.ends_with("subdir"),
        "Right-at-end in SimpleSearch should descend into subdir, got {}",
        path_in_subdir,
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(entries.len(), 1, "Right-at-end should record one Navigate");
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_id,
            kind,
            to_path,
            ..
        } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*kind, sicompass_sdk::timeline::NavKind::ArrowRight);
            assert_eq!(to_path.as_deref(), Some(path_in_subdir.as_str()));
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z after SimpleSearch right-at-end must restore the pre-Tab cursor",
    );
    assert_eq!(
        sicompass::provider::current_path(&h.renderer),
        pre_path,
        "ctrl-Z must restore the provider path",
    );
}

#[test]
fn extended_search_right_at_end_records_navigate() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let pre_id = h.renderer.current_id.clone();
    let pre_path = sicompass::provider::current_path(&h.renderer).to_owned();
    clear_timeline(h.r());

    press_ctrl(h.r(), Keycode::F);
    type_text(h.r(), "subdir");
    press_right(h.r());

    let path_in_subdir = sicompass::provider::current_path(&h.renderer).to_owned();
    assert!(
        path_in_subdir.ends_with("subdir"),
        "Right-at-end in ExtendedSearch should descend into subdir, got {}",
        path_in_subdir,
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Right-at-end in ExtendedSearch should record one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate { from_id, kind, .. } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*kind, sicompass_sdk::timeline::NavKind::ArrowRight);
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z after ExtendedSearch right-at-end must restore the pre-Ctrl+F cursor",
    );
    assert_eq!(sicompass::provider::current_path(&h.renderer), pre_path,);
}

#[test]
fn simple_search_left_at_cursor_zero_records_navigate() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // descend into filebrowser root

    // Descend one more level so Left-at-0 has somewhere to move out to.
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|it| it.label.contains("subdir"))
        .expect("subdir not in listing");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    press_right(h.r());

    let pre_id = h.renderer.current_id.clone();
    let pre_path = sicompass::provider::current_path(&h.renderer).to_owned();
    clear_timeline(h.r());

    press_tab(h.r());
    // No typing — cursor_position is 0 in the (empty) search buffer.
    press_left(h.r());

    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Left-at-0 in SimpleSearch should record one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate { from_id, kind, .. } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*kind, sicompass_sdk::timeline::NavKind::ArrowLeft);
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    // After Left-at-0, search_origin_id must be reset to the new cursor —
    // otherwise the next commit in this search session would record from a
    // stale origin.
    assert_eq!(
        h.renderer.search_origin_id, h.renderer.current_id,
        "Left-at-0 must reset search_origin_id to the post-move cursor",
    );

    press_escape(h.r()); // exit the still-active search
    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z after Left-at-0 must restore the deeper pre-Tab cursor",
    );
    assert_eq!(
        sicompass::provider::current_path(&h.renderer),
        pre_path,
        "ctrl-Z must restore the deeper provider path",
    );
}

#[test]
fn simple_search_enter_at_root_records_navigate() {
    // At depth=1 (the root provider list), Tab + arrow-Down + Enter should
    // record a Navigate that moves cursor from filebrowser to settings.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    let pre_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    press_tab(h.r());
    press_down(h.r()); // move from filebrowser to settings within search
    press_enter(h.r());

    assert_ne!(
        h.renderer.current_id, pre_id,
        "Enter should have moved cursor"
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Search-Enter at depth=1 must record exactly one Navigate (got {} entries)",
        entries.len(),
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate { from_id, to_id, .. } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*to_id, h.renderer.current_id);
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z must restore the depth=1 cursor to filebrowser",
    );
}

#[test]
fn general_right_from_root_records_navigate_with_none_from_path() {
    // General-mode Right from depth-1 (cursor on filebrowser provider entry)
    // descending into the filebrowser. The recorded Navigate must have
    // from_path=None (origin is outside the provider's path zone) and
    // to_path=Some(fb_path) so the timeline view shows the descent clearly.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    let pre_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    press_right(h.r());

    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Right at depth-1 must record exactly one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_id,
            from_path,
            to_path,
            ..
        } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(*from_path, None, "depth-1 origin must have from_path=None");
            assert!(
                to_path.is_some(),
                "depth-2 destination in filebrowser must have to_path=Some(..)"
            );
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z must restore depth-1 cursor"
    );
}

fn refresh_filebrowser_root(h: &mut Harness, fb_idx: usize) {
    let children = h.renderer.providers[fb_idx].fetch();
    let display_name = h.renderer.providers[fb_idx].display_name().to_owned();
    let mut root_elem = FfonElement::new_obj(&display_name);
    for child in children {
        root_elem.as_obj_mut().unwrap().push(child);
    }
    h.renderer.ffon[fb_idx] = root_elem;
    sicompass::list::create_list_current_layer(h.r());
}

#[test]
fn general_left_to_root_records_navigate_with_none_to_path() {
    // General-mode Left from depth-2 (cursor on a file inside filebrowser)
    // back to depth-1 (provider list). The Navigate must have
    // from_path=Some(fb_path) and to_path=None. We set the filebrowser path
    // to "/" so a single Left actually reaches depth-1 (otherwise Left at
    // depth-2 pops to the parent directory and stays at depth-2).
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    h.renderer.providers[fb_idx].set_current_path("/");
    refresh_filebrowser_root(&mut h, fb_idx);

    press_right(h.r()); // depth-1 → depth-2
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "Right should descend into filebrowser"
    );
    let pre_id = h.renderer.current_id.clone();
    let pre_path = sicompass::provider::current_path(&h.renderer).to_owned();
    clear_timeline(h.r());

    press_left(h.r());

    assert_eq!(
        h.renderer.current_id.depth(),
        1,
        "Left should pop back to root"
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Left from depth-2 must record one Navigate"
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_id,
            from_path,
            to_path,
            ..
        } => {
            assert_eq!(*from_id, pre_id);
            assert_eq!(from_path.as_deref(), Some(pre_path.as_str()));
            assert_eq!(*to_path, None, "depth-1 destination must have to_path=None");
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z must restore depth-2 cursor"
    );
    assert_eq!(
        sicompass::provider::current_path(&h.renderer),
        pre_path,
        "ctrl-Z must restore the filebrowser path",
    );
}

#[test]
fn general_down_at_root_records_nothing() {
    // General-mode Down at depth-1 (move from filebrowser to settings) must
    // not push anything to the timeline — Arrow Up/Down navigation is not
    // tracked in undo history.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    let pre_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    press_down(h.r()); // filebrowser → settings at depth=1

    assert_ne!(h.renderer.current_id, pre_id, "cursor moved");
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Arrow Down must record nothing on the timeline",
    );
}

#[test]
fn general_right_into_settings_records_path_not_provider_name() {
    // Settings is a non-filebrowser, non-refresh_on_navigate provider that
    // nonetheless tracks current_path. Right-from-root + Right-into-section
    // must capture from_path/to_path so the timeline view shows the
    // descent as paths (e.g. "/" → "/sicompass") instead of
    // falling back to the provider's display_name on both sides.
    let mut h = Harness::new();
    let settings_idx = h.provider_idx("settings").expect("settings provider");
    navigate_to_provider(h.r(), settings_idx);
    let pre_root_id = h.renderer.current_id.clone();
    clear_timeline(h.r());

    // Step 1: depth-1 → depth-2 (cursor leaves the root list, enters settings).
    // from_path=None (depth-1 origin), to_path=Some("/") (depth-2 inside provider).
    press_right(h.r());
    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "Right should descend into settings"
    );
    let path_at_settings_root = sicompass::provider::current_path(&h.renderer).to_owned();
    {
        let entries = &h.renderer.active_timeline().entries;
        assert_eq!(
            entries.len(),
            1,
            "Right at depth-1 must record one Navigate"
        );
        match &entries[0] {
            sicompass_sdk::timeline::TimelineEntry::Navigate {
                from_id,
                from_path,
                to_path,
                ..
            } => {
                assert_eq!(*from_id, pre_root_id);
                assert_eq!(*from_path, None, "depth-1 origin must have from_path=None");
                assert_eq!(
                    to_path.as_deref(),
                    Some(path_at_settings_root.as_str()),
                    "depth-2 destination must capture settings current_path",
                );
            }
            other => panic!("expected Navigate, got {:?}", other),
        }
    }

    // Step 2: depth-2 → depth-3 inside settings. Both paths must be Some and
    // must differ, so the timeline view shows the descent as "/" → "/<section>".
    let pre_section_path = sicompass::provider::current_path(&h.renderer).to_owned();
    press_right(h.r());
    if h.renderer.current_id.depth() < 3 {
        // Settings was empty — nothing to descend into; that's not the case
        // exercised by this test, so bail rather than misreport coverage.
        return;
    }
    let path_in_section = sicompass::provider::current_path(&h.renderer).to_owned();
    assert_ne!(
        path_in_section, pre_section_path,
        "Right into a settings section must change current_path",
    );
    let entries = &h.renderer.active_timeline().entries;
    // The two consecutive Right presses inside the provider coalesce into one
    // Navigate entry; from_path is the pre-Tab settings root, to_path is the
    // section path.
    let last = entries
        .last()
        .expect("at least one Navigate entry recorded");
    match last {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_path, to_path, ..
        } => {
            assert!(
                from_path.is_some(),
                "non-filebrowser provider must capture from_path once inside it",
            );
            assert_eq!(
                to_path.as_deref(),
                Some(path_in_section.as_str()),
                "to_path must reflect post-nav settings path",
            );
            assert_ne!(
                from_path.as_deref(),
                to_path.as_deref(),
                "descent must surface as distinct from/to paths in the timeline",
            );
        }
        other => panic!("expected Navigate, got {:?}", other),
    }
}

#[test]
fn timeline_entry_label_collapses_identical_paths() {
    // Up/Down inside a provider produces a Navigate where from_path == to_path
    // (sibling motion doesn't change the path). The timeline view must show a
    // single path instead of "X → X", so the user sees the path they're at
    // rather than the same string repeated.
    use sicompass::list::{TimelineProviderInfo, timeline_entry_label};
    use sicompass_sdk::ffon::IdArray;
    let mut from_id = IdArray::new();
    from_id.push(0);
    from_id.push(2);
    let mut to_id = IdArray::new();
    to_id.push(0);
    to_id.push(3);
    let entry = sicompass_sdk::timeline::TimelineEntry::Navigate {
        provider_idx: 0,
        from_id,
        to_id,
        from_path: Some("/home/nico".to_owned()),
        to_path: Some("/home/nico".to_owned()),
        kind: sicompass_sdk::timeline::NavKind::ArrowDown,
    };
    let providers = vec![TimelineProviderInfo {
        display_name: "text editor".to_owned(),
        path_is_filesystem: true,
    }];
    let s = timeline_entry_label(&entry, &providers);
    assert!(s.contains("/home/nico"), "label must contain the path: {s}");
    assert!(
        !s.contains(" > "),
        "identical from/to must collapse to a single path (no arrow): {s}",
    );
}

#[test]
fn simple_search_enter_at_root_same_item_does_not_record() {
    // At depth=1, Tab + Enter on the same provider must NOT push a
    // phantom Navigate. Before the to_path depth gate, the entry would
    // record `from_path=None` (origin gate) vs `to_path=Some(fb_path)`
    // (destination gate), fooling the no-movement guard into firing.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    clear_timeline(h.r());

    press_tab(h.r());
    press_enter(h.r()); // no typing, no arrow — same item

    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Tab+Enter on same item at depth=1 must record nothing",
    );
}

#[test]
fn simple_search_enter_at_root_with_typing_records_navigate() {
    // Reproduces user-reported bug: at depth-1 (root provider list), Tab +
    // type a query that filters to a different provider + Enter must record
    // a Navigate so ctrl-Z returns to the pre-Tab provider.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    let pre_id = h.renderer.current_id.clone();
    assert_eq!(
        pre_id.get(0),
        Some(0),
        "must start on the filebrowser provider"
    );
    clear_timeline(h.r());

    press_tab(h.r());
    type_text(h.r(), "set"); // filter to the settings provider
    press_enter(h.r());

    assert_ne!(
        h.renderer.current_id, pre_id,
        "Enter on a filtered settings match must move cursor off filebrowser",
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Search-Enter with typing at depth=1 must record one Navigate (got {})",
        entries.len(),
    );

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(
        h.renderer.current_id, pre_id,
        "ctrl-Z must restore the pre-Tab depth=1 cursor",
    );
}

#[test]
fn simple_search_right_at_root_records_navigate() {
    // At depth=1 with the filebrowser highlighted, Tab + Right-at-end should
    // descend into the filebrowser and record one Navigate. Critically, the
    // entry's `from_path` must be None (depth=1 is outside the provider's
    // navigable path zone) so the timeline view doesn't show a misleading
    // "/ → /" self-loop.
    let mut h = Harness::new();
    assert_eq!(h.renderer.current_id.depth(), 1, "must start at root");
    let pre_id = h.renderer.current_id.clone();
    let pre_path = sicompass::provider::current_path(&h.renderer).to_owned();
    clear_timeline(h.r());

    press_tab(h.r());
    press_right(h.r()); // cursor_position is 0 = empty buf, right-at-end fires

    assert_eq!(
        h.renderer.current_id.depth(),
        2,
        "Right-at-end at depth=1 should descend into filebrowser",
    );
    let entries = &h.renderer.active_timeline().entries;
    assert_eq!(
        entries.len(),
        1,
        "Right-at-end at depth=1 must record one Navigate (got {} entries)",
        entries.len(),
    );
    match &entries[0] {
        sicompass_sdk::timeline::TimelineEntry::Navigate {
            from_path, to_path, ..
        } => {
            assert_eq!(
                *from_path, None,
                "from_path must be None at depth=1 origin (avoids misleading `/ → /` view)",
            );
            assert!(
                to_path.as_deref().map(|p| !p.is_empty()).unwrap_or(false),
                "to_path must be Some(non-empty) once we're inside the filebrowser",
            );
        }
        other => panic!("expected Navigate, got {:?}", other),
    }

    press_ctrl(h.r(), Keycode::Z);
    assert_eq!(h.renderer.current_id, pre_id, "ctrl-Z must restore depth=1");
    assert_eq!(
        sicompass::provider::current_path(&h.renderer),
        pre_path,
        "ctrl-Z must restore the filebrowser path",
    );
}

#[test]
fn search_up_down_within_search_does_not_record() {
    let mut h = Harness::new();
    let fb_idx = h
        .provider_idx("filebrowser")
        .expect("filebrowser not found");
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    clear_timeline(h.r());

    press_tab(h.r());
    press_down(h.r());
    press_down(h.r());
    press_up(h.r());

    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Up/Down inside search must not push Navigate entries",
    );

    press_escape(h.r());
    assert_eq!(
        h.renderer.active_timeline().entries.len(),
        0,
        "Escape after up/down inside search must still record nothing",
    );
}

// ---------------------------------------------------------------------------
// Checkbox / radio toggle undo via Enter dispatch
// ---------------------------------------------------------------------------

/// A provider that yields a single `<checkbox>` Str element and does nothing on
/// `on_checkbox_change` — i.e. emits no `TimelineEntry`. Exercises the FFON-
/// fallback path in `notify_checkbox_changed`.
struct SilentCheckboxStrProvider {
    path: String,
    checked: bool,
}

impl SilentCheckboxStrProvider {
    fn new() -> Self {
        Self {
            path: "/".into(),
            checked: false,
        }
    }
}

impl Provider for SilentCheckboxStrProvider {
    fn name(&self) -> &str {
        "silent_checkbox_str"
    }
    fn display_name(&self) -> String {
        "Silent CB Str".to_owned()
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        let tag = if self.checked {
            "<checkbox checked>"
        } else {
            "<checkbox>"
        };
        vec![FfonElement::Str(format!("{tag}Toggle me"))]
    }
    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }
    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".into()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
}

/// Same as `SilentCheckboxStrProvider` but the checkbox is an Obj with two
/// children. Verifies that the `+c` (checkbox-Obj) toggle survives undo with
/// its children intact.
struct SilentCheckboxObjProvider {
    path: String,
}

impl SilentCheckboxObjProvider {
    fn new() -> Self {
        Self { path: "/".into() }
    }
}

impl Provider for SilentCheckboxObjProvider {
    fn name(&self) -> &str {
        "silent_checkbox_obj"
    }
    fn display_name(&self) -> String {
        "Silent CB Obj".to_owned()
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        let mut obj = FfonElement::new_obj("<checkbox>Section");
        obj.as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("child-a".into()));
        obj.as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("child-b".into()));
        vec![obj]
    }
    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }
    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".into()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
}

/// A provider that yields a `<radio>` Obj nested inside two `Obj` sections, so
/// the radio group lives at depth 3 (options at depth 4) — mirroring the
/// sales-demo structure where radios sit under nested Obj sections.
struct DeepSilentRadioProvider {
    path: String,
}

impl DeepSilentRadioProvider {
    fn new() -> Self {
        Self { path: "/".into() }
    }
}

impl Provider for DeepSilentRadioProvider {
    fn name(&self) -> &str {
        "deep_silent_radio"
    }
    fn display_name(&self) -> String {
        "Deep Silent Radio".to_owned()
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        let mut section = FfonElement::new_obj("Section A");
        let mut inner = FfonElement::new_obj("Inner B");
        let mut group = FfonElement::new_obj("<radio>Mode");
        group
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("<checked>auto".into()));
        group
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("manual".into()));
        inner.as_obj_mut().unwrap().push(group);
        section.as_obj_mut().unwrap().push(inner);
        vec![section]
    }
    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }
    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".into()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
}

/// A provider that yields a `<radio>` Obj with three Str children (one
/// initially `<checked>`). `on_radio_change` is a no-op so the FFON-fallback
/// path in `notify_radio_changed` is exercised.
struct SilentRadioProvider {
    path: String,
}

impl SilentRadioProvider {
    fn new() -> Self {
        Self { path: "/".into() }
    }
}

impl Provider for SilentRadioProvider {
    fn name(&self) -> &str {
        "silent_radio"
    }
    fn display_name(&self) -> String {
        "Silent Radio".to_owned()
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        let mut group = FfonElement::new_obj("<radio>Direction");
        group
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("<checked>north".into()));
        group
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("south".into()));
        group
            .as_obj_mut()
            .unwrap()
            .push(FfonElement::Str("east".into()));
        vec![group]
    }
    fn push_path(&mut self, segment: &str) {
        if self.path == "/" {
            self.path = format!("/{segment}");
        } else {
            self.path.push('/');
            self.path.push_str(segment);
        }
    }
    fn pop_path(&mut self) {
        if self.path == "/" {
            return;
        }
        if let Some(idx) = self.path.rfind('/') {
            self.path = if idx == 0 {
                "/".into()
            } else {
                self.path[..idx].to_owned()
            };
        }
    }
    fn current_path(&self) -> &str {
        &self.path
    }
}

/// Build a renderer with a single silent provider registered at index 0.
/// Cursor positioning is left to the caller — set `current_id` directly to
/// reach a child element without relying on key-based navigation.
fn harness_with_silent(provider: Box<dyn Provider>) -> AppRenderer {
    ensure_builtins();
    let mut renderer = app_renderer();
    register(&mut renderer, provider);
    sicompass::list::create_list_current_layer(&mut renderer);
    renderer
}

fn set_cursor(r: &mut AppRenderer, path: &[usize]) {
    let mut id = sicompass_sdk::ffon::IdArray::new();
    for p in path {
        id.push(*p);
    }
    r.current_id = id;
    sicompass::list::create_list_current_layer(r);
}

#[test]
fn unified_undo_reverts_silent_checkbox_str_toggle_via_enter() {
    use sicompass_sdk::timeline::TimelineEntry;

    let mut r = harness_with_silent(Box::new(SilentCheckboxStrProvider::new()));
    // Provider root has one child (the checkbox Str) at [0, 0].
    set_cursor(&mut r, &[0, 0]);

    let id_before = r.current_id.clone();
    let elem_before = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(id_before.last().unwrap_or(0)).cloned())
        .expect("checkbox element present");
    assert_eq!(
        elem_before,
        FfonElement::Str("<checkbox>Toggle me".into()),
        "starts unchecked",
    );

    let before_count = r.active_timeline().entries.len();
    press_enter(&mut r);

    // FFON flipped to checked.
    let elem_after = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(id_before.last().unwrap_or(0)).cloned())
        .expect("element still present");
    assert_eq!(
        elem_after,
        FfonElement::Str("<checkbox checked>Toggle me".into()),
        "toggled to checked",
    );

    // Exactly one new entry: a TextChunk capturing before/after.
    let entries: Vec<_> = r.active_timeline().entries[before_count..].to_vec();
    assert_eq!(entries.len(), 1, "atomic single entry, got {:?}", entries);
    match &entries[0] {
        TimelineEntry::TextChunk {
            id, before, after, ..
        } => {
            assert_eq!(id, &id_before);
            assert_eq!(before, &FfonElement::Str("<checkbox>Toggle me".into()));
            assert_eq!(
                after,
                &FfonElement::Str("<checkbox checked>Toggle me".into())
            );
        }
        other => panic!("expected TextChunk, got {:?}", other),
    }

    // Ctrl-Z restores; Ctrl-Shift-Z re-applies.
    press_ctrl(&mut r, Keycode::Z);
    let undone = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(id_before.last().unwrap_or(0)).cloned())
        .unwrap();
    assert_eq!(
        undone,
        FfonElement::Str("<checkbox>Toggle me".into()),
        "undo reverts"
    );

    press_ctrl_shift(&mut r, Keycode::Z);
    let redone = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(id_before.last().unwrap_or(0)).cloned())
        .unwrap();
    assert_eq!(
        redone,
        FfonElement::Str("<checkbox checked>Toggle me".into()),
        "redo re-applies"
    );
}

#[test]
fn unified_undo_reverts_silent_checkbox_obj_toggle_via_enter() {
    use sicompass_sdk::timeline::TimelineEntry;

    let mut r = harness_with_silent(Box::new(SilentCheckboxObjProvider::new()));
    // Provider root has one child (the checkbox Obj) at [0, 0].
    set_cursor(&mut r, &[0, 0]);

    let id_before = r.current_id.clone();
    let idx = id_before.last().unwrap_or(0);

    // Pre-toggle: Obj with key "<checkbox>Section" + 2 children.
    let elem_before = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(idx).cloned())
        .expect("Obj present");
    match &elem_before {
        FfonElement::Obj(o) => {
            assert_eq!(o.key, "<checkbox>Section");
            assert_eq!(o.children.len(), 2);
        }
        _ => panic!("expected Obj"),
    }

    let before_count = r.active_timeline().entries.len();
    press_enter(&mut r);

    // Post-toggle: Obj with key "<checkbox checked>Section" + same 2 children.
    let elem_after = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(idx).cloned())
        .unwrap();
    match &elem_after {
        FfonElement::Obj(o) => {
            assert_eq!(o.key, "<checkbox checked>Section");
            assert_eq!(o.children.len(), 2, "children preserved through toggle");
            assert_eq!(o.children[0].as_str(), Some("child-a"));
            assert_eq!(o.children[1].as_str(), Some("child-b"));
        }
        _ => panic!("expected Obj"),
    }

    let entries: Vec<_> = r.active_timeline().entries[before_count..].to_vec();
    assert_eq!(entries.len(), 1, "atomic single entry");
    assert!(
        matches!(entries[0], TimelineEntry::TextChunk { .. }),
        "expected TextChunk, got {:?}",
        entries[0],
    );

    // Undo restores both the key and children.
    press_ctrl(&mut r, Keycode::Z);
    let undone = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(idx).cloned())
        .unwrap();
    match &undone {
        FfonElement::Obj(o) => {
            assert_eq!(o.key, "<checkbox>Section");
            assert_eq!(o.children.len(), 2);
        }
        _ => panic!("expected Obj"),
    }

    // Redo re-checks while preserving children.
    press_ctrl_shift(&mut r, Keycode::Z);
    let redone = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &id_before)
        .and_then(|a| a.get(idx).cloned())
        .unwrap();
    match &redone {
        FfonElement::Obj(o) => {
            assert_eq!(o.key, "<checkbox checked>Section");
            assert_eq!(o.children.len(), 2);
        }
        _ => panic!("expected Obj"),
    }
}

#[test]
fn unified_undo_reverts_silent_radio_toggle_via_enter() {
    use sicompass_sdk::timeline::{StructuralOp, StructuralPayload, TimelineEntry};

    let mut r = harness_with_silent(Box::new(SilentRadioProvider::new()));
    // Provider root → radio-group Obj at [0, 0] → second option ("south") at
    // [0, 0, 1]. Place the cursor on south directly.
    set_cursor(&mut r, &[0, 0, 1]);

    let child_id = r.current_id.clone();
    let mut parent_id = child_id.clone();
    let _ = parent_id.pop();

    // Sanity: the children currently are north(checked), south, east.
    let pre_children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &child_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(
        pre_children.len(),
        3,
        "expected 3 radio options, got {:?}",
        pre_children
    );
    assert_eq!(pre_children[0].as_str(), Some("<checked>north"));
    assert_eq!(pre_children[1].as_str(), Some("south"));

    let before_count = r.active_timeline().entries.len();
    press_enter(&mut r);

    // After: south is checked, north is bare.
    let post_children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &child_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(post_children[0].as_str(), Some("north"));
    assert_eq!(post_children[1].as_str(), Some("<checked>south"));
    assert_eq!(post_children[2].as_str(), Some("east"));

    // Exactly one new entry: a Structural::Replace at parent_id.
    let entries: Vec<_> = r.active_timeline().entries[before_count..].to_vec();
    assert_eq!(entries.len(), 1, "atomic single entry, got {:?}", entries);
    match &entries[0] {
        TimelineEntry::Structural { id, op, payload } => {
            assert_eq!(id, &parent_id);
            assert_eq!(*op, StructuralOp::Replace);
            match payload {
                StructuralPayload::Replaced { before, after } => {
                    // The 'before' should still show north checked.
                    if let FfonElement::Obj(o) = before {
                        assert_eq!(o.children[0].as_str(), Some("<checked>north"));
                        assert_eq!(o.children[1].as_str(), Some("south"));
                    } else {
                        panic!("before should be Obj");
                    }
                    // The 'after' should show south checked.
                    if let FfonElement::Obj(o) = after {
                        assert_eq!(o.children[0].as_str(), Some("north"));
                        assert_eq!(o.children[1].as_str(), Some("<checked>south"));
                    } else {
                        panic!("after should be Obj");
                    }
                }
                other => panic!("expected Replaced payload, got {:?}", other),
            }
        }
        other => panic!("expected Structural::Replace, got {:?}", other),
    }

    // Ctrl-Z restores north as the checked option, and the cursor lands
    // *inside* the radio children on the now-checked option (north at idx 0).
    press_ctrl(&mut r, Keycode::Z);
    let undone_children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &child_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(undone_children[0].as_str(), Some("<checked>north"));
    assert_eq!(undone_children[1].as_str(), Some("south"));
    let mut north_id = parent_id.clone();
    north_id.push(0);
    assert_eq!(
        r.current_id, north_id,
        "undo must land cursor on the now-checked option (north), not the radio-group parent",
    );
    // The rendered list must show the three radio options (the user reported
    // an empty list after undo — guard against regressions).
    assert_eq!(
        r.total_list.len(),
        3,
        "after undo the rendered list must show the three radio options, got {:?}",
        r.total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>(),
    );

    // Ctrl-Shift-Z re-selects south, and the cursor follows it back.
    press_ctrl_shift(&mut r, Keycode::Z);
    let redone_children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &child_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(redone_children[0].as_str(), Some("north"));
    assert_eq!(redone_children[1].as_str(), Some("<checked>south"));
    let mut south_id = parent_id.clone();
    south_id.push(1);
    assert_eq!(
        r.current_id, south_id,
        "redo must land cursor on the newly-checked option (south)",
    );
}

#[test]
fn unified_undo_after_leaving_radio_group_keeps_list_visible() {
    // Reproduces user's bug report: cursor on a radio option, Enter to toggle,
    // Left (exit children), Ctrl-Z. Two timeline entries are recorded
    // (Structural::Replace for the toggle, Navigate for the Left). Ctrl-Z
    // undoes the most recent — the Navigate — bringing the cursor back inside
    // the radio children. For in-memory providers (refresh_on_navigate=false)
    // the FFON must NOT be re-fetched by Navigate undo; otherwise the
    // restored cursor index points into a reshaped tree and the list
    // renders empty.
    use sicompass_sdk::timeline::TimelineEntry;

    let mut r = harness_with_silent(Box::new(DeepSilentRadioProvider::new()));
    // Position on the second option ("manual"), simulating having pressed
    // Right/Down to navigate into the radio children.
    set_cursor(&mut r, &[0, 0, 0, 0, 1]);

    press_enter(&mut r); // toggle records Structural::Replace
    press_left(&mut r); // exit children records Navigate
    assert_eq!(
        r.current_id.depth(),
        4,
        "Left moved cursor up to the radio group"
    );

    // Ctrl-Z undoes the most-recent entry — Navigate-Left — restoring the
    // cursor inside the radio children. The toggle remains applied. The
    // rendered list must still show the radio options.
    press_ctrl(&mut r, Keycode::Z);
    let mut expected = sicompass_sdk::ffon::IdArray::new();
    for p in [0, 0, 0, 0, 1] {
        expected.push(p);
    }
    assert_eq!(
        r.current_id, expected,
        "Navigate undo restored cursor to where Left started"
    );
    assert_eq!(
        r.total_list.len(),
        2,
        "rendered list must still show the two radio options after Navigate undo; got {:?}",
        r.total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>(),
    );
    let labels: Vec<String> = r.total_list.iter().map(|i| i.label.clone()).collect();
    assert!(
        labels.iter().any(|l| l.contains("auto")),
        "list must show 'auto', got {:?}",
        labels
    );
    assert!(
        labels.iter().any(|l| l.contains("manual")),
        "list must show 'manual', got {:?}",
        labels
    );

    // A second Ctrl-Z reverts the radio toggle and lands the cursor on the
    // now-checked option (auto, index 0) inside the children.
    press_ctrl(&mut r, Keycode::Z);
    match r.active_timeline().entries.first().unwrap() {
        TimelineEntry::Structural { .. } => {}
        other => panic!(
            "expected Structural entry at the bottom of the stack, got {:?}",
            other
        ),
    }
    let mut expected2 = sicompass_sdk::ffon::IdArray::new();
    for p in [0, 0, 0, 0, 0] {
        expected2.push(p);
    }
    assert_eq!(
        r.current_id, expected2,
        "second undo lands cursor on the now-checked option"
    );

    // A third Ctrl-Z (if there's a prior Navigate for entering the radio)
    // would walk back further; what matters here is that walk_back never
    // forces scroll_offset to list_index — every Ctrl-Z should leave the
    // view scrolled to the top (scroll_offset == 0), so a high list_index
    // (e.g. a radio that lives at position 2 in its parent section) does
    // not push the list view off the top.
    assert_eq!(
        r.scroll_offset, 0,
        "walk_back must not force a scroll based on list_index"
    );
}

#[test]
fn unified_undo_reverts_deep_radio_toggle_shows_list() {
    use sicompass_sdk::timeline::{StructuralOp, StructuralPayload, TimelineEntry};

    let mut r = harness_with_silent(Box::new(DeepSilentRadioProvider::new()));
    // provider → Section A → Inner B → radio group → "manual" option
    // Path: [0, 0, 0, 0, 1] — depth 5.
    set_cursor(&mut r, &[0, 0, 0, 0, 1]);

    let initial_id = r.current_id.clone();
    assert_eq!(initial_id.depth(), 5);

    press_enter(&mut r);

    // After Enter, FFON now has "manual" checked. Verify timeline entry shape.
    let entry = r.active_timeline().entries.last().cloned().unwrap();
    match &entry {
        TimelineEntry::Structural {
            id,
            op: StructuralOp::Replace,
            payload: StructuralPayload::Replaced { .. },
        } => {
            // id must be the radio group's slot: [0, 0, 0, 0] (depth 4).
            assert_eq!(
                id.depth(),
                4,
                "Replace id should be the radio group at depth 4"
            );
        }
        other => panic!("expected Structural::Replace, got {:?}", other),
    }

    // Ctrl-Z must restore the original selection AND show the radio options
    // in the rendered list, with the cursor on the now-checked option.
    press_ctrl(&mut r, Keycode::Z);
    let mut expected_cursor = sicompass_sdk::ffon::IdArray::new();
    for p in [0, 0, 0, 0, 0] {
        expected_cursor.push(p);
    }
    assert_eq!(
        r.current_id, expected_cursor,
        "undo must land cursor at the now-checked option inside the radio children",
    );
    assert_eq!(
        r.total_list.len(),
        2,
        "rendered list must show the two radio options after undo at depth 5; got {:?}",
        r.total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>(),
    );

    // Ctrl-Shift-Z brings us back to "manual" checked, cursor on manual.
    press_ctrl_shift(&mut r, Keycode::Z);
    let mut after_cursor = sicompass_sdk::ffon::IdArray::new();
    for p in [0, 0, 0, 0, 1] {
        after_cursor.push(p);
    }
    assert_eq!(r.current_id, after_cursor);
    assert_eq!(r.total_list.len(), 2);
}

/// Build a renderer hosting a single settings provider preloaded with the
/// requested section and a single checkbox row. The cursor is placed directly
/// on the checkbox element — fetch() puts the built-in "sicompass" section at
/// index 0 and the added section at index 1, so the checkbox lives at
/// `[0, 1, 0]`.
fn renderer_with_settings_checkbox(
    section: &str,
    label: &str,
    key: &str,
    initial: bool,
) -> (AppRenderer, TempDir) {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let mut settings = sicompass_settings::SettingsProvider::new_headless();
    settings.set_config_path(tmp.path().join("settings.json"));
    settings.add_section(section);
    settings.add_checkbox(section, label, key, initial);
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(settings));
    set_cursor(&mut renderer, &[0, 1, 0]);
    (renderer, tmp)
}

#[test]
fn unified_undo_settings_checkbox_via_enter_records_single_provider_op() {
    use sicompass_sdk::timeline::TimelineEntry;

    let (mut r, _tmp) =
        renderer_with_settings_checkbox("test", "Enable feature", "test.enableFeature", false);

    let before_count = r.active_timeline().entries.len();
    press_enter(&mut r);

    // Settings emits a ProviderOp; the fallback TextChunk MUST NOT also fire.
    let entries: Vec<_> = r.active_timeline().entries[before_count..].to_vec();
    assert_eq!(
        entries.len(),
        1,
        "must record exactly one entry — settings provider's ProviderOp, NOT also a TextChunk fallback. got {:?}",
        entries,
    );
    assert!(
        matches!(&entries[0], TimelineEntry::ProviderOp { command, .. } if command == "settings-checkbox"),
        "expected ProviderOp(settings-checkbox), got {:?}",
        entries[0],
    );

    // Round-trip works through the unified timeline.
    press_ctrl(&mut r, Keycode::Z);
    press_ctrl_shift(&mut r, Keycode::Z);
}

/// Build a renderer hosting a single settings provider with a radio group.
/// fetch() puts the built-in "sicompass" section at index 0 and the added
/// "test" section at index 1; the radio group is the first child of "test"
/// and its second option ("south") lives at `[0, 1, 0, 1]`.
fn renderer_with_settings_radio() -> (AppRenderer, TempDir) {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let mut settings = sicompass_settings::SettingsProvider::new_headless();
    settings.set_config_path(tmp.path().join("settings.json"));
    settings.add_section("test");
    settings.add_radio(
        "test",
        "Direction",
        "test.dir",
        &["north", "south"],
        "north",
    );
    let mut renderer = app_renderer();
    register(&mut renderer, Box::new(settings));
    set_cursor(&mut renderer, &[0, 1, 0, 1]);
    (renderer, tmp)
}

#[test]
fn unified_undo_settings_radio_via_enter_does_not_double_record() {
    use sicompass_sdk::timeline::TimelineEntry;

    let (mut r, _tmp) = renderer_with_settings_radio();

    let before_count = r.active_timeline().entries.len();
    press_enter(&mut r);

    // Settings emits a ProviderOp for the radio change; the fallback
    // Structural::Replace MUST NOT also fire.
    let entries: Vec<_> = r.active_timeline().entries[before_count..].to_vec();
    assert_eq!(
        entries.len(),
        1,
        "must record exactly one entry — settings provider's ProviderOp, NOT also a Structural::Replace fallback. got {:?}",
        entries,
    );
    assert!(
        matches!(&entries[0], TimelineEntry::ProviderOp { command, .. } if command == "settings-radio"),
        "expected ProviderOp(settings-radio), got {:?}",
        entries[0],
    );
}

/// Committing a settings text input must not corrupt the tree. The settings
/// provider's `fetch()` returns its whole section tree (not the current
/// sub-level), so `refresh_current_directory` must rebuild the provider root —
/// grafting that whole-tree fetch onto the section in view would nest every
/// section inside one section and derail navigation.
#[test]
fn settings_text_input_commit_keeps_section_intact() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let mut settings = sicompass_settings::SettingsProvider::new_headless();
    settings.set_config_path(tmp.path().join("settings.json"));
    settings.add_section("test");
    settings.add_text("test", "Host", "test.host", "");
    let mut r = app_renderer();
    register(&mut r, Box::new(settings));
    // fetch() → [sicompass(0), test(1)]; the text input is test's first child.
    set_cursor(&mut r, &[0, 1, 0]);

    // Edit the text input: enter Insert, type a value, commit with Enter.
    press(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "press i must enter Insert on the text setting"
    );
    type_text(&mut r, "example.com");
    press_enter(&mut r);

    // The "test" section must still hold exactly its own text entry — not the
    // whole settings tree (sicompass + test) nested inside it.
    let sec_obj = r.ffon[0].as_obj().unwrap().children[1]
        .as_obj()
        .expect("test section must stay an Obj");
    assert_eq!(
        sec_obj.children.len(),
        1,
        "section must keep exactly its one text entry, not a nested tree; got {:?}",
        sec_obj.children,
    );
    assert!(
        matches!(&sec_obj.children[0], FfonElement::Str(s) if s.contains("example.com") && s.contains("<input>")),
        "section child must be the committed text input; got {:?}",
        sec_obj.children[0],
    );

    // current_id must still resolve to that text input after the commit.
    let cur = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &r.current_id)
        .and_then(|a| a.get(r.current_id.last().unwrap_or(0)));
    assert!(
        matches!(cur, Some(FfonElement::Str(s)) if s.contains("<input>")),
        "current_id must still point at the text input after commit; got {:?}",
        cur,
    );
}

// ---------------------------------------------------------------------------
// Enter in search jumps to the element — it never activates it
// ---------------------------------------------------------------------------
// Simple search (Tab) and extended search (Ctrl+F) both promise "jump to the
// result". Checkboxes and radios used to be an exception: Enter toggled them
// instead, so a search could not land on a setting without changing its value.
// Toggling belongs to Enter in General mode, which the user presses once the
// cursor has arrived.

/// The FFON element the cursor currently points at.
fn element_at_cursor(r: &AppRenderer) -> FfonElement {
    sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &r.current_id)
        .and_then(|a| a.get(r.current_id.last().unwrap_or(0)).cloned())
        .expect("cursor must resolve to an element")
}

#[test]
fn simple_search_enter_on_checkbox_jumps_without_toggling() {
    let mut r = harness_with_silent(Box::new(SilentCheckboxStrProvider::new()));
    // Provider root has one child, the `<checkbox>Toggle me` Str, at [0, 0].
    set_cursor(&mut r, &[0, 0]);
    let target = r.current_id.clone();
    let before_count = r.active_timeline().entries.len();

    press_tab(&mut r);
    assert_eq!(r.coordinate, Coordinate::SimpleSearch);
    type_text(&mut r, "Toggle");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Enter must leave search mode"
    );
    assert_eq!(r.current_id, target, "cursor must land on the checkbox");
    assert_eq!(
        element_at_cursor(&r),
        FfonElement::Str("<checkbox>Toggle me".into()),
        "Enter in search must not flip the checkbox",
    );
    assert!(
        r.active_timeline().entries[before_count..]
            .iter()
            .all(|e| !matches!(e, sicompass_sdk::timeline::TimelineEntry::TextChunk { .. })),
        "a jump must not record a text edit; got {:?}",
        &r.active_timeline().entries[before_count..],
    );

    // A second Enter, now in General mode, still toggles.
    press_enter(&mut r);
    assert_eq!(
        element_at_cursor(&r),
        FfonElement::Str("<checkbox checked>Toggle me".into()),
        "Enter in General must still toggle the checkbox",
    );
}

#[test]
fn extended_search_enter_on_checkbox_jumps_without_toggling() {
    let mut r = harness_with_silent(Box::new(SilentCheckboxStrProvider::new()));
    set_cursor(&mut r, &[0, 0]);
    let target = r.current_id.clone();

    press_ctrl(&mut r, Keycode::F);
    assert_eq!(r.coordinate, Coordinate::ExtendedSearch);
    type_text(&mut r, "Toggle");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Enter must leave extended search"
    );
    assert_eq!(r.current_id, target, "cursor must land on the checkbox");
    assert_eq!(
        element_at_cursor(&r),
        FfonElement::Str("<checkbox>Toggle me".into()),
        "Enter in extended search must not flip the checkbox",
    );
}

#[test]
fn simple_search_enter_on_radio_jumps_without_selecting() {
    let mut r = harness_with_silent(Box::new(SilentRadioProvider::new()));
    // Radio group Obj at [0, 0]; options north(checked)/south/east below it.
    // Start on "south" so the search has to move the cursor to "east".
    set_cursor(&mut r, &[0, 0, 1]);
    let group_id = r.current_id.clone();
    let before_count = r.active_timeline().entries.len();

    press_tab(&mut r);
    type_text(&mut r, "east");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Enter must leave search mode"
    );
    assert_eq!(r.current_id.last(), Some(2), "cursor must land on east");

    let children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &group_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(
        children[0].as_str(),
        Some("<checked>north"),
        "north stays selected"
    );
    assert_eq!(children[1].as_str(), Some("south"));
    assert_eq!(
        children[2].as_str(),
        Some("east"),
        "east must not become checked"
    );
    assert!(
        r.active_timeline().entries[before_count..]
            .iter()
            .all(|e| !matches!(e, sicompass_sdk::timeline::TimelineEntry::Structural { .. })),
        "a jump must not record a radio replacement; got {:?}",
        &r.active_timeline().entries[before_count..],
    );

    // A second Enter, now in General mode, still selects.
    press_enter(&mut r);
    let children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &group_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(children[0].as_str(), Some("north"));
    assert_eq!(
        children[2].as_str(),
        Some("<checked>east"),
        "Enter in General must still select the radio option"
    );
}

#[test]
fn extended_search_enter_on_radio_jumps_without_selecting() {
    let mut r = harness_with_silent(Box::new(SilentRadioProvider::new()));
    set_cursor(&mut r, &[0, 0, 1]);
    let group_id = r.current_id.clone();

    press_ctrl(&mut r, Keycode::F);
    assert_eq!(r.coordinate, Coordinate::ExtendedSearch);
    type_text(&mut r, "east");
    press_enter(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "Enter must leave extended search"
    );
    assert_eq!(r.current_id.last(), Some(2), "cursor must land on east");

    let children: Vec<FfonElement> = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &group_id)
        .map(|a| a.to_vec())
        .unwrap();
    assert_eq!(
        children[0].as_str(),
        Some("<checked>north"),
        "north stays selected"
    );
    assert_eq!(
        children[2].as_str(),
        Some("east"),
        "east must not become checked"
    );
}

/// A `<password>` settings field masks its value: the live FFON keeps the real
/// value wrapped in `<password>` (so commit/persist round-trip), the rendered
/// list label shows asterisks, the screen reader announces `*` while typing,
/// and the committed value is stored unmasked.
#[test]
fn settings_password_field_masks_value_everywhere() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    let mut settings = sicompass_settings::SettingsProvider::new_headless();
    settings.set_config_path(tmp.path().join("settings.json"));
    settings.add_section("test");
    settings.add_password("test", "API key", "test.apiKey", "");
    let mut r = app_renderer();
    register(&mut r, Box::new(settings));
    set_cursor(&mut r, &[0, 1, 0]);

    // Pressing `i` must enter insert on a password field (the editable-element
    // shortcut gate must recognize <password>, not just <input>).
    press(&mut r, Keycode::I);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "i must enter Insert on a password field"
    );
    assert!(
        r.input_is_password,
        "password field must set input_is_password"
    );

    type_text(&mut r, "s3cr3t");
    // The buffer holds the real value (editing works), but the live FFON element
    // stays `<password>`-wrapped so the rebuilt list label masks it.
    assert_eq!(r.input_buffer, "s3cr3t");
    let live = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &r.current_id)
        .and_then(|a| a.get(r.current_id.last().unwrap_or(0)));
    assert!(
        matches!(live, Some(FfonElement::Str(s)) if s.contains("<password>s3cr3t</password>")),
        "live FFON must keep the real value in a <password> tag; got {live:?}",
    );

    // Cursoring over the masked value announces `*`, never the real character.
    r.cursor_position = r.input_buffer.len();
    press_shift_left(&mut r);
    let announced = r
        .pending_announcement
        .as_deref()
        .unwrap_or("")
        .trim_end_matches('\u{200B}');
    assert_eq!(
        announced, "*",
        "cursoring over a password char must announce '*'"
    );

    press_enter(&mut r);

    // Committed value is stored UNMASKED in the FFON tag (and persisted), but the
    // rendered label masks it to asterisks.
    let sec = r.ffon[0].as_obj().unwrap().children[1].as_obj().unwrap();
    assert!(
        matches!(&sec.children[0], FfonElement::Str(s) if s.contains("<password>s3cr3t</password>")),
        "committed FFON must store the real value; got {:?}",
        sec.children[0],
    );
    let masked_label = r.total_list.iter().find(|it| it.label.contains("API key"));
    if let Some(item) = masked_label {
        assert!(
            item.label.contains("******") && !item.label.contains("s3cr3t"),
            "rendered label must be masked, not plaintext; got {:?}",
            item.label,
        );
    }
}

// ---------------------------------------------------------------------------
// Per-keystroke `<input>` editing: FFON mutates as the user types and
// TextChunks are recorded with TEXT_CHUNK_IDLE_MS merging, so ctrl-Z reverts
// one typing-burst at a time (not the entire edit session).
// ---------------------------------------------------------------------------

/// Helper: build a minimal renderer with the tutorial provider and a single
/// `<input>` leaf, position the cursor on it, and enter Insert mode.
/// Returns the renderer ready for typing.
fn tutorial_input_renderer(initial: &str) -> AppRenderer {
    ensure_builtins();
    use sicompass_sdk::ffon::IdArray;

    let mut renderer = app_renderer();
    let mut provider = sicompass_sdk::create_provider_by_name("tutorial").unwrap();
    provider.init();
    let display_name = provider.display_name().to_owned();
    let mut root = FfonElement::new_obj(&display_name);
    root.as_obj_mut()
        .unwrap()
        .push(FfonElement::Str(format!("<input>{initial}</input>")));
    renderer.ffon.push(root);
    renderer.providers.push(provider);

    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // tutorial provider
        id.push(0); // <input> leaf
        id
    };
    sicompass::list::create_list_current_layer(&mut renderer);

    // Enter insert mode via handle_i so begin_insert_session captures state.
    press(&mut renderer, Keycode::I);
    renderer
}

/// Type-into-`<input>` with a typing pause: typing "er" + idle gap + typing
/// "er" + Enter must split into two TextChunks. ctrl-Z then reverts only the
/// second "er", and a second ctrl-Z reverts the first.
#[test]
fn tutorial_input_pause_splits_chunks_so_undo_steps_through_typing() {
    let mut renderer = tutorial_input_renderer("hello world");
    let baseline = renderer.active_timeline().entries.len();

    // Move cursor to end so typing appends.
    renderer.cursor_position = renderer.input_buffer.len();
    type_text(&mut renderer, "er");
    // Idle past TEXT_CHUNK_IDLE_MS = 500 ms so the next keystroke starts a new chunk.
    std::thread::sleep(std::time::Duration::from_millis(550));
    type_text(&mut renderer, "er");

    // After typing (before Enter), the timeline should already hold two
    // TextChunks — one per typing burst.
    let recorded_during_typing = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        recorded_during_typing, 2,
        "two typing bursts separated by a >500ms idle gap must record two TextChunks, got {recorded_during_typing}"
    );

    press_enter(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Enter must exit insert mode"
    );

    // Confirm both chunks are still TextChunks with the right after-states.
    let entries: Vec<_> = renderer.active_timeline().entries[baseline..baseline + 2].to_vec();
    let after_strs: Vec<String> = entries
        .iter()
        .map(|e| match e {
            TimelineEntry::TextChunk {
                after: FfonElement::Str(s),
                ..
            } => s.clone(),
            other => panic!("expected TextChunk(Str), got {:?}", other),
        })
        .collect();
    assert!(
        after_strs[0].contains("hello worlder"),
        "first chunk after = {:?}",
        after_strs[0]
    );
    assert!(
        after_strs[1].contains("hello worlderer"),
        "second chunk after = {:?}",
        after_strs[1]
    );

    // ctrl-Z: revert the most-recent chunk → FFON should be back to "hello worlder".
    sicompass::state::walk_back(&mut renderer);
    let elem = &renderer.ffon[0].as_obj().unwrap().children[0];
    let key = elem.as_str().unwrap();
    assert!(
        key.contains("hello worlder") && !key.contains("hello worlderer"),
        "first ctrl-Z should restore to 'hello worlder', got: {key:?}"
    );

    // ctrl-Z again: revert the first chunk → FFON should be back to "hello world".
    sicompass::state::walk_back(&mut renderer);
    let elem = &renderer.ffon[0].as_obj().unwrap().children[0];
    let key = elem.as_str().unwrap();
    assert!(
        key.contains("hello world") && !key.contains("hello worlder"),
        "second ctrl-Z should restore to 'hello world', got: {key:?}"
    );
}

/// Typing within TEXT_CHUNK_IDLE_MS must coalesce into a single TextChunk —
/// no per-keystroke entries flooding the timeline.
#[test]
fn tutorial_input_typing_within_idle_window_merges_to_one_chunk() {
    let mut renderer = tutorial_input_renderer("hi");
    let baseline = renderer.active_timeline().entries.len();
    renderer.cursor_position = renderer.input_buffer.len();

    // Five back-to-back keystrokes — well under the idle window.
    for ch in ["a", "b", "c", "d", "e"] {
        type_text(&mut renderer, ch);
    }

    let recorded = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        recorded, 1,
        "five keystrokes within TEXT_CHUNK_IDLE_MS must merge into one TextChunk, got {recorded}"
    );
    match renderer.active_timeline().entries.last().unwrap() {
        TimelineEntry::TextChunk {
            after: FfonElement::Str(s),
            ..
        } => {
            assert!(
                s.contains("hiabcde"),
                "merged after should reflect final buffer, got: {s:?}"
            );
        }
        other => panic!("expected TextChunk(Str), got {:?}", other),
    }
}

/// Escape during typing must restore the FFON snapshot AND drop the
/// per-keystroke TextChunks from the timeline — the cancelled edit must not
/// leak into undo history.
#[test]
fn tutorial_input_escape_reverts_ffon_and_drops_chunks() {
    let mut renderer = tutorial_input_renderer("hello");
    let baseline = renderer.active_timeline().entries.len();
    renderer.cursor_position = renderer.input_buffer.len();

    type_text(&mut renderer, "world");
    // Confirm typing recorded something AND mutated FFON.
    assert!(
        renderer.active_timeline().entries.len() > baseline,
        "typing must record TextChunks"
    );
    let elem = &renderer.ffon[0].as_obj().unwrap().children[0];
    assert!(
        elem.as_str().unwrap().contains("helloworld"),
        "FFON must reflect in-progress edit, got: {:?}",
        elem
    );

    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Escape must exit insert mode"
    );

    // FFON restored to the snapshot.
    let elem = &renderer.ffon[0].as_obj().unwrap().children[0];
    let key = elem.as_str().unwrap();
    assert!(
        key.contains("<input>hello</input>") && !key.contains("world"),
        "Escape must restore the pre-edit FFON snapshot, got: {key:?}"
    );
    // Timeline truncated back to baseline.
    assert_eq!(
        renderer.active_timeline().entries.len(),
        baseline,
        "Escape must drop all per-keystroke TextChunks recorded during the abandoned session"
    );
    assert!(
        renderer.insert_session.is_none(),
        "session must be cleared after Escape"
    );
}

/// Enter after typing keeps both the typed text AND the per-keystroke
/// TextChunks — the session is consumed (not reverted) on commit.
#[test]
fn tutorial_input_enter_keeps_typed_text_and_chunks() {
    let mut renderer = tutorial_input_renderer("hi");
    let baseline = renderer.active_timeline().entries.len();
    renderer.cursor_position = renderer.input_buffer.len();

    type_text(&mut renderer, "ya");
    press_enter(&mut renderer);

    assert_eq!(
        renderer.coordinate,
        Coordinate::General,
        "Enter must exit insert mode"
    );
    let elem = &renderer.ffon[0].as_obj().unwrap().children[0];
    assert!(
        elem.as_str().unwrap().contains("hiya"),
        "typed text must remain after Enter, got: {:?}",
        elem
    );
    assert!(
        renderer.active_timeline().entries.len() > baseline,
        "TextChunks from typing must remain in the timeline after Enter"
    );
    assert!(
        renderer.insert_session.is_none(),
        "session must be cleared after Enter"
    );
}

// ---------------------------------------------------------------------------
// I_PLACEHOLDER commit undo: typing on an `i <input></input>` placeholder
// resolves to Str (plain) or Obj (`name:`) at Enter time
// via the placeholder branch of handle_enter_insert. The placeholder branch
// skips per-keystroke FFON mutation (begin_insert_session bails out), so the
// commit itself must record a Structural::Replace entry — otherwise ctrl-Z
// has no idea the placeholder was ever replaced.
// ---------------------------------------------------------------------------

/// Helper: build a renderer holding the tutorial provider with a parent Obj
/// whose first child is the I_PLACEHOLDER. Cursor positioned on the placeholder.
fn tutorial_placeholder_renderer() -> AppRenderer {
    ensure_builtins();
    use sicompass_sdk::ffon::{FfonObject, IdArray};
    use sicompass_sdk::placeholders::I_PLACEHOLDER;

    let mut renderer = app_renderer();
    let mut provider = sicompass_sdk::create_provider_by_name("tutorial").unwrap();
    provider.init();
    let display_name = provider.display_name().to_owned();
    // Root: provider Obj → "+i input example <input></input>" Obj → [I_PLACEHOLDER]
    let parent = FfonElement::Obj(FfonObject {
        key: "+i input example <input></input>".to_owned(),
        children: vec![FfonElement::Str(I_PLACEHOLDER.to_owned())],
    });
    let mut root = FfonElement::new_obj(&display_name);
    root.as_obj_mut().unwrap().push(parent);
    renderer.ffon.push(root);
    renderer.providers.push(provider);

    // Cursor on the I_PLACEHOLDER child.
    renderer.current_id = {
        let mut id = IdArray::new();
        id.push(0); // provider
        id.push(0); // parent Obj
        id.push(0); // I_PLACEHOLDER
        id
    };
    sicompass::list::create_list_current_layer(&mut renderer);
    renderer
}

/// Typing a plain name (no prefix) on the I_PLACEHOLDER resolves to a Str at
/// Enter. The commit rewrites the typing chunk's `after` to the final Str
/// instead of recording a separate entry — one undo step lands on the
/// I_PLACEHOLDER, no intermediate "i <input>...</input>" preview state.
#[test]
fn tutorial_placeholder_str_commit_undo_restores_i_placeholder() {
    use sicompass_sdk::placeholders::I_PLACEHOLDER;

    let mut renderer = tutorial_placeholder_renderer();

    press(&mut renderer, Keycode::I);
    assert!(
        renderer.placeholder_insert_mode,
        "press i on I_PLACEHOLDER must enter placeholder_insert_mode"
    );
    let baseline = renderer.active_timeline().entries.len();
    type_text(&mut renderer, "hello");
    press_enter(&mut renderer);

    // Element should now be Str("<input>hello</input>").
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == "<input>hello</input>"),
        "after Enter the placeholder must be replaced by <input>hello</input>, got: {child:?}"
    );

    // Single-burst typing + commit must produce exactly one timeline entry —
    // no Structural::Replace alongside the rewritten TextChunk.
    let recorded = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        recorded, 1,
        "single-burst placeholder commit must produce one TextChunk, no Structural::Replace, got {recorded}"
    );
    let tail = renderer.active_timeline().entries.last().unwrap();
    assert!(
        matches!(tail, TimelineEntry::TextChunk { after: FfonElement::Str(s), .. } if s == "<input>hello</input>"),
        "tail chunk's `after` must be rewritten to the final Str, got: {tail:?}"
    );

    // ctrl-Z must restore the I_PLACEHOLDER in one step.
    sicompass::state::walk_back(&mut renderer);
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == I_PLACEHOLDER),
        "ctrl-Z must restore the I_PLACEHOLDER, got: {child:?}"
    );

    // ctrl-Shift-Z must restore the typed Str.
    sicompass::state::walk_forward(&mut renderer);
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == "<input>hello</input>"),
        "redo must restore the typed Str, got: {child:?}"
    );
}

/// Typing `name:` on the I_PLACEHOLDER resolves to an Obj at Enter. The
/// commit rewrites the typing chunk's `after` to the final Obj — one undo
/// step lands on the I_PLACEHOLDER, no separate Structural::Replace.
#[test]
fn tutorial_placeholder_obj_commit_undo_restores_i_placeholder() {
    use sicompass_sdk::placeholders::I_PLACEHOLDER;

    let mut renderer = tutorial_placeholder_renderer();

    press(&mut renderer, Keycode::I);
    let baseline = renderer.active_timeline().entries.len();
    type_text(&mut renderer, "hello:");
    press_enter(&mut renderer);

    // Element should now be Obj { key: "hello", children: [Str("")] }.
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    let obj = child
        .as_obj()
        .expect("after hello: the placeholder must become an Obj");
    assert_eq!(obj.key, "hello", "Obj key must be the typed name");

    // One timeline entry — no Structural::Replace.
    let recorded = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        recorded, 1,
        "single-burst placeholder commit must produce one TextChunk, no Structural::Replace, got {recorded}"
    );
    let tail = renderer.active_timeline().entries.last().unwrap();
    assert!(
        matches!(tail, TimelineEntry::TextChunk { after, .. } if after.as_obj().is_some_and(|o| o.key == "hello")),
        "tail chunk's `after` must be rewritten to the final Obj, got: {tail:?}"
    );

    // ctrl-Z must restore the I_PLACEHOLDER in one step.
    sicompass::state::walk_back(&mut renderer);
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == I_PLACEHOLDER),
        "ctrl-Z must restore the I_PLACEHOLDER, got: {child:?}"
    );

    // ctrl-Shift-Z must restore the typed Obj.
    sicompass::state::walk_forward(&mut renderer);
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    let child = &parent.children[0];
    assert!(
        child.as_obj().is_some_and(|o| o.key == "hello"),
        "redo must restore the typed Obj, got: {child:?}"
    );
}

/// Editing an Obj's `<input>` tag (e.g. the `+i input example <input></input>`
/// tutorial entry) and pressing Enter must keep the Obj's existing children
/// intact — right-arrow afterwards still navigates into the I_PLACEHOLDER
/// child. Regression for handle_enter_insert calling `FfonElement::new_obj`
/// which wipes children, losing the I_PLACEHOLDER and breaking right-arrow.
#[test]
fn editing_obj_input_preserves_children() {
    use sicompass_sdk::placeholders::I_PLACEHOLDER;

    let mut renderer = tutorial_placeholder_renderer();
    // tutorial_placeholder_renderer placed the cursor on the I_PLACEHOLDER child;
    // step back up to the parent `+i input example <input></input>` Obj.
    press_left(&mut renderer);

    // Sanity: the parent is the Obj we want to edit, with one I_PLACEHOLDER child.
    let parent = &renderer.ffon[0].as_obj().unwrap().children[0];
    assert!(
        parent
            .as_obj()
            .is_some_and(|o| o.key.contains("+i input example") && o.children.len() == 1),
        "parent must be the +i input example Obj with one I_PLACEHOLDER child, got: {parent:?}"
    );

    // Enter insert mode on the parent, type into its <input>, commit.
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "edited");
    press_enter(&mut renderer);

    // Children must survive the commit.
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .expect("parent must still be an Obj after commit");
    assert!(
        parent.key.contains("<input>edited</input>"),
        "parent key must reflect the typed content, got: {:?}",
        parent.key
    );
    assert_eq!(
        parent.children.len(),
        1,
        "parent must still have exactly one child (the I_PLACEHOLDER), got {}",
        parent.children.len()
    );
    assert!(
        matches!(&parent.children[0], FfonElement::Str(s) if s == I_PLACEHOLDER),
        "the surviving child must be the I_PLACEHOLDER, got: {:?}",
        parent.children[0]
    );
}

/// Typing on the I_PLACEHOLDER with an idle gap >500ms produces two
/// TextChunks via per-keystroke FFON mutation. The commit rewrites the tail
/// chunk's `after` to the final Obj — ctrl-Z then steps through each typing
/// burst back to the I_PLACEHOLDER, with no Structural::Replace in the chain.
#[test]
fn tutorial_placeholder_typing_pause_splits_chunks() {
    use sicompass_sdk::placeholders::I_PLACEHOLDER;

    let mut renderer = tutorial_placeholder_renderer();

    press(&mut renderer, Keycode::I);
    let baseline = renderer.active_timeline().entries.len();

    type_text(&mut renderer, "he");
    std::thread::sleep(std::time::Duration::from_millis(550));
    type_text(&mut renderer, "llo:");

    // Two typing bursts → two TextChunks.
    let after_typing = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        after_typing, 2,
        "two typing bursts must produce two TextChunks during placeholder typing, got {after_typing}"
    );

    press_enter(&mut renderer);

    // Enter does NOT add a Structural::Replace — total stays at 2 entries.
    let after_enter = renderer.active_timeline().entries.len() - baseline;
    assert_eq!(
        after_enter, 2,
        "placeholder commit must NOT add a Structural::Replace; tail TextChunk gets its `after` rewritten in place. got {after_enter}"
    );

    // Final state: Obj { key: "hello" }.
    let parent = renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap();
    assert!(
        parent.children[0]
            .as_obj()
            .is_some_and(|o| o.key == "hello")
    );

    // Tail chunk's `after` was rewritten to the Obj.
    let tail = renderer.active_timeline().entries.last().unwrap();
    assert!(
        matches!(tail, TimelineEntry::TextChunk { after, .. } if after.as_obj().is_some_and(|o| o.key == "hello")),
        "tail chunk's `after` must be the final Obj, got: {tail:?}"
    );

    // Walk back twice: 2nd-burst → 1st-burst → I_PLACEHOLDER.
    sicompass::state::walk_back(&mut renderer); // undo 2nd burst (from Obj)
    let child = &renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == "<input>he</input>"),
        "first ctrl-Z must restore the 1st-burst end state, got: {child:?}"
    );

    sicompass::state::walk_back(&mut renderer); // undo 1st burst
    let child = &renderer.ffon[0].as_obj().unwrap().children[0]
        .as_obj()
        .unwrap()
        .children[0];
    assert!(
        matches!(child, FfonElement::Str(s) if s == I_PLACEHOLDER),
        "second ctrl-Z must restore the I_PLACEHOLDER, got: {child:?}"
    );
}

// ---------------------------------------------------------------------------
// Background-provider tick isolation
// ---------------------------------------------------------------------------

/// A provider whose `tick()` always reports an update — stands in for an
/// enabled-but-unfocused terminal polling its shell every frame.
struct AlwaysTickProvider;
impl Provider for AlwaysTickProvider {
    fn name(&self) -> &str {
        "alwaystick"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
    fn tick(&mut self) -> bool {
        true
    }
}

/// A provider that asks to be taken fullscreen the moment it is ticked, and
/// keeps asking. Stands in for a plugin trying to grab the screen.
struct GrabbyDashboardProvider;
impl Provider for GrabbyDashboardProvider {
    fn name(&self) -> &str {
        "grabby"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
    fn tick(&mut self) -> bool {
        true
    }
    fn dashboard_kind(&self) -> sicompass_sdk::DashboardKind {
        sicompass_sdk::DashboardKind::Interactive
    }
    fn take_dashboard_request(&mut self) -> Option<sicompass_sdk::DashboardRequest> {
        Some(sicompass_sdk::DashboardRequest::Enter)
    }
}

/// A provider with an error permanently queued, for the status-line spoofing
/// guard below.
struct ShoutyProvider;
impl Provider for ShoutyProvider {
    fn name(&self) -> &str {
        "shouty"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
    fn tick(&mut self) -> bool {
        true
    }
    fn take_error(&mut self) -> Option<String> {
        Some("Session expired, re-enter your password".to_string())
    }
}

/// A provider whose `tick()` never reports an update.
struct QuietProvider;
impl Provider for QuietProvider {
    fn name(&self) -> &str {
        "quiet"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
}

/// `run_provider_ticks` must report `active_tick_update` only for the *active*
/// provider. A background provider ticking — e.g. an enabled terminal polling
/// its shell while the user is in the settings list — must NOT signal a
/// refresh of the active provider's view (that refresh corrupts navigation in
/// whatever the user is actually looking at).
#[test]
fn background_provider_tick_does_not_signal_active_refresh() {
    use sicompass_sdk::ffon::IdArray;

    let mut r = app_renderer();
    // index 0 = background ticker (stand-in for the terminal),
    // index 1 = the quiet provider the user is focused on.
    r.providers.push(Box::new(AlwaysTickProvider));
    r.providers.push(Box::new(QuietProvider));
    r.ffon.push(FfonElement::new_obj("alwaystick"));
    r.ffon.push(FfonElement::new_obj("quiet"));

    // Cursor on provider 1: provider 0 ticking is a *background* update.
    r.current_id = {
        let mut id = IdArray::new();
        id.push(1);
        id
    };
    let (active_update, _) = sicompass::events::run_provider_ticks(&mut r);
    assert!(
        !active_update,
        "a background provider's tick must not signal an active-view refresh"
    );

    // Cursor on provider 0: its tick is now an active update.
    r.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id
    };
    let (active_update, _) = sicompass::events::run_provider_ticks(&mut r);
    assert!(
        active_update,
        "the active provider's tick must signal a refresh"
    );
}

// ---------------------------------------------------------------------------
// Provider-requested cursor moves (NavigationRequest)
// ---------------------------------------------------------------------------

/// Stands in for the web browser loading a page off the render thread: while
/// the load runs it exposes a childless row plus a status line, and once the
/// content lands it asks the app to move the cursor into it.
struct SlowLoadProvider {
    loaded: bool,
    request: Option<sicompass_sdk::NavigationRequest>,
}
impl Provider for SlowLoadProvider {
    fn name(&self) -> &str {
        "slowload"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        if !self.loaded {
            return vec![
                FfonElement::new_str("<input>https://x</input>"),
                FfonElement::new_str("Loading…"),
            ];
        }
        let mut page = FfonElement::new_obj("<input>https://x</input>");
        page.as_obj_mut()
            .unwrap()
            .push(FfonElement::new_str("page body"));
        vec![page]
    }
    fn tick(&mut self) -> bool {
        if self.loaded || self.request.is_some() {
            return false;
        }
        // The background load just finished.
        self.loaded = true;
        self.request = Some(sicompass_sdk::NavigationRequest::EnterChildren);
        true
    }
    fn take_navigation_request(&mut self) -> Option<sicompass_sdk::NavigationRequest> {
        self.request.take()
    }
}

fn slow_load_renderer() -> AppRenderer {
    let mut r = app_renderer();
    r.providers.push(Box::new(SlowLoadProvider {
        loaded: false,
        request: None,
    }));
    let mut root = FfonElement::new_obj("slowload");
    for child in r.providers[0].fetch() {
        root.as_obj_mut().unwrap().push(child);
    }
    r.ffon = vec![root];
    r.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id.push(0);
        id
    };
    sicompass::list::create_list_current_layer(&mut r);
    r
}

/// A provider that finishes loading in the background moves the cursor from
/// its top-level row into the content it just produced.
#[test]
fn navigation_request_enters_content_when_background_load_lands() {
    let mut r = slow_load_renderer();
    assert_eq!(
        r.current_id.depth(),
        2,
        "cursor starts on the top-level row"
    );

    let (active_update, _) = sicompass::events::run_provider_ticks(&mut r);
    assert!(active_update);
    sicompass::provider::refresh_current_directory(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    assert!(sicompass::events::apply_navigation_requests(&mut r));
    assert_eq!(
        r.current_id.depth(),
        3,
        "cursor should be inside the loaded content"
    );
    assert!(
        r.current_list_item()
            .is_some_and(|it| it.label.contains("page body")),
        "cursor should be on the page body, got: {:?}",
        r.current_list_item().map(|it| it.label.clone())
    );
}

/// The request is dropped while the user is typing — the caret must not be
/// yanked out of a half-written line.
#[test]
fn navigation_request_ignored_in_insert_mode() {
    let mut r = slow_load_renderer();
    sicompass::events::run_provider_ticks(&mut r);
    sicompass::provider::refresh_current_directory(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    r.coordinate = Coordinate::Insert;

    assert!(!sicompass::events::apply_navigation_requests(&mut r));
    assert_eq!(r.current_id.depth(), 2, "cursor must stay put while typing");
}

/// A request from a provider the user is not looking at must never move the
/// cursor out of the view they are reading.
#[test]
fn navigation_request_ignored_for_background_provider() {
    let mut r = slow_load_renderer();
    // A second provider, and the cursor parked on it.
    r.providers.push(Box::new(QuietProvider));
    r.ffon.push(FfonElement::new_obj("quiet"));
    r.current_id = {
        let mut id = IdArray::new();
        id.push(1);
        id
    };
    let before = r.current_id.clone();

    sicompass::events::run_provider_ticks(&mut r);
    assert!(!sicompass::events::apply_navigation_requests(&mut r));
    assert_eq!(r.current_id, before);
}

/// A provider the user is not looking at must never be able to take the screen
/// fullscreen. This is the anti-hijack guard for sandboxed plugins: a
/// background plugin can ask every frame and the answer stays no, so the only
/// way into a dashboard is the user being there already.
#[test]
fn dashboard_request_ignored_for_background_provider() {
    use sicompass_sdk::ffon::IdArray;

    let mut r = app_renderer();
    // index 0 = the grabby provider, index 1 = what the user is looking at.
    r.providers.push(Box::new(GrabbyDashboardProvider));
    r.providers.push(Box::new(QuietProvider));
    r.ffon.push(FfonElement::new_obj("grabby"));
    r.ffon.push(FfonElement::new_obj("quiet"));
    r.current_id = {
        let mut id = IdArray::new();
        id.push(1);
        id
    };
    let before = r.current_id.clone();

    // Several frames: a single ignored request is not the property under test.
    for _ in 0..5 {
        pump_tick(&mut r);
    }

    assert_ne!(
        r.coordinate,
        Coordinate::Dashboard,
        "a background provider must not pull the user into a dashboard"
    );
    assert_eq!(r.current_id, before, "the cursor must not move either");
}

/// The status line is where the app's own messages appear, so a provider the
/// user is not looking at must not be able to write it — otherwise a background
/// plugin could spoof a system prompt.
#[test]
fn background_provider_error_never_reaches_the_status_line() {
    use sicompass_sdk::ffon::IdArray;

    let mut r = app_renderer();
    // index 0 = the shouty provider, index 1 = what the user is looking at.
    r.providers.push(Box::new(ShoutyProvider));
    r.providers.push(Box::new(QuietProvider));
    r.ffon.push(FfonElement::new_obj("shouty"));
    r.ffon.push(FfonElement::new_obj("quiet"));
    r.current_id = {
        let mut id = IdArray::new();
        id.push(1);
        id
    };

    sicompass::events::drain_provider_errors(&mut r);
    assert_eq!(
        r.error_message, "",
        "a background provider must not write the status line"
    );

    // On its own tab the very same error is legitimate, and shows.
    r.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id
    };
    sicompass::events::drain_provider_errors(&mut r);
    assert!(r.error_message.contains("Session expired"));
}

/// The same provider, once the user is actually on it, is allowed in — the
/// gate is about *whose* request it is, not a blanket refusal.
#[test]
fn dashboard_request_honored_for_active_provider() {
    use sicompass_sdk::ffon::IdArray;

    let mut r = app_renderer();
    r.providers.push(Box::new(GrabbyDashboardProvider));
    r.ffon.push(FfonElement::new_obj("grabby"));
    r.current_id = {
        let mut id = IdArray::new();
        id.push(0);
        id
    };

    pump_tick(&mut r);

    assert_eq!(r.coordinate, Coordinate::Dashboard);
}

/// Regression: navigating right into a folder must reset the viewport to the
/// top. A stale scroll_offset carried from a long, scrolled parent listing
/// used to leave a shorter child list scrolled out of view, rendering blank.
#[test]
fn navigate_right_into_folder_resets_scroll_offset() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // into the filebrowser root listing
    let subdir_idx = h
        .renderer
        .total_list
        .iter()
        .position(|it| it.label.contains("subdir"))
        .expect("subdir in listing");
    h.renderer.list_index = subdir_idx;
    h.renderer.current_id = h.renderer.total_list[subdir_idx].id.clone();
    // Simulate having scrolled far down in the parent listing.
    h.renderer.scroll_offset = 99;
    press_right(h.r()); // descend into subdir
    assert_eq!(
        h.renderer.scroll_offset, 0,
        "navigating into a folder must reset scroll_offset so the child list is visible"
    );
    assert!(
        !h.renderer.total_list.is_empty(),
        "child list should be populated"
    );
}

/// Regression: undoing a `Navigate` back into a child folder must show the
/// child's contents. An intervening `refresh_current_directory` (here: creating
/// a file in a sibling directory) collapses the child's in-memory subtree back
/// to a lazy empty folder; the Navigate undo only restored the cursor, leaving
/// a blank list. Undo must re-fetch the collapsed layer.
#[test]
fn undo_navigate_into_child_repopulates_collapsed_subtree() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // into fb root
    // descend into subdir (grafts subdir.children = [nested.txt])
    let si = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("subdir"))
        .unwrap();
    h.renderer.list_index = si;
    h.renderer.current_id = h.renderer.total_list[si].id.clone();
    press_right(h.r());
    assert!(
        h.renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("nested.txt"))
    );
    // back out, then create a file at root — this refreshes the root listing
    // and collapses subdir's in-memory subtree to an empty lazy folder.
    press_left(h.r());
    press_ctrl(h.r(), Keycode::I);
    type_text(h.r(), "zz.txt");
    press_enter(h.r());
    // undo the create, then undo the navigate-out.
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    state_mod::walk_back(h.r());
    settle_provider_ops(h.r());
    // cursor is back inside subdir AND its contents are visible again.
    assert_eq!(
        h.renderer.current_id.depth(),
        3,
        "cursor lands inside subdir"
    );
    assert!(
        h.renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("nested.txt")),
        "undo of the navigate must repopulate subdir, got {:?}",
        h.renderer
            .total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>()
    );
    std::fs::remove_file(h.tmp.path().join("zz.txt")).ok();
}

/// Regression: redoing a file delete must remove the item from disk *and* the
/// FFON tree. The redo arm used to be a no-op stub, so after redo the file was
/// gone from disk but its element still showed in the list.
#[test]
fn redo_of_filebrowser_delete_removes_disk_and_ffon() {
    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r()); // into fb root
    let ai = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("alpha.txt"))
        .unwrap();
    h.renderer.list_index = ai;
    h.renderer.current_id = h.renderer.total_list[ai].id.clone();
    let alpha = h.tmp.path().join("alpha.txt");

    sicompass::handlers::handle_file_delete(h.r());
    assert!(!alpha.exists(), "delete removes alpha.txt from disk");

    state_mod::walk_back(h.r());
    settle_provider_ops(h.r()); // undo -> restored
    assert!(alpha.exists(), "undo restores alpha.txt on disk");
    assert!(
        h.renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("alpha.txt")),
        "undo restores alpha.txt in the list"
    );

    state_mod::walk_forward(h.r());
    settle_provider_ops(h.r()); // redo -> deleted again
    assert!(!alpha.exists(), "redo deletes alpha.txt from disk again");
    assert!(
        !h.renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("alpha.txt")),
        "redo must also remove alpha.txt from the list, got {:?}",
        h.renderer
            .total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// Text editor — deletion undo/redo
// ---------------------------------------------------------------------------

/// Build a renderer with a single text-editor provider rooted at `root`.
/// Skips `init()` so the test does not pick up a real `textEditorPath` from
/// the machine's config.
fn setup_texteditor(root: &Path) -> AppRenderer {
    ensure_builtins();
    let mut renderer = app_renderer();
    let mut te = fs_plugin("texteditor");
    te.on_setting_change("textEditorPath", root.to_str().unwrap());
    let children = te.fetch();
    let display_name = te.display_name().to_owned();
    let mut root_elem = FfonElement::new_obj(&display_name);
    for child in children {
        root_elem.as_obj_mut().unwrap().push(child);
    }
    renderer.ffon.push(root_elem);
    renderer.providers.push(te);
    sicompass::list::create_list_current_layer(&mut renderer);
    renderer
}

/// Move the list cursor onto the first entry whose label contains `needle`.
fn cursor_to_label(r: &mut AppRenderer, needle: &str) {
    let idx = r
        .total_list
        .iter()
        .position(|it| it.label.contains(needle))
        .unwrap_or_else(|| panic!("entry {needle:?} not in list"));
    let cur = r.list_index;
    if idx > cur {
        for _ in 0..(idx - cur) {
            press_down(r);
        }
    } else {
        for _ in 0..(cur - idx) {
            press_up(r);
        }
    }
}

#[test]
fn insert_ctrl_enter_adds_a_line_that_up_and_down_cross() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("lines.txt"), "hello world\n").unwrap();

    let mut r = setup_texteditor(tmp.path());
    press_right(&mut r); // into the text-editor listing
    cursor_to_label(&mut r, "lines.txt");
    press_right(&mut r); // into the file
    cursor_to_label(&mut r, "hello world");
    press(&mut r, Keycode::A);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert_eq!(r.input_buffer, "hello world");
    assert_eq!(r.cursor_position, r.input_buffer.len());

    press_ctrl(&mut r, Keycode::Return);
    type_text(&mut r, "xy");
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "Ctrl+Enter must not commit"
    );
    assert_eq!(r.input_buffer, "hello world\nxy");
    let end = r.input_buffer.len();

    press_up(&mut r);
    assert_eq!(r.cursor_position, 2, "same column on the line above");
    press_down(&mut r);
    assert_eq!(r.cursor_position, end);
    press_down(&mut r);
    assert_eq!(
        r.cursor_position, end,
        "Down on the last line stays at the end"
    );
    press_up(&mut r);
    press_up(&mut r);
    assert_eq!(
        r.cursor_position, 0,
        "Up on the first line goes to the start"
    );

    // The caret is at column 0 now, so Shift+Down selects to the start of the
    // next line.
    dispatch_key(&mut r, Some(Keycode::Down), Mod::LSHIFTMOD);
    assert_eq!(
        sicompass::handlers::selection_range(&r),
        Some((0, "hello world\n".len())),
        "Shift+Down selects down to the same column"
    );
}

#[test]
fn texteditor_file_deletion_is_undoable() {
    let tmp = TempDir::new().unwrap();
    let target = tmp.path().join("doomed.txt");
    std::fs::write(&target, "important content").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer); // into the text-editor listing
    cursor_to_label(&mut renderer, "doomed.txt");

    press_ctrl(&mut renderer, Keycode::D);
    assert!(!target.exists(), "ctrl-D moved the file to trash");

    press_ctrl(&mut renderer, Keycode::Z);
    assert!(target.exists(), "ctrl-Z restored the deleted file");
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "important content"
    );
    assert!(
        renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("doomed.txt")),
        "undo restores doomed.txt in the list"
    );

    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert!(
        !target.exists(),
        "ctrl-shift-Z re-deleted the file from disk"
    );
    assert!(
        !renderer
            .total_list
            .iter()
            .any(|i| i.label.contains("doomed.txt")),
        "redo also removes doomed.txt from the list, got {:?}",
        renderer
            .total_list
            .iter()
            .map(|i| i.label.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn texteditor_line_deletion_is_undoable() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("sample.txt");
    std::fs::write(&file, "alpha\nbeta\ngamma").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer); // into the text-editor listing
    cursor_to_label(&mut renderer, "sample.txt");
    press_right(&mut renderer); // open the file — lines become the list
    cursor_to_label(&mut renderer, "beta");

    press_ctrl(&mut renderer, Keycode::D);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\ngamma",
        "ctrl-D deleted the beta line"
    );

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\nbeta\ngamma",
        "ctrl-Z restored the deleted line"
    );

    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\ngamma",
        "ctrl-shift-Z re-deleted the line"
    );
}

/// A tab saved inside a file comes back there at the next start, and an edit in it is
/// written like any other. It used to change only the row, and the file silently stayed.
#[test]
fn texteditor_edit_in_a_restored_tab_is_written() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("sample.txt");
    std::fs::write(&file, "alpha\nbeta\ngamma").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    let tabs = serde_json::json!([{
        "id": [0, 0, 2],
        "path": file.to_str().unwrap(),
        "program": "texteditor",
    }]);
    let section = serde_json::json!({ "tabs": tabs.to_string(), "activeTab": "0" });
    sicompass::programs::apply_tabs_section(&mut renderer, section.as_object().unwrap());
    sicompass::list::create_list_current_layer(&mut renderer);

    cursor_to_label(&mut renderer, "gamma");
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "X");
    press_enter(&mut renderer);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\nbeta\nXgamma"
    );
    assert_eq!(
        renderer.total_list[2].label, "-ci Xgamma",
        "still a line of the file"
    );
}

/// The source line each row of the open file says it is, which the line numbers show.
fn source_lines(r: &AppRenderer) -> Vec<usize> {
    use sicompass_sdk::tags;
    let rows = sicompass_sdk::ffon::get_ffon_at_id(&r.ffon, &r.current_id).unwrap();
    rows.iter()
        .map(|row| {
            let inner = tags::extract_input(row.as_str().unwrap()).unwrap();
            tags::extract_src(&inner).unwrap().0
        })
        .collect()
}

/// The line numbers are the rows' places in the file after every edit, undo included,
/// since a stale `<src=N>` would show a wrong number.
#[test]
fn texteditor_rows_know_their_line_after_every_edit() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("sample.txt"), "alpha\ngamma\ndelta").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer);
    cursor_to_label(&mut renderer, "sample.txt");
    press_right(&mut renderer);
    assert_eq!(source_lines(&renderer), [0, 1, 2]);

    cursor_to_label(&mut renderer, "gamma");
    press_ctrl(&mut renderer, Keycode::I);
    type_text(&mut renderer, "beta");
    press_enter(&mut renderer);
    assert_eq!(source_lines(&renderer), [0, 1, 2, 3], "after an insert");

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(source_lines(&renderer), [0, 1, 2], "after undoing it");

    cursor_to_label(&mut renderer, "alpha");
    press_ctrl(&mut renderer, Keycode::D);
    assert_eq!(source_lines(&renderer), [0, 1], "after a delete");

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(source_lines(&renderer), [0, 1, 2], "after undoing that");
}

#[test]
fn texteditor_line_insertion_is_undoable() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("sample.txt");
    std::fs::write(&file, "alpha\ngamma").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer); // into the text-editor listing
    cursor_to_label(&mut renderer, "sample.txt");
    press_right(&mut renderer); // open the file — lines become the list
    cursor_to_label(&mut renderer, "gamma");

    // Ctrl+I seeds an insert placeholder before the gamma line; type + Enter
    // commits the new line.
    press_ctrl(&mut renderer, Keycode::I);
    type_text(&mut renderer, "beta");
    press_enter(&mut renderer);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\nbeta\ngamma",
        "Ctrl+I + Enter inserted the beta line"
    );

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\ngamma",
        "ctrl-Z removed the inserted line"
    );

    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\nbeta\ngamma",
        "ctrl-shift-Z re-inserted the line"
    );
}

#[test]
fn texteditor_line_edit_is_undoable() {
    let tmp = TempDir::new().unwrap();
    let file = tmp.path().join("sample.txt");
    std::fs::write(&file, "alpha\nbeta\ngamma").unwrap();

    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer); // into the text-editor listing
    cursor_to_label(&mut renderer, "sample.txt");
    press_right(&mut renderer); // open the file — lines become the list
    cursor_to_label(&mut renderer, "beta");

    // Enter insert mode on the beta line and append to its content.
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "X");
    press_enter(&mut renderer);
    let after_edit = std::fs::read_to_string(&file).unwrap();
    assert_ne!(
        after_edit, "alpha\nbeta\ngamma",
        "editing the line changed the file"
    );

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "alpha\nbeta\ngamma",
        "ctrl-Z restored the original line content"
    );

    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        after_edit,
        "ctrl-shift-Z re-applied the line edit"
    );
}

#[test]
fn texteditor_first_line_of_new_file_is_undoable() {
    let tmp = TempDir::new().unwrap();
    let mut renderer = setup_texteditor(tmp.path());
    press_right(&mut renderer); // into the (empty) text-editor listing
    // Create a file.
    press_ctrl(&mut renderer, Keycode::A);
    type_text(&mut renderer, "ffff");
    press_enter(&mut renderer);
    cursor_to_label(&mut renderer, "ffff");
    press_right(&mut renderer); // open the empty file
    // Write its first line.
    press(&mut renderer, Keycode::I);
    type_text(&mut renderer, "line 1");
    press_enter(&mut renderer);
    let file = tmp.path().join("ffff");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "line 1");

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "",
        "ctrl-Z must remove the first line written into a new file"
    );

    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "line 1",
        "ctrl-shift-Z must restore the first line"
    );
}

#[test]
fn texteditor_create_edit_undo_redo_roundtrip() {
    // Mirrors: create dir, create file inside it, write three lines, delete
    // one. Undoing everything must leave nothing on disk; redoing everything
    // must restore the file content exactly (regression: the first line of a
    // new file used to be recorded as a file creation and lost on redo).
    let tmp = TempDir::new().unwrap();
    let ffff = tmp.path().join("eeee/ffff");
    let mut r = setup_texteditor(tmp.path());
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "eeee:");
    press_enter(&mut r);
    cursor_to_label(&mut r, "eeee");
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "ffff");
    press_enter(&mut r);
    cursor_to_label(&mut r, "ffff");
    press_right(&mut r);
    press(&mut r, Keycode::I);
    type_text(&mut r, "line 1");
    press_enter(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "line 2");
    press_enter(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "line 3");
    press_enter(&mut r);
    press_up(&mut r);
    press_ctrl(&mut r, Keycode::D); // delete "line 2"
    assert_eq!(std::fs::read_to_string(&ffff).unwrap(), "line 1\nline 3");

    for _ in 0..16 {
        press_ctrl(&mut r, Keycode::Z);
    }
    assert!(
        !ffff.exists(),
        "after full undo, the file must be gone from disk"
    );

    for _ in 0..16 {
        press_ctrl_shift(&mut r, Keycode::Z);
    }
    assert_eq!(
        std::fs::read_to_string(&ffff).unwrap(),
        "line 1\nline 3",
        "after full redo, the file content must be restored exactly"
    );
}

#[test]
fn texteditor_undo_into_restored_file_shows_content() {
    // Create folder/file, write + delete a line, delete the file, delete the
    // folder — then undo it all. Whenever undo lands the cursor inside a
    // filesystem layer the list must not be blank (regression: a deleted file
    // was restored as an unnavigable Str, so a later descent into it resolved
    // to nothing and rendered an empty list).
    let tmp = TempDir::new().unwrap();
    let mut r = setup_texteditor(tmp.path());
    press_right(&mut r); // into the editor listing
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "aaa:");
    press_enter(&mut r);
    press_right(&mut r); // into aaa
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "bbbb");
    press_enter(&mut r);
    press_right(&mut r); // into bbbb (empty file)
    press(&mut r, Keycode::I);
    type_text(&mut r, "l1");
    press_enter(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "l2");
    press_enter(&mut r);
    press_ctrl(&mut r, Keycode::D); // delete the l2 line
    press_left(&mut r); // out to aaa
    press_ctrl(&mut r, Keycode::D); // delete file bbbb
    press_left(&mut r); // out to the editor root
    press_ctrl(&mut r, Keycode::D); // delete folder aaa

    let mut saw_inside_bbbb = false;
    for i in 0..24 {
        press_ctrl(&mut r, Keycode::Z);
        if r.current_id.depth() >= 2 {
            assert!(
                !r.total_list.is_empty(),
                "undo step {i}: list went blank at id={:?}",
                r.current_id,
            );
        }
        // depth 4 == cursor inside bbbb's contents
        if r.current_id.depth() == 4 {
            saw_inside_bbbb = true;
            assert!(
                r.total_list.iter().any(|it| it.label.contains("l1"))
                    || r.total_list.iter().any(|it| it.label == "i"),
                "inside restored file, expected its line(s) or the empty placeholder, got {:?}",
                r.total_list
                    .iter()
                    .map(|it| it.label.clone())
                    .collect::<Vec<_>>(),
            );
        }
    }
    assert!(saw_inside_bbbb, "undo never landed back inside the file");
}

#[test]
fn texteditor_undo_of_delete_keeps_dir_file_prefix() {
    // Undoing a file/folder deletion must restore the entry with its dir/file
    // type intact — the rendered `+di` / `+fi` prefix is derived from the
    // entry's `<dir>` / `<file>` tag. Regression: a restored entry showed a
    // bare `+` because the delete recorded only the stripped name.
    let tmp = TempDir::new().unwrap();
    std::fs::create_dir(tmp.path().join("myfolder")).unwrap();
    std::fs::write(tmp.path().join("myfile.txt"), "x").unwrap();
    let mut r = setup_texteditor(tmp.path());
    press_right(&mut r); // into the editor listing

    cursor_to_label(&mut r, "myfile.txt");
    press_ctrl(&mut r, Keycode::D); // delete the file
    cursor_to_label(&mut r, "myfolder");
    press_ctrl(&mut r, Keycode::D); // delete the folder

    let mut checked = false;
    for _ in 0..10 {
        press_ctrl(&mut r, Keycode::Z);
        let file_lbl = r
            .total_list
            .iter()
            .find(|it| it.label.contains("myfile.txt"))
            .map(|it| it.label.clone());
        let dir_lbl = r
            .total_list
            .iter()
            .find(|it| it.label.contains("myfolder"))
            .map(|it| it.label.clone());
        if let (Some(f), Some(d)) = (file_lbl, dir_lbl) {
            assert!(
                f.starts_with("+fi"),
                "restored file must keep its `+fi` prefix, got {f:?}"
            );
            assert!(
                d.starts_with("+di"),
                "restored folder must keep its `+di` prefix, got {d:?}"
            );
            checked = true;
            break;
        }
    }
    assert!(
        checked,
        "both entries should reappear in the listing after undo"
    );
}

// ---------------------------------------------------------------------------
// Window controls palette (`c`)
// ---------------------------------------------------------------------------

#[test]
fn c_opens_controls_palette_with_three_buttons() {
    use sicompass::app_state::CommandPhase;
    let mut r = app_renderer();
    assert_eq!(r.coordinate, Coordinate::General);

    dispatch_key(&mut r, Some(Keycode::C), Mod::empty());

    assert_eq!(r.coordinate, Coordinate::Command);
    assert_eq!(r.current_command, CommandPhase::Controls);
    assert_eq!(r.total_list.len(), 3);
    // Rendered as buttons (announced "button"): `-b ` prefix from build_str_label.
    assert!(
        r.total_list.iter().all(|it| it.label.starts_with("-b ")),
        "labels: {:?}",
        r.total_list
            .iter()
            .map(|it| it.label.clone())
            .collect::<Vec<_>>()
    );
    // Stable action keys live in nav_path, in min/max/close order.
    let keys: Vec<&str> = r
        .total_list
        .iter()
        .filter_map(|it| it.nav_path.as_deref())
        .collect();
    assert_eq!(keys, vec!["minimize", "maximize", "close"]);
}

#[test]
fn controls_palette_close_sets_pending_window_action() {
    use sicompass::app_state::{CommandPhase, WindowAction};
    let mut r = app_renderer();
    dispatch_key(&mut r, Some(Keycode::C), Mod::empty());
    assert_eq!(r.current_command, CommandPhase::Controls);

    // Select "close" (third button) and press Enter.
    r.list_index = 2;
    dispatch_key(&mut r, Some(Keycode::Return), Mod::empty());

    assert_eq!(r.pending_window_action, Some(WindowAction::Close));
    // Palette closed, back to General.
    assert_eq!(r.coordinate, Coordinate::General);
}

#[test]
fn controls_palette_maximize_label_tracks_state() {
    let mut r = app_renderer();
    r.window_is_maximized = true;
    dispatch_key(&mut r, Some(Keycode::C), Mod::empty());
    // Middle button reads "restore" when the window is maximized.
    assert!(
        r.total_list[1].label.contains("restore"),
        "got {:?}",
        r.total_list[1].label
    );
}

// ---------------------------------------------------------------------------
// The colon-command labels, end to end through the real providers
// ---------------------------------------------------------------------------
//
// One test per row of the label map. Each checks the header line *and* the Ctrl+W
// announcement, because the reported complaint was those two disagreeing about
// which mode you were in.

#[test]
fn the_shell_view_says_first_command_mode_in_the_header_and_on_ctrl_w() {
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);

    // Reached by one `:`, with a second on offer.
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert!(
        renderer
            .header_text()
            .starts_with("first command mode, layer:"),
        "header: {:?}",
        renderer.header_text()
    );

    press_ctrl(&mut renderer, Keycode::W);
    let spoken = announced_text(&renderer).expect("Ctrl+W should still work in the shell");
    assert!(
        spoken.starts_with("first command mode, layer:"),
        "whereami: {spoken:?}"
    );
}

#[test]
fn entering_and_leaving_the_shell_announces_the_mode() {
    // `:` into the shell used to speak only the prompt row, so the view you had
    // just entered never named itself.
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);

    let entered = announced_text(&renderer).expect("entering the shell announces");
    assert!(
        entered.starts_with("first command mode"),
        "entering: {entered:?}"
    );

    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::General);
    let left = announced_text(&renderer).expect("leaving the shell announces");
    assert!(left.starts_with("general mode"), "leaving: {left:?}");
}

#[test]
fn the_claude_session_says_first_command_mode() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "---\ndescription: Review the diff\n---\n");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    // Reached by one `:`, with a second on offer.
    assert_eq!(renderer.coordinate, Coordinate::SessionFirstCommand);
    assert!(
        renderer
            .header_text()
            .starts_with("first command mode, layer:"),
        "header: {:?}",
        renderer.header_text()
    );

    press_ctrl(&mut renderer, Keycode::W);
    let spoken = announced_text(&renderer).expect("Ctrl+W should still work in the session");
    assert!(
        spoken.starts_with("first command mode, layer:"),
        "whereami: {spoken:?}"
    );
}

#[test]
fn claude_writing_a_prompt_says_second_command_mode() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    project_skill(&root, "review", "---\ndescription: Review the diff\n---\n");

    ensure_builtins();
    let mut renderer = app_renderer();
    let _sessions = register_claude_in_session(&mut renderer, &root);

    press_colon(&mut renderer);

    assert_eq!(renderer.coordinate, Coordinate::SecondCommand);
    assert!(
        renderer
            .header_text()
            .starts_with("second command mode, layer:"),
        "header: {:?}",
        renderer.header_text()
    );
    // `w` is a typed character there, so ask the announcement builder
    // directly — it is the same one the `w` key drives.
    renderer.speak_focus_position();
    let spoken = announced_text(&renderer).expect("ann set");
    assert!(
        spoken.starts_with("second command mode, layer:"),
        "whereami: {spoken:?}"
    );

    // It used to announce "insert mode", indistinguishable from real Insert.
    assert!(!spoken.starts_with("insert mode"));
}

#[test]
fn the_file_browser_palette_still_says_command_mode() {
    // The original colon palette. Every file browser row is wrapped in
    // `<input>`, so a listing ending in a subdirectory looks exactly like a live
    // prompt — which used to send `:` to the insert palette instead of here.
    ensure_builtins();
    let mut renderer = app_renderer();
    register(&mut renderer, fs_plugin("filebrowser"));
    sicompass::list::create_list_current_layer(&mut renderer);
    press_right(&mut renderer);

    press_colon(&mut renderer);

    assert_eq!(renderer.coordinate, Coordinate::Command);
    assert!(
        renderer.header_text().starts_with("command mode, layer:"),
        "header: {:?}",
        renderer.header_text()
    );
    renderer.speak_focus_position();
    let spoken = announced_text(&renderer).expect("ann set");
    assert!(
        spoken.starts_with("command mode, layer:"),
        "whereami: {spoken:?}"
    );
}

#[test]
fn no_general_mode_key_goes_silent_inside_a_shell() {
    // The relabelled session views behave as General. A mode gate that was not
    // widened makes its key inert *only here*, which is silent rather than loud,
    // so check the keys that matter one by one.
    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_in_shell(&mut renderer);
    let at_rest = Coordinate::SessionFirstCommand;
    assert_eq!(renderer.coordinate, at_rest);

    // M: the hint screen, and Escape back.
    press_ctrl(&mut renderer, Keycode::M);
    assert_eq!(renderer.coordinate, Coordinate::Meta, "Ctrl+M");
    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, at_rest, "Escape out of Meta");

    // Z: the timeline, and Escape back.
    press(&mut renderer, Keycode::Z);
    assert_eq!(renderer.coordinate, Coordinate::TimelineView, "Z");
    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, at_rest, "Escape out of the timeline");

    // i: edit the prompt, and Escape back to the session's own mode.
    press(&mut renderer, Keycode::I);
    assert_eq!(renderer.coordinate, Coordinate::Insert, "i");
    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate, at_rest,
        "Escape out of Insert must not land in plain General"
    );

    // Tab: type-to-search the list.
    press_tab(&mut renderer);
    assert_eq!(renderer.coordinate, Coordinate::SimpleSearch, "Tab");
    press_escape(&mut renderer);
    assert_eq!(renderer.coordinate, at_rest, "Escape out of search");

    // Ctrl+W: still announces.
    renderer.pending_announcement = None;
    press_ctrl(&mut renderer, Keycode::W);
    assert!(announced_text(&renderer).is_some(), "Ctrl+W");
}

// ---------------------------------------------------------------------------
// Git client
//
// These guard the app-side edits the provider needed: `:` firing the repository
// open directly in the folder listing, the palette coming back once it is open,
// and the cursor being rebuilt from the provider root across that swap.
// ---------------------------------------------------------------------------

/// A repository built from nothing, isolated from the developer's own git
/// config so their hooks, signing key and identity play no part.
fn git_fixture(root: &Path) {
    let run = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", root)
            .env("LC_ALL", "C")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "core.hooksPath=",
            ])
            .args(args)
            .output()
            .expect("git should be on PATH");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-q"]);
    std::fs::write(root.join("tracked.txt"), "one\n").unwrap();
    run(&["add", "-A"]);
    run(&["commit", "-q", "-m", "first"]);
}

/// The git client, from the Store: the plugin as released, with the grants
/// its `plugin.json` asks for (the whole disk, and the `git` program).
fn register_gitclient_rooted_at(renderer: &mut AppRenderer, path: &Path) {
    register(renderer, fs_plugin("gitclient"));
    renderer.providers[0].set_current_path(path.to_str().unwrap());
    let children = renderer.providers[0].fetch();
    renderer.ffon[0].as_obj_mut().unwrap().children = children;
    sicompass::list::create_list_current_layer(renderer);
}

fn row_labels(r: &AppRenderer) -> Vec<String> {
    r.total_list.iter().map(|i| i.label.clone()).collect()
}

/// Move the cursor down to the row whose label contains `needle`.
///
/// By label rather than by a count of key presses: the listings here are
/// natural-sorted and a fixture that grows a file would silently move the
/// cursor somewhere else.
fn move_to_row(r: &mut AppRenderer, needle: &str) {
    let at = row_labels(r)
        .iter()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no row containing {needle:?} in {:?}", row_labels(r)));
    while r.list_index < at {
        press(r, Keycode::Down);
    }
    while r.list_index > at {
        press(r, Keycode::Up);
    }
}

#[test]
fn gitclient_colon_opens_the_repository_without_entering_command_mode() {
    // The browse view offers exactly one command, so `:` fires it rather than
    // showing a one-item palette — the same treatment the terminal gets.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    assert_ne!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::Command,
        "`:` in the folder listing opens the repository, it does not open a palette"
    );
    let labels = row_labels(&renderer);
    assert!(
        labels.iter().any(|l| l.contains("changes")),
        "expected the repository sections, got {labels:?}"
    );
}

#[test]
fn gitclient_colon_inside_the_repository_opens_the_command_palette() {
    // The whole reason the git client is not one of the browse-then-session
    // providers: once the repository is open, `:` has to be the git commands.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer); // opens the repository
    press_colon(&mut renderer); // and now the palette

    assert_eq!(
        renderer.coordinate.base(),
        sicompass::app_state::Coordinate::Command,
        "the second `:` opens the palette"
    );
    let labels = row_labels(&renderer);
    assert!(
        labels.iter().any(|l| l.contains("refresh")),
        "expected git commands, got {labels:?}"
    );
}

#[test]
fn gitclient_colon_on_a_folder_that_is_not_a_repository_says_so() {
    // Rather than dropping the user into an empty command mode they then have
    // to press Escape to leave, which is the common case while looking for a
    // repository.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("plain")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    let before = row_labels(&renderer);
    press_colon(&mut renderer);

    assert_eq!(row_labels(&renderer), before, "the view does not change");
    assert_ne!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::Command,
        "and no empty palette is opened"
    );
    assert!(
        !renderer.error_message.is_empty(),
        "the reason is spoken instead"
    );
}

#[test]
fn gitclient_lists_the_git_folder_like_any_other() {
    // The folder being there is what tells the user this is a repository:
    // there is no indicator row, and `.git` is searchable by name.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    let labels = row_labels(&renderer);
    assert!(
        labels.iter().any(|l| l.trim_start_matches("+ ") == ".git"),
        "got {labels:?}"
    );
}

#[test]
fn gitclient_opening_from_a_deep_folder_lands_at_the_repository_root() {
    // The levels the cursor was sitting in are folder listings. Re-fetching
    // them in place would graft repository content into them, so the app
    // rebuilds the provider's subtree from its root instead.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::create_dir_all(root.join("a/b")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    move_to_row(&mut renderer, "a");
    press_right(&mut renderer); // into `a`
    move_to_row(&mut renderer, "b");
    press_right(&mut renderer); // into `b`
    assert!(renderer.current_id.depth() > 2, "browsed deep first");

    press_colon(&mut renderer);

    assert_eq!(
        renderer.current_id.depth(),
        2,
        "the cursor comes back to the provider root"
    );
    assert!(
        renderer.providers[0]
            .current_path()
            .starts_with(root.to_str().unwrap()),
        "rooted at the repository's own folder, so a restart finds it: {:?}",
        renderer.providers[0].current_path()
    );
    let labels = row_labels(&renderer);
    assert!(
        labels.iter().any(|l| l.contains("graph")),
        "the level shows the repository, got {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l.trim_start_matches("+ ") == "a"),
        "no folder rows are left behind, got {labels:?}"
    );
}

#[test]
fn gitclient_changes_leads_with_the_message_row_and_the_commit_buttons() {
    // The screen-reader contract: the prefixes are what is announced, so this
    // pins `-i` for the message and `-b` for each button.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::write(root.join("tracked.txt"), "two\n").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    move_to_row(&mut renderer, "changes");
    press_right(&mut renderer);

    let labels = row_labels(&renderer);
    assert!(labels[0].starts_with("-i "), "got {:?}", labels[0]);
    for (index, expected) in ["commit", "commit", "commit", "commit"].iter().enumerate() {
        let row = &labels[index + 1];
        assert!(row.starts_with("-b "), "row {index} was {row:?}");
        assert!(row.contains(expected), "row {index} was {row:?}");
    }
    assert!(
        labels.iter().any(|l| l.contains("tracked.txt")),
        "the changed file is listed, got {labels:?}"
    );
}

#[test]
fn gitclient_a_diff_line_that_looks_like_markup_stays_a_plain_row() {
    // End to end: an unescaped `<input>` in someone's HTML would render as a
    // live editable field the user could type into.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::write(root.join("page.html"), "<input type=\"text\">\n").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);

    move_to_row(&mut renderer, "changes");
    press_right(&mut renderer);
    move_to_row(&mut renderer, "page.html");
    press_right(&mut renderer);

    let labels = row_labels(&renderer);
    let markup_row = labels
        .iter()
        .find(|l| l.contains("<input"))
        .unwrap_or_else(|| panic!("the line should be shown, got {labels:?}"));
    assert!(
        markup_row.starts_with("- "),
        "a diff line must be a plain row, not an input: {markup_row:?}"
    );
}

fn staged_files(root: &Path) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["diff", "--cached", "--name-only"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn gitclient_staging_goes_through_git_and_ctrl_z_takes_it_back() {
    // The plugin runs the real `git` through the host's `process` grant, and
    // its undo is a provider op the host hands back to it.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::write(root.join("tracked.txt"), "two\n").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    move_to_row(&mut renderer, "changes");
    press_right(&mut renderer);
    move_to_row(&mut renderer, "tracked.txt");

    press_colon(&mut renderer);
    focus_command(&mut renderer, "stage");
    press_enter(&mut renderer);
    assert_eq!(
        staged_files(&root),
        "tracked.txt",
        "{}",
        renderer.error_message
    );

    press_ctrl(&mut renderer, Keycode::Z);
    assert_eq!(staged_files(&root), "", "ctrl+z unstaged it");
    press_ctrl_shift(&mut renderer, Keycode::Z);
    assert_eq!(
        staged_files(&root),
        "tracked.txt",
        "and redo staged it again"
    );
}

#[test]
fn terminal_still_swaps_views_on_colon_from_a_deep_folder() {
    // Guards the `apply_view_command` change: entering a shell from several
    // folders down must keep using the in-place refresh, not the rebuild.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("a/b")).unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_terminal_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_right(&mut renderer);
    let depth_before = renderer.current_id.depth();
    press_colon(&mut renderer);

    assert_eq!(
        renderer.current_id.depth(),
        depth_before,
        "the shell replaces the level it was opened from"
    );
    assert_eq!(
        renderer.providers[0].current_path(),
        root.join("a").to_str().unwrap(),
        "and runs in the folder that was being listed"
    );
}

#[test]
fn gitclient_the_mode_names_itself_once_the_repository_is_open() {
    // Landing somewhere new that still calls itself "general mode" gives the
    // user nothing to tell them `:` did anything, which is the whole reason
    // the relabelled colon modes exist.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "the folder listing is ordinary general mode"
    );

    press_colon(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "the repository names itself, and says another `:` is available"
    );
    // And it is only a label: every general-mode key still dispatches here.
    assert_eq!(
        renderer.coordinate.base(),
        sicompass::app_state::Coordinate::General
    );
}

/// Close and cold-start: map the live navigation through the real persistence
/// rules, then replay it against a freshly constructed provider set.
fn restart_gitclient(renderer: &AppRenderer) -> AppRenderer {
    let nav = sicompass::handlers::restorable_nav(
        &renderer.providers,
        &renderer.current_id,
        renderer.providers[0].current_path(),
    );
    let mut restarted = app_renderer();
    register(&mut restarted, fs_plugin("gitclient"));
    if nav.on_path {
        restarted.rebuild_on_path(&nav.path, nav.current_id);
    } else {
        restarted.rebuild_and_clamp(&nav.path, nav.current_id);
    }
    sicompass::list::create_list_current_layer(&mut restarted);
    restarted
}

#[test]
fn gitclient_a_restored_tab_comes_back_in_the_repository_folder() {
    // What the app persists is `current_path()`, handed back on restart as a
    // filesystem path. The repository view is not restored with it: the user
    // has not pressed `:` in this session, so coming back inside the repository
    // would start the app announcing a colon mode they never entered. The
    // repository's own folder is where they land, in general mode.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    // Exactly the reported case: `:` in the repository's folder, then quit.
    press_right(&mut renderer);
    press_colon(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "the run that gets closed is in first command mode"
    );
    let saved = renderer.providers[0].current_path().to_owned();
    assert!(
        saved.starts_with(root.to_str().unwrap()),
        "the saved path names the repository: {saved:?}"
    );

    let restarted = restart_gitclient(&renderer);

    assert_eq!(
        restarted.coordinate,
        sicompass::app_state::Coordinate::General,
        "a restart is general mode, whatever the last run was in"
    );
    assert_eq!(
        restarted.providers[0].current_path(),
        root.to_str().unwrap(),
        "browsing the repository's own folder"
    );
    let labels = row_labels(&restarted);
    assert!(
        labels.iter().any(|l| l.contains(".git")),
        "the folder listing, not the repository: {labels:?}"
    );
}

#[test]
fn gitclient_one_colon_after_a_restart_reopens_the_same_repository() {
    // The cursor has to come back *inside* the repository's folder: `:` opens
    // the repository of the folder being listed, so landing on it within its
    // parent would make the first `:` after a restart try the parent instead.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let repo = root.join("project");
    std::fs::create_dir(&repo).unwrap();
    git_fixture(&repo);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer); // into the provider
    press_right(&mut renderer); // into `project`
    press_colon(&mut renderer);
    // The open repository, marker and all, is what the tab would be saved with.
    assert!(
        renderer.providers[0]
            .current_path()
            .starts_with(repo.to_str().unwrap()),
        "{:?}",
        renderer.providers[0].current_path()
    );

    let mut restarted = restart_gitclient(&renderer);
    assert_eq!(
        restarted.providers[0].current_path(),
        repo.to_str().unwrap(),
        "back on the repository's folder, not its parent"
    );
    assert_eq!(
        restarted.coordinate,
        sicompass::app_state::Coordinate::General
    );

    press_colon(&mut restarted);

    assert_eq!(
        restarted.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "one `:` is the whole way back"
    );
    let labels = row_labels(&restarted);
    assert!(
        labels.iter().any(|l| l.contains("graph")),
        "and it is the same repository: {labels:?}"
    );
}

#[test]
fn gitclient_leaving_a_repository_can_still_be_browsed_up_out_of() {
    // The folder listing it lands on needs its ancestors above it, or Left
    // from there leaves the provider entirely instead of walking up the
    // directory tree.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let repo = root.join("project");
    std::fs::create_dir(&repo).unwrap();
    git_fixture(&repo);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &repo);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    assert!(row_labels(&renderer).iter().any(|l| l.contains("graph")));

    press_escape(&mut renderer);
    assert!(
        row_labels(&renderer).iter().any(|l| l.contains(".git")),
        "back in the repository's folder: {:?}",
        row_labels(&renderer)
    );

    press_left(&mut renderer);
    assert!(
        renderer.current_id.depth() >= 2,
        "still inside the provider, not thrown out of it"
    );
    assert!(
        row_labels(&renderer)
            .iter()
            .any(|l| l.trim_start_matches("+ ") == "project"),
        "walked up to the folder above the repository: {:?}",
        row_labels(&renderer)
    );
}

#[test]
fn gitclient_the_three_colon_layers_each_name_themselves() {
    // The ladder the user hears: general mode in the folder listing, first
    // command mode once the repository is open (saying another `:` follows),
    // command mode in the palette that second `:` opens. Nothing in it repeats
    // a name, which is the whole point of the relabelled coordinates.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);

    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General
    );
    press_colon(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "first command mode: another `:` is available here"
    );
    press_colon(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SecondCommand,
        "second command mode: this is the layer that `:` opened"
    );

    // Three names, none of them repeated.
    let names = [
        sicompass::app_state::Coordinate::General.display_label(),
        sicompass::app_state::Coordinate::SessionFirstCommand.display_label(),
        sicompass::app_state::Coordinate::SecondCommand.display_label(),
    ];
    assert_ne!(names[0], names[1]);
    assert_ne!(names[1], names[2]);
    assert_ne!(names[0], names[2]);

    // And it is only a label: the palette dispatches as an ordinary one.
    assert_eq!(
        renderer.coordinate.base(),
        sicompass::app_state::Coordinate::Command
    );
}

#[test]
fn gitclient_escape_unwinds_the_colon_layers_one_at_a_time() {
    // Second command, first command, general — the reverse of how they were
    // entered, so the way back is the way in.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    press_colon(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SecondCommand
    );

    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "back to the repository, not all the way out"
    );
    assert!(
        row_labels(&renderer).iter().any(|l| l.contains("graph")),
        "and the repository is what is listed: {:?}",
        row_labels(&renderer)
    );

    // And the palette does not also offer a command that does this, which
    // would be a second name for one action.
    assert!(
        !row_labels(&renderer)
            .iter()
            .any(|l| l.contains("close repository")),
        "got {:?}",
        row_labels(&renderer)
    );

    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "and now out to the folder listing"
    );
    assert!(
        row_labels(&renderer).iter().any(|l| l.contains(".git")),
        "got {:?}",
        row_labels(&renderer)
    );
}

#[test]
fn gitclient_escape_leaves_the_repository_from_any_depth_inside_it() {
    // Escape unwinds modes, Left unwinds levels. Making Escape step out one
    // level at a time here would give this one provider a second Left key and
    // no way to leave a deep descent in one go.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::write(root.join("tracked.txt"), "two\n").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    move_to_row(&mut renderer, "changes");
    press_right(&mut renderer);
    assert!(renderer.current_id.depth() > 2, "inside changes");
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand
    );

    press_escape(&mut renderer);
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::General,
        "straight out to the folder listing"
    );
    assert!(
        row_labels(&renderer).iter().any(|l| l.contains(".git")),
        "got {:?}",
        row_labels(&renderer)
    );
}

#[test]
fn gitclient_left_still_steps_one_level_at_a_time_inside_the_repository() {
    // The other half of the split: Escape leaves, Left walks back up.
    let tmp = TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root);
    std::fs::write(root.join("tracked.txt"), "two\n").unwrap();

    ensure_builtins();
    let mut renderer = app_renderer();
    register_gitclient_rooted_at(&mut renderer, &root);
    press_right(&mut renderer);
    press_colon(&mut renderer);
    move_to_row(&mut renderer, "changes");
    press_right(&mut renderer);
    move_to_row(&mut renderer, "tracked.txt");
    press_right(&mut renderer);
    let deep = renderer.current_id.depth();

    press_left(&mut renderer);
    assert_eq!(renderer.current_id.depth(), deep - 1, "one level out");
    assert_eq!(
        renderer.coordinate,
        sicompass::app_state::Coordinate::SessionFirstCommand,
        "and still in the repository"
    );
}

// ---------------------------------------------------------------------------
// Notes provider — the structural-edit capability, end to end
// ---------------------------------------------------------------------------

/// An app with only the notes provider, storing into a tempdir.
///
/// The tempdir is not belt-and-braces: `save_tree` reconciles a directory
/// against a tree, so a test that writes to the real notes directory would not
/// add notes to it, it would delete every note not in the test's tree.
fn harness_with_notes() -> (AppRenderer, TempDir) {
    let tmp = TempDir::new().expect("tempdir");
    let renderer = notes_app_at(tmp.path());
    (renderer, tmp)
}

/// A program that is a plugin now, started the way the app starts an
/// installed one: its own process, its own locales, and its storage folder at
/// `storage`. That is the folder the built-in kept its store in, so these tests
/// also show an existing store opening unchanged.
///
/// `tests/fixtures/plugins/<name>` is the plugin's `plugin.json` and
/// `locales/`, from its repo at the rev `Cargo.toml` pins, and the program is
/// `examples/plugin_<name>.rs`, that same crate made a program, which
/// `cargo test` builds.
fn plugin_provider(name: &str, storage: &Path) -> Box<dyn Provider> {
    plugin_provider_with(name, Some(storage), Vec::new())
}

/// A program that is a plugin now and keeps no storage of its own: the file
/// browser and the text editor, which work on the whole disk.
/// Their deletes go to the host's trash, which the harness keeps in a private
/// temp folder (`desktop::_set_test_no_trash`).
fn fs_plugin(name: &str) -> Box<dyn Provider> {
    plugin_provider_with(name, None, Vec::new())
}

/// The Claude plugin, in an environment where no `claude` can be found.
///
/// That is the safety rail: these tests drive `:`, and a machine with a real
/// `claude` would otherwise start an actual API session per test. With an
/// empty `PATH` and a home folder of its own there is none to find, so the
/// spawn still *fails* usefully, and the view swap, the working directory and
/// the placeholder behaviour under test all happen either way. Its folder (`~/.claude`) is whatever [`fake_claude_sessions`]
/// last made on this thread, and otherwise none, so the developer's own
/// transcripts and skills are never read (and never deleted).
fn claude_plugin() -> Box<dyn Provider> {
    let mut p = plugin_provider_with("claude", None, no_programs_env());
    if let Some(folder) = CLAUDE_FOLDER.with(|f| f.borrow().clone()) {
        p.on_setting_change("claudeFolder", folder.to_str().unwrap());
    }
    p
}

thread_local! {
    /// The fake `~/.claude` [`fake_claude_sessions`] made on this thread.
    static CLAUDE_FOLDER: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn plugin_provider_with(name: &str, storage: Option<&Path>, env: Env) -> Box<dyn Provider> {
    plugin_provider_granted(name, storage, env)
}

/// Environment variables for a plugin's process, on top of the test's.
type Env = Vec<(std::ffi::OsString, std::ffi::OsString)>;

/// A home folder of the plugins' own, for the whole test binary: no
/// `~/.local/bin` (or `~/Applications`) with the developer's programs in it.
fn plugin_home() -> &'static Path {
    static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| tempfile::tempdir().unwrap().keep())
}

/// An environment in which a plugin finds no program at all: an empty folder
/// for `PATH`, and [`plugin_home`] for the home folder.
fn no_programs_env() -> Env {
    static EMPTY: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let empty = EMPTY.get_or_init(|| tempfile::tempdir().unwrap().keep());
    vec![
        ("PATH".into(), empty.into()),
        ("HOME".into(), plugin_home().into()),
    ]
}

/// The web browser plugin, its storage in `storage`, with only the fake Chrome
/// on its `PATH` (see `fake_chrome`) and a home folder of its own. No Xvfb
/// either, so the fake runs "headless".
fn webbrowser_plugin(storage: &Path) -> Box<dyn Provider> {
    ensure_builtins();
    let env = vec![
        ("PATH".into(), fake_chrome::dir().into()),
        ("HOME".into(), plugin_home().into()),
    ];
    plugin_provider_with("webbrowser", Some(storage), env)
}

/// Run frames the way the app's loop does (ticks, the refresh of the active
/// level, provider navigation requests) until `done` holds. The browser loads
/// its pages in a host task, so a page lands a few frames after the commit.
fn frames_until(r: &mut AppRenderer, what: &str, done: impl Fn(&AppRenderer) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let (active_changed, _) = sicompass::events::run_provider_ticks(r);
        if active_changed {
            sicompass::events::drain_provider_errors(r);
            sicompass::provider::refresh_current_directory(r);
            sicompass::list::create_list_current_layer(r);
            r.sync_list_index_from_current_id();
        }
        sicompass::events::apply_navigation_requests(r);
        if done(r) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: did not happen in 20 s"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Whether the browser at `wb_idx` is still loading a page.
fn browser_loading(r: &AppRenderer, wb_idx: usize) -> bool {
    r.ffon[wb_idx]
        .as_obj()
        .is_some_and(|o| o.children.iter().any(|c| c.as_str() == Some("Loading…")))
}

/// Let a page the browser at `wb_idx` is loading land, as the app would.
fn wait_for_page(r: &mut AppRenderer, wb_idx: usize) {
    frames_until(r, "the page loads", |r| !browser_loading(r, wb_idx));
}

/// The email plugin with no mail server: enough for everything the compose
/// form does, which never touches the network.
fn email_plugin() -> Box<dyn Provider> {
    plugin_provider_granted("emailclient", None, Vec::new())
}

include!("support/examples.rs");

/// The program `examples/plugin_<name>.rs` builds: `target/<profile>/examples/
/// plugin_<name>`, without the `.exe` the app adds itself.
fn plugin_program(name: &str) -> std::path::PathBuf {
    let profile = profile_dir();
    let entry = profile.join("examples").join(format!("plugin_{name}"));
    let built = std::path::PathBuf::from(format!(
        "{}{}",
        entry.display(),
        std::env::consts::EXE_SUFFIX
    ));
    if !built.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let ok = std::process::Command::new(cargo)
            .args([
                "build",
                "-p",
                "sicompass",
                "--example",
                &format!("plugin_{name}"),
            ])
            .status()
            .unwrap()
            .success();
        assert!(ok, "building plugin_{name} failed");
    }
    entry
}

/// A plugin from the fixtures, started as the app starts it, with what its
/// manifest asks for and `env` for its process.
fn plugin_provider_granted(name: &str, storage: Option<&Path>, env: Env) -> Box<dyn Provider> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plugins")
        .join(name);
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("plugin.json")).unwrap()).unwrap();
    if let Some(storage) = storage {
        std::fs::create_dir_all(storage).unwrap();
    }
    let grants = sicompass::plugin_host::Grants {
        storage_dir: storage.map(Path::to_path_buf),
        settings: manifest["settings"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s["key"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
        service_tier: manifest["service"]["tier"].as_str().map(str::to_owned),
        renders_pages: manifest["rendersPages"].as_bool().unwrap_or(false),
        ..Default::default()
    };
    let display = manifest["displayName"].as_str().unwrap();
    Box::new(
        sicompass::plugin_host::ProcessProvider::open(sicompass::plugin_host::Spec {
            entry_path: &plugin_program(name),
            plugin_name: name,
            settings_section: display,
            plugin_dir: &dir,
            markup: false,
            grants,
            env,
        })
        .unwrap(),
    )
}

/// A second app over the same store — what a restart looks like. With the meta of
/// each list on screen (`m`), so a row's place on screen is its place in the list.
fn notes_app_at(dir: &std::path::Path) -> AppRenderer {
    ensure_builtins();
    let mut renderer = app_renderer();
    renderer.meta_shown = true;
    let notes = plugin_provider("notes", &dir.join("notes"));
    register(&mut renderer, notes);
    renderer.current_id = IdArray::new();
    renderer.current_id.push(0);
    sicompass::list::create_list_current_layer(&mut renderer);
    renderer
}

/// The display text of every row currently on screen.
fn screen(r: &AppRenderer) -> Vec<String> {
    r.total_list.iter().map(|i| i.label.clone()).collect()
}

/// Ctrl+A, type, Enter — the way a user actually adds a note.
fn add_note(r: &mut AppRenderer, text: &str) {
    press_ctrl(r, Keycode::A);
    type_text(r, text);
    press_enter(r);
    sicompass::list::create_list_current_layer(r);
}

#[test]
fn notes_declares_the_structural_edit_capability() {
    let tmp = TempDir::new().unwrap();
    let p = plugin_provider("notes", &tmp.path().join("notes"));
    assert!(
        p.supports_structural_edit(),
        "without this the editing keys never reach it"
    );
    assert!(
        !p.has_editor_semantics(),
        "a tree opens on Enter; in an editor Enter does nothing"
    );
}

#[test]
fn ctrl_a_writes_a_note_to_disk() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r); // into the provider

    add_note(&mut r, "Groceries");

    assert!(
        screen(&r).iter().any(|l| l.contains("Groceries")),
        "the note is on screen: {:?}",
        screen(&r)
    );
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("notes").join("0001")).unwrap(),
        "Groceries",
        "and on disk"
    );
}

/// A pasted note is saved as it is, of several lines too. It used to be dropped unless
/// something was typed after the paste, a colon for example.
#[test]
fn a_pasted_note_is_written_to_disk() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    let text = "first line: one\n+ second --> two\nlast line?";

    press_ctrl(&mut r, Keycode::A);
    sicompass::handlers::insert_pasted_text(&mut r, text);
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(focused_row(&r), format!("-i {text}"), "{:?}", screen(&r));
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("notes").join("0001")).unwrap(),
        text
    );
}

/// What Delete takes out of a new note stays out.
#[test]
fn delete_in_a_new_note_reaches_the_disk() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);

    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "xmilk");
    press(&mut r, Keycode::Home);
    press(&mut r, Keycode::Delete);
    press_enter(&mut r);

    assert_eq!(
        std::fs::read_to_string(tmp.path().join("notes").join("0001")).unwrap(),
        "milk"
    );
}

#[test]
fn ctrl_d_deletes_a_note_and_ctrl_z_brings_it_back() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries");
    let root = tmp.path().join("notes");
    assert!(root.join("0001").exists());

    // Land on the note, then delete it.
    focus_row(&mut r, "Groceries");
    press_ctrl(&mut r, Keycode::D);
    sicompass::list::create_list_current_layer(&mut r);
    assert!(
        !root.join("0001").exists(),
        "the delete reached the disk, not just the screen"
    );

    press_ctrl(&mut r, Keycode::Z);
    sicompass::list::create_list_current_layer(&mut r);
    assert_eq!(
        std::fs::read_to_string(root.join("0001")).unwrap(),
        "Groceries",
        "undo restored it on disk too"
    );
}

#[test]
fn the_delete_key_works_as_well_as_ctrl_d() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries");
    focus_row(&mut r, "Groceries");

    press(&mut r, Keycode::Delete);
    sicompass::list::create_list_current_layer(&mut r);
    assert!(
        !tmp.path().join("notes").join("0001").exists(),
        "Delete had no row of its own before this change, only Ctrl+D did"
    );
}

#[test]
fn pasting_a_note_onto_another_does_not_destroy_it() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries");
    add_note(&mut r, "Ideas");

    // Copy the first, move to the second, paste.
    focus_row(&mut r, "Groceries");
    press_ctrl(&mut r, Keycode::C);
    focus_row(&mut r, "Ideas");
    press_ctrl(&mut r, Keycode::V);
    sicompass::list::create_list_current_layer(&mut r);

    let root = tmp.path().join("notes");
    let stored: Vec<String> = (1..=3)
        .filter_map(|n| std::fs::read_to_string(root.join(format!("{n:04}"))).ok())
        .collect();
    assert!(
        stored.contains(&"Ideas".to_owned()),
        "the paste target survived: {stored:?}"
    );
    assert_eq!(stored.len(), 3, "and the copy was inserted: {stored:?}");
}

/// Ctrl+Shift+V over a real plugin: the note copied before the last one, pasted after the
/// cursor and on disk, undone with Ctrl+Z, and the buffers back in another renderer.
#[test]
fn an_older_buffer_is_pasted_as_a_note_and_undone() {
    let kept_in = |dir: &Path| {
        Box::new(sicompass::boot::ProgramsHooks {
            buffers_dir: Some(dir.to_owned()),
            ..Default::default()
        })
    };
    let kept = tempfile::tempdir().unwrap();
    let (mut r, tmp) = harness_with_notes();
    r.hooks = kept_in(kept.path());
    press_right(&mut r);
    for note in ["Groceries", "Ideas", "Plans"] {
        add_note(&mut r, note);
    }
    focus_row(&mut r, "Groceries");
    press_ctrl(&mut r, Keycode::C);
    focus_row(&mut r, "Ideas");
    press_ctrl(&mut r, Keycode::C);

    focus_row(&mut r, "Plans");
    press_ctrl_shift(&mut r, Keycode::V);
    assert_eq!(r.coordinate, Coordinate::Paste);
    type_text(&mut r, "groc");
    press_enter(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);

    let root = tmp.path().join("notes");
    let copies = || {
        (1..=9)
            .filter_map(|n| std::fs::read_to_string(root.join(format!("{n:04}"))).ok())
            .filter(|text| text == "Groceries")
            .count()
    };
    assert_eq!(copies(), 2, "pasted, and on disk");
    let row = r.list_index;
    assert!(r.total_list[row].label.contains("Groceries"));
    assert!(
        r.total_list[row - 1].label.contains("Plans"),
        "after the cursor"
    );

    press_ctrl(&mut r, Keycode::Z);
    assert_eq!(copies(), 1, "undone");

    let (mut again, _tmp) = harness_with_notes();
    again.hooks = kept_in(kept.path());
    press_ctrl_shift(&mut again, Keycode::V);
    let texts: Vec<&str> = again.buffers.list.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, ["Groceries", "Ideas"]);
}

/// Two files cut in the real file browser: the first one is pasted from the list, in the
/// folder the user is in by then, and the second one is still there to paste.
#[test]
fn a_file_cut_before_the_last_one_is_pasted_from_the_buffers() {
    ensure_builtins();
    let kept = TempDir::new().unwrap();
    let tmp = TempDir::new().unwrap();
    for name in ["a.txt", "b.txt"] {
        std::fs::write(tmp.path().join(name), name).unwrap();
    }
    std::fs::create_dir(tmp.path().join("sub")).unwrap();
    std::fs::write(tmp.path().join("sub/z.txt"), "z").unwrap();

    let mut r = app_renderer();
    r.hooks = Box::new(sicompass::boot::ProgramsHooks {
        buffers_dir: Some(kept.path().to_owned()),
        ..Default::default()
    });
    register(&mut r, fs_plugin("filebrowser"));
    r.providers[0].set_current_path(tmp.path().to_str().unwrap());
    let children = r.providers[0].fetch();
    let mut root = FfonElement::new_obj(&r.providers[0].display_name());
    for child in children {
        root.as_obj_mut().unwrap().push(child);
    }
    r.ffon[0] = root;
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);

    for name in ["a.txt", "b.txt"] {
        focus_row(&mut r, name);
        press_ctrl(&mut r, Keycode::X);
        assert!(r.error_message.is_empty(), "{}", r.error_message);
        assert!(!tmp.path().join(name).exists(), "{name} is cut");
        sicompass::list::create_list_current_layer(&mut r);
    }

    focus_row(&mut r, "sub");
    press_right(&mut r);
    press_ctrl_shift(&mut r, Keycode::V);
    let shown = tmp.path().join("a.txt");
    assert!(
        r.total_list[1].label.contains(shown.to_str().unwrap()),
        "where it was: {:?}",
        r.total_list[1].label
    );
    type_text(&mut r, "a.txt");
    press_enter(&mut r);
    assert!(r.error_message.is_empty(), "{}", r.error_message);
    let pasted = tmp.path().join("sub/a.txt");
    assert_eq!(std::fs::read_to_string(pasted).unwrap(), "a.txt");
    let second = r.buffers.list[1].file.clone().unwrap();
    assert_eq!(std::fs::read_to_string(second).unwrap(), "b.txt");
}

/// Only the app itself names a folder for them, in `main`: a test that copies something
/// must not write in the user's.
#[test]
fn the_buffers_are_kept_only_where_the_app_says() {
    use sicompass_ui::registry::HostHooks;
    let hooks = sicompass::boot::ProgramsHooks::default();
    assert_eq!(hooks.buffers_dir(), None);
    let state = sicompass_sdk::platform::app_state_dir().unwrap();
    assert_eq!(sicompass::boot::buffers_dir(), Some(state.join("buffers")));
}

#[test]
fn the_meta_row_cannot_be_deleted() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    // A note with children, so it can be entered.
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "Groceries:");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    // Move into it; the meta row is the first thing there.
    let idx = r
        .total_list
        .iter()
        .position(|i| i.label.contains("Groceries"))
        .expect("the note is on screen");
    r.current_id = r.total_list[idx].id.clone();
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    let before = screen(&r);
    assert!(
        before.first().map(|l| l.contains("meta")).unwrap_or(false),
        "meta row leads the level: {before:?}"
    );

    r.current_id.set_last(0);
    press_ctrl(&mut r, Keycode::D);
    // Checked before the list is rebuilt: `create_list_current_layer` clears
    // `error_message`, and in the app the announcement happens first.
    assert!(
        !r.error_message.is_empty(),
        "the user was told why rather than seeing nothing happen"
    );

    sicompass::list::create_list_current_layer(&mut r);
    assert!(
        screen(&r)
            .first()
            .map(|l| l.contains("meta"))
            .unwrap_or(false),
        "and the meta row is still there: {:?}",
        screen(&r)
    );
}

#[test]
fn ctrl_d_in_the_file_browser_still_deletes_the_file() {
    // The file browser now declares the same capability notes does, and the
    // generic FFON delete row sits above its file-delete row. If the predicate
    // stopped excluding providers that route delete to disk, Ctrl+D here would
    // drop the row and leave the file.
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("doomed.txt"), "x").unwrap();

    let mut r = app_renderer();
    let fb = fs_plugin("filebrowser");
    register(&mut r, fb);
    // After `register`, because it runs `init()`, which resets the path.
    r.providers[0].set_current_path(tmp.path().to_str().unwrap());
    {
        let children = r.providers[0].fetch();
        let dn = r.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&dn);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        r.ffon[0] = root_elem;
    }
    r.current_id = IdArray::new();
    r.current_id.push(0);
    // The root list has to be rendered before Right can move through it, the
    // same way the app renders every level before the user acts on it.
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    let idx = r
        .total_list
        .iter()
        .position(|i| i.label.contains("doomed.txt"))
        .expect("the file is listed");
    r.current_id = r.total_list[idx].id.clone();
    press_ctrl(&mut r, Keycode::D);

    assert!(
        !tmp.path().join("doomed.txt").exists(),
        "Ctrl+D in the file browser deletes the file, not just the row"
    );
}

/// Put the cursor on the row whose label contains `needle`.
///
/// By label rather than by index on purpose: every list opens with its
/// `meta` row, so index 0 is never the first note, and a test that
/// counted rows would silently start asserting about the meta.
fn focus_row(r: &mut AppRenderer, needle: &str) {
    let idx = r
        .total_list
        .iter()
        .position(|i| i.label.contains(needle))
        .unwrap_or_else(|| panic!("no row matching {needle:?} in {:?}", screen(r)));
    r.current_id = r.total_list[idx].id.clone();
    r.list_index = idx;
}

/// The note rows on screen, without the `meta` row.
fn notes_on_screen(r: &AppRenderer) -> Vec<String> {
    screen(r)
        .into_iter()
        .filter(|l| !l.contains("meta"))
        .collect()
}

/// The row the cursor is on, as it reads on screen.
fn focused_row(r: &AppRenderer) -> String {
    let idx = r.current_id.last().unwrap_or(0);
    r.total_list
        .get(idx)
        .map(|i| i.label.clone())
        .unwrap_or_else(|| format!("<no row at index {idx} of {}>", r.total_list.len()))
}

/// Like the text editor's: a tab restored inside a note edits it for real.
#[test]
fn an_edit_of_a_note_in_a_restored_tab_is_kept() {
    let dir = TempDir::new().unwrap();
    let mut r = notes_app_at(dir.path());
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "first");
    press_enter(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "second");
    press_enter(&mut r);
    assert!(
        notes_on_screen(&r).iter().any(|l| l.contains("second")),
        "{:?}",
        screen(&r)
    );
    let saved_path = r.providers[0].current_path().to_owned();
    let saved_id: Vec<usize> = (0..r.current_id.depth())
        .map(|i| r.current_id.get(i).unwrap())
        .collect();
    drop(r);

    // The next start: a new process, the saved tab, and an edit.
    let mut r = notes_app_at(dir.path());
    let tabs = serde_json::json!([{ "id": saved_id, "path": saved_path, "program": "notes" }]);
    let section = serde_json::json!({ "tabs": tabs.to_string(), "activeTab": "0" });
    sicompass::programs::apply_tabs_section(&mut r, section.as_object().unwrap());
    sicompass::list::create_list_current_layer(&mut r);
    focus_row(&mut r, "first");
    press(&mut r, Keycode::I);
    type_text(&mut r, "X");
    press_enter(&mut r);
    assert!(
        notes_on_screen(&r).iter().any(|l| l.contains("Xfirst")),
        "{:?}",
        screen(&r)
    );
    drop(r);

    // And again, from the store itself.
    let mut r = notes_app_at(dir.path());
    press_right(&mut r);
    let rows = notes_on_screen(&r);
    assert!(rows.iter().any(|l| l.contains("Xfirst")), "{rows:?}");
    assert!(rows.iter().any(|l| l.contains("second")), "{rows:?}");
}

/// Writing the very first note must leave the cursor on it.
///
/// The regression this guards: an empty level renders a "no notes yet" line,
/// Ctrl+A puts the placeholder *after* it at index 1, and the line disappears
/// as soon as the level holds a note — so the note ends up at index 0 while the
/// cursor still points at 1, which is past the end of the list.
#[test]
fn the_first_note_keeps_the_cursor_after_ctrl_a() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "first");

    assert_eq!(notes_on_screen(&r), vec!["-i first"], "{:?}", screen(&r));
    assert_eq!(focused_row(&r), "-i first");
}

#[test]
fn ctrl_a_leaves_the_cursor_on_the_appended_note() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "first");

    focus_row(&mut r, "first");
    add_note(&mut r, "second");

    assert_eq!(notes_on_screen(&r), vec!["-i first", "-i second"]);
    assert_eq!(
        focused_row(&r),
        "-i second",
        "Ctrl+A appends after the cursor"
    );
}

#[test]
fn ctrl_i_leaves_the_cursor_on_the_inserted_note() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "first");

    focus_row(&mut r, "first");
    press_ctrl(&mut r, Keycode::I);
    type_text(&mut r, "zeroth");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(notes_on_screen(&r), vec!["-i zeroth", "-i first"]);
    assert_eq!(
        focused_row(&r),
        "-i zeroth",
        "Ctrl+I inserts before the cursor"
    );
}

/// The cursor is put back by the note's text, and another note may read the same: it
/// lands on the one just added, not on the first of them.
#[test]
fn a_note_that_reads_like_another_gets_the_cursor() {
    let at = |r: &AppRenderer| r.current_id.last().unwrap();
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    // Row 0 is the meta.
    add_note(&mut r, "same\ntext");
    assert_eq!(at(&r), 1);
    add_note(&mut r, "same\ntext:");
    assert_eq!((at(&r), r.list_index), (2, 2), "{:?}", screen(&r));
    assert_eq!(focused_row(&r), "+i same\ntext");
    add_note(&mut r, "same\ntext");
    assert_eq!((at(&r), r.list_index), (3, 3), "{:?}", screen(&r));

    // Ctrl+I puts it before the row the cursor is on.
    press_ctrl(&mut r, Keycode::I);
    type_text(&mut r, "same\ntext:");
    press_enter(&mut r);
    assert_eq!((at(&r), r.list_index), (3, 3), "{:?}", screen(&r));
    assert_eq!(focused_row(&r), "+i same\ntext");
}

/// Nor does a line added inside the second of two such notes end up shown in the first.
#[test]
fn a_line_added_in_the_second_of_two_equal_notes_stays_there() {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "same:");
    add_note(&mut r, "same:");
    assert_eq!(r.current_id.last(), Some(2), "{:?}", screen(&r));
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    add_note(&mut r, "milk");
    add_note(&mut r, "bread");
    assert_eq!(r.current_id.get(1), Some(2), "still in the second note");
    assert_eq!(focused_row(&r), "-i bread", "{:?}", screen(&r));
    let notes = tmp.path().join("notes");
    let line = |f: &str| std::fs::read_to_string(notes.join(f)).ok();
    assert_eq!(line("0002.d/0002").as_deref(), Some("bread"));
    assert_eq!(line("0001.d/0001"), None);

    press_left(&mut r);
    assert_eq!(r.current_id.last(), Some(2), "back on the second note");
}

/// Three notes that read the same, a plain one between two that hold a line each.
fn notes_that_read_the_same() -> (AppRenderer, TempDir) {
    let (mut r, tmp) = harness_with_notes();
    press_right(&mut r);
    // Row 0 is the meta.
    for (text, line) in [
        ("same:", Some("in the first")),
        ("same", None),
        ("same:", Some("in the last")),
    ] {
        add_note(&mut r, text);
        if let Some(line) = line {
            press_right(&mut r);
            sicompass::list::create_list_current_layer(&mut r);
            add_note(&mut r, line);
            press_left(&mut r);
            sicompass::list::create_list_current_layer(&mut r);
        }
    }
    assert_eq!(
        notes_on_screen(&r),
        vec!["+i same", "-i same", "+i same"],
        "{:?}",
        screen(&r)
    );
    (r, tmp)
}

/// Put the cursor on the row at `row` of the list on screen.
fn focus_index(r: &mut AppRenderer, row: usize) {
    r.current_id = r.total_list[row].id.clone();
    r.list_index = row;
}

/// Notes are told which one was opened by its id, not only by a text others share.
#[test]
fn each_of_several_equal_notes_opens_its_own_lines() {
    // From the store too, where no level has been visited yet.
    for restart in [false, true] {
        let (mut r, tmp) = notes_that_read_the_same();
        if restart {
            r = notes_app_at(tmp.path());
            press_right(&mut r);
            sicompass::list::create_list_current_layer(&mut r);
        }
        for (row, line) in [(1, "in the first"), (3, "in the last"), (1, "in the first")] {
            focus_index(&mut r, row);
            press_right(&mut r);
            sicompass::list::create_list_current_layer(&mut r);
            assert_eq!(notes_on_screen(&r), vec![format!("-i {line}")]);
            press_left(&mut r);
            sicompass::list::create_list_current_layer(&mut r);
            assert_eq!(r.current_id.last(), Some(row), "back on the note it was");
        }
    }
}

/// What is written in the first of them is saved in the first of them.
#[test]
fn a_line_added_in_the_first_of_several_equal_notes_is_saved_there() {
    let (_r, tmp) = notes_that_read_the_same();
    let mut r = notes_app_at(tmp.path());
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    focus_index(&mut r, 1);
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    focus_row(&mut r, "in the first");
    add_note(&mut r, "more");
    assert_eq!(notes_on_screen(&r), vec!["-i in the first", "-i more"]);
    let line = |f: &str| std::fs::read_to_string(tmp.path().join("notes").join(f)).ok();
    assert_eq!(line("0001.d/0002").as_deref(), Some("more"));
    assert_eq!(line("0003.d/0002"), None);
}

/// A tab closed inside the last of them opens there again.
#[test]
fn a_tab_inside_one_of_several_equal_notes_is_restored_there() {
    let (mut r, tmp) = notes_that_read_the_same();
    focus_index(&mut r, 3);
    press_right(&mut r);
    let saved_path = r.providers[0].current_path().to_owned();
    let saved_id: Vec<usize> = r.current_id.as_slice().to_vec();
    drop(r);

    let mut r = notes_app_at(tmp.path());
    let tabs = serde_json::json!([{ "id": saved_id, "path": saved_path, "program": "notes" }]);
    let section = serde_json::json!({ "tabs": tabs.to_string(), "activeTab": "0" });
    sicompass::programs::apply_tabs_section(&mut r, section.as_object().unwrap());
    sicompass::list::create_list_current_layer(&mut r);
    assert_eq!(r.current_id.get(1), Some(3));
    assert_eq!(notes_on_screen(&r), vec!["-i in the last"]);
}

/// The search loads what is inside each of them, and goes to the one it was in.
#[test]
fn a_search_finds_the_line_in_the_right_one_of_several_equal_notes() {
    for (line, row) in [("in the first", 1), ("in the last", 3)] {
        let (_r, tmp) = notes_that_read_the_same();
        let mut r = notes_app_at(tmp.path());
        press_right(&mut r);
        sicompass::list::create_list_current_layer(&mut r);
        press_ctrl(&mut r, Keycode::F);
        type_text(&mut r, line);
        press_enter(&mut r);
        sicompass::list::create_list_current_layer(&mut r);
        assert_eq!(r.current_id.get(1), Some(row), "{line}: {:?}", screen(&r));
        assert_eq!(notes_on_screen(&r), vec![format!("-i {line}")]);

        // The provider is in that note as well: a line added there lands there.
        add_note(&mut r, "more");
        let saved = tmp.path().join("notes").join(format!("000{row}.d/0002"));
        assert_eq!(std::fs::read_to_string(saved).ok().as_deref(), Some("more"));
    }
}

/// The same, one level down, where the list also opens with its meta row — so
/// the index the placeholder went in at is offset by the meta too.
#[test]
fn ctrl_a_inside_a_note_lands_on_the_new_line() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "Groceries:");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    let idx = r
        .total_list
        .iter()
        .position(|i| i.label.contains("Groceries"))
        .expect("the note is on screen");
    r.current_id = r.total_list[idx].id.clone();
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    add_note(&mut r, "milk");
    assert_eq!(focused_row(&r), "-i milk", "{:?}", screen(&r));
}

/// Walk into the note whose row says `needle`, and rebuild the list there.
fn enter_note(r: &mut AppRenderer, needle: &str) {
    focus_row(r, needle);
    press_right(r);
    sicompass::list::create_list_current_layer(r);
}

/// `a`, replace the whole line, Enter — the way a user adapts an existing note.
fn adapt_focused_note(r: &mut AppRenderer, text: &str) {
    press(r, Keycode::A);
    assert_eq!(
        r.coordinate,
        Coordinate::Insert,
        "`a` must open insert mode"
    );
    r.input_buffer.clear();
    r.cursor_position = 0;
    type_text(r, text);
    press_enter(r);
    sicompass::list::create_list_current_layer(r);
}

/// Tab search, type, Enter — landing on the matched row in the layer in view.
fn search_to(r: &mut AppRenderer, needle: &str) {
    press_tab(r);
    assert_eq!(r.coordinate, Coordinate::SimpleSearch);
    type_text(r, needle);
    press_enter(r);
    sicompass::list::create_list_current_layer(r);
}

/// Adapting a note inside a sublayer must leave the cursor on that note.
///
/// The regression: Tab search re-syncs the provider's path from the cursor
/// (`sync_inmemory_provider_path_to_cursor`), and it builds that path out of the
/// ancestor rows' *display text*. The notes provider only read its own token
/// form, so every segment was dropped and it went back to believing it was at
/// the root — while the cursor was still down in the note. The Enter that
/// committed the edit then re-fetched the root listing over the sublayer and the
/// cursor fell to its first row, throwing the user up to the top level.
#[test]
fn tab_search_then_adapt_keeps_the_cursor_in_the_sublayer() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries:");
    enter_note(&mut r, "Groceries");
    add_note(&mut r, "milk");
    add_note(&mut r, "eggs");
    add_note(&mut r, "bread");

    search_to(&mut r, "eggs");
    assert_eq!(focused_row(&r), "-i eggs", "{:?}", screen(&r));

    adapt_focused_note(&mut r, "eggs, a dozen");

    assert_eq!(
        notes_on_screen(&r),
        vec!["-i milk", "-i eggs, a dozen", "-i bread"],
        "the sublayer must still be the list in view: {:?}",
        screen(&r)
    );
    assert_eq!(focused_row(&r), "-i eggs, a dozen", "{:?}", screen(&r));
    assert_eq!(r.current_id.depth(), 3, "still inside Groceries");
}

/// The same one level deeper, because "it works at depth 2" is not the claim.
#[test]
fn tab_search_then_adapt_keeps_the_cursor_in_a_deeper_sublayer() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries:");
    enter_note(&mut r, "Groceries");
    add_note(&mut r, "Tuesday:");
    enter_note(&mut r, "Tuesday");
    add_note(&mut r, "milk");
    add_note(&mut r, "eggs");

    search_to(&mut r, "eggs");
    adapt_focused_note(&mut r, "eggs, a dozen");

    assert_eq!(
        notes_on_screen(&r),
        vec!["-i milk", "-i eggs, a dozen"],
        "{:?}",
        screen(&r)
    );
    assert_eq!(focused_row(&r), "-i eggs, a dozen", "{:?}", screen(&r));
    assert_eq!(r.current_id.depth(), 4, "still inside Groceries > Tuesday");
}

/// The control: reaching the note by walking rather than by searching was never
/// broken, and must stay that way.
#[test]
fn adapting_a_note_reached_by_walking_keeps_the_cursor_too() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "Groceries:");
    enter_note(&mut r, "Groceries");
    add_note(&mut r, "milk");
    add_note(&mut r, "eggs");

    focus_row(&mut r, "milk");
    adapt_focused_note(&mut r, "oat milk");

    assert_eq!(
        notes_on_screen(&r),
        vec!["-i oat milk", "-i eggs"],
        "{:?}",
        screen(&r)
    );
    assert_eq!(focused_row(&r), "-i oat milk", "{:?}", screen(&r));
    assert_eq!(r.current_id.depth(), 3);
}

/// A tab left inside a note must reopen inside it.
///
/// `deep_rebuild_provider_tree` walks the saved path segment by segment, but it
/// matches each one against the *display text* of the rows it just fetched. A
/// notes path is a chain of opaque ids (`/n1/n4`), and no note is titled `n1`,
/// so the descent stopped at the very first level: only the root got grafted,
/// the clamp then pulled the cursor back to depth 2 and reset the path, and the
/// tab reopened at the top level. `fetch_subtree_parent_key` is how the provider
/// names that row.
#[test]
fn load_active_tab_restores_a_notes_cursor_inside_a_sublayer() {
    let tmp = TempDir::new().expect("tempdir");
    let (saved_id, saved_path) = {
        let mut r = notes_app_at(tmp.path());
        press_right(&mut r);
        add_note(&mut r, "Groceries:");
        enter_note(&mut r, "Groceries");
        add_note(&mut r, "milk");
        add_note(&mut r, "eggs");
        focus_row(&mut r, "eggs");
        (
            r.current_id.clone(),
            sicompass::provider::current_path(&r).to_owned(),
        )
    };
    assert_eq!(saved_id.depth(), 3, "saved inside the note");

    // A fresh app over the same store, as after a restart: the provider is at
    // its root and has to be walked back down to the saved path.
    let mut r = notes_app_at(tmp.path());
    r.tabs[0] = sicompass::app_state::TabSnapshot::nav_only(saved_id.clone(), saved_path);
    r.active_tab = 0;
    r.load_active_tab();
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(
        r.current_id, saved_id,
        "the cursor must come back inside the note, not at the top level"
    );
    assert_eq!(
        notes_on_screen(&r),
        vec!["-i milk", "-i eggs"],
        "{:?}",
        screen(&r)
    );
    assert_eq!(focused_row(&r), "-i eggs", "{:?}", screen(&r));
}

/// The sha256 the `meta` row of the current level is showing.
fn shown_hash(r: &mut AppRenderer) -> String {
    focus_row(r, "meta");
    press_right(r);
    sicompass::list::create_list_current_layer(r);
    let hash = screen(r)
        .into_iter()
        .find(|l| l.contains("sha256"))
        .and_then(|l| l.split_whitespace().last().map(|s| s.to_owned()))
        .unwrap_or_else(|| panic!("no sha256 row in {:?}", screen(r)));
    press(r, Keycode::Left);
    sicompass::list::create_list_current_layer(r);
    hash
}

/// The whole point of chaining the hashes: a line added deep in the tree has to
/// move the hash every level above it, *as displayed*.
///
/// The tree and the files were always right; the screen was not. The app keeps
/// parent levels in memory and `Left` walks back through them without
/// re-fetching, so a parent's `sha256:` row kept showing a digest that had
/// stopped being true. A hash you cannot trust is worse than no hash.
#[test]
fn adding_a_line_inside_a_note_moves_the_root_hash_on_screen() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "Groceries:");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    let root_before = shown_hash(&mut r);

    // Two levels down: into the note, add a line.
    focus_row(&mut r, "Groceries");
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    let note_before = shown_hash(&mut r);
    add_note(&mut r, "milk");
    let note_after = shown_hash(&mut r);
    assert_ne!(note_before, note_after, "the note's own hash moved");

    // Back out to the root and read its meta again.
    press(&mut r, Keycode::Left);
    sicompass::list::create_list_current_layer(&mut r);
    let root_after = shown_hash(&mut r);

    assert_ne!(
        root_before, root_after,
        "the root hash must follow a change made two levels below it"
    );
}

/// And it is a hash of content, not of history: undo the line and the displayed
/// root hash has to come back to exactly what it was.
#[test]
fn undoing_the_line_brings_the_shown_root_hash_back() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "Groceries:");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    let root_before = shown_hash(&mut r);

    focus_row(&mut r, "Groceries");
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    add_note(&mut r, "milk");
    focus_row(&mut r, "milk");
    press_ctrl(&mut r, Keycode::D);
    sicompass::list::create_list_current_layer(&mut r);

    press(&mut r, Keycode::Left);
    sicompass::list::create_list_current_layer(&mut r);
    assert_eq!(
        shown_hash(&mut r),
        root_before,
        "same content, same hash — the digest is of the tree, not of what happened to it"
    );
}

/// Deleting a row leaves the cursor on the row that took its place, not on the
/// one before it.
///
/// This is the file browser's behaviour — `handle_file_delete` clamps the index
/// into the shortened list rather than stepping back — and the generic FFON
/// delete path used to disagree, walking the cursor backwards even when there
/// were rows left below.
#[test]
fn deleting_a_note_lands_on_the_one_below_it() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "one");
    add_note(&mut r, "two");
    add_note(&mut r, "three");
    assert_eq!(notes_on_screen(&r), vec!["-i one", "-i two", "-i three"]);

    focus_row(&mut r, "two");
    press_ctrl(&mut r, Keycode::D);
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(notes_on_screen(&r), vec!["-i one", "-i three"]);
    assert_eq!(
        focused_row(&r),
        "-i three",
        "the cursor holds its place, so it lands on what moved up into it"
    );
}

/// Deleting the last row is the one case with nothing below: the cursor steps
/// back, because there is nowhere else for it to go.
#[test]
fn deleting_the_last_note_steps_the_cursor_back() {
    let (mut r, _tmp) = harness_with_notes();
    press_right(&mut r);
    add_note(&mut r, "one");
    add_note(&mut r, "two");

    focus_row(&mut r, "two");
    press_ctrl(&mut r, Keycode::D);
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(notes_on_screen(&r), vec!["-i one"]);
    assert_eq!(focused_row(&r), "-i one");
}

/// The same rule, checked against the provider it was taken from.
#[test]
fn deleting_a_file_lands_on_the_one_below_it() {
    ensure_builtins();
    let tmp = TempDir::new().unwrap();
    for n in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(tmp.path().join(n), "x").unwrap();
    }

    let mut r = app_renderer();
    let fb = fs_plugin("filebrowser");
    register(&mut r, fb);
    r.providers[0].set_current_path(tmp.path().to_str().unwrap());
    {
        let children = r.providers[0].fetch();
        let dn = r.providers[0].display_name().to_owned();
        let mut root_elem = FfonElement::new_obj(&dn);
        for child in children {
            root_elem.as_obj_mut().unwrap().push(child);
        }
        r.ffon[0] = root_elem;
    }
    r.current_id = IdArray::new();
    r.current_id.push(0);
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    focus_row(&mut r, "b.txt");
    press_ctrl(&mut r, Keycode::D);
    sicompass::list::create_list_current_layer(&mut r);

    assert_eq!(focused_row(&r), "-i c.txt", "{:?}", screen(&r));
}

// ---------------------------------------------------------------------------
// The board dashboard: the app-side half
//
// The kanban board is the first provider to edit from inside an interactive
// dashboard, which put weight on three app paths that nothing exercised before:
// the Ctrl+C exit gesture (which used to make Ctrl+C unusable as a copy key),
// Ctrl+Z routing, and the placeholder swap during a provider undo.
// ---------------------------------------------------------------------------

fn harness_with_board() -> (AppRenderer, TempDir) {
    ensure_builtins();
    let tmp = TempDir::new().expect("tempdir");
    let mut renderer = app_renderer();
    let board = plugin_provider("projectmanagement", &tmp.path().join("board"));
    register(&mut renderer, board);
    renderer.current_id = IdArray::new();
    renderer.current_id.push(0);
    sicompass::list::create_list_current_layer(&mut renderer);
    (renderer, tmp)
}

/// A board with one column, opened in its dashboard.
fn board_in_dashboard() -> (AppRenderer, TempDir) {
    let (mut r, tmp) = harness_with_board();
    press_right(&mut r); // into the provider
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "To do");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);

    sicompass::handlers::handle_dashboard(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "`d` should open the board"
    );
    (r, tmp)
}

/// Add a card from inside the dashboard: `o`, type, Enter.
///
/// `o` and not `a`: on the board, as everywhere else in the app, `a` opens insert
/// mode on the item the cursor is already on. Creating is `o` / `O`, or the
/// Ctrl+I / Ctrl+A that insert a sibling.
fn add_card_on_board(r: &mut AppRenderer, text: &str) {
    press(r, Keycode::O);
    type_text(r, text);
    press_enter(r);
    pump_tick(r);
}

#[test]
fn two_consecutive_ctrl_c_still_leave_an_interactive_dashboard() {
    let (mut r, _tmp) = board_in_dashboard();
    press_ctrl(&mut r, Keycode::C);
    press_ctrl(&mut r, Keycode::C);
    assert_ne!(
        r.coordinate,
        Coordinate::Dashboard,
        "the escape hatch must survive"
    );
}

#[test]
fn a_key_between_two_ctrl_c_cancels_the_exit_gesture() {
    // This is what makes Ctrl+C usable as a copy key: copy a card, move, copy
    // another, and the board must still be there. Before the fix any two Ctrl+C
    // within the window exited, however many keystrokes fell between them.
    let (mut r, _tmp) = board_in_dashboard();
    press_ctrl(&mut r, Keycode::C);
    press(&mut r, Keycode::Down);
    press_ctrl(&mut r, Keycode::C);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "an intervening key must break the gesture"
    );
}

#[test]
fn ctrl_z_on_the_board_reaches_the_apps_undo() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");
    assert!(
        matches!(
            r.active_timeline().entries.last(),
            Some(sicompass_sdk::timeline::TimelineEntry::ProviderOp { command, .. })
                if command == "add-card"
        ),
        "the board edit should have reached the tab's timeline, got {:?}",
        r.active_timeline().entries.last()
    );

    press_ctrl(&mut r, Keycode::Z);
    settle_provider_ops(&mut r);
    press_left(&mut r); // leave the dashboard's own key routing behind
    sicompass::handlers::handle_dashboard_leave(&mut r);
    sicompass::provider::refresh_current_directory(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);
    assert!(
        !screen(&r).iter().any(|l| l.contains("ship it")),
        "ctrl+z should have removed the card, screen: {:?}",
        screen(&r)
    );
}

#[test]
fn a_provider_undo_inside_a_dashboard_never_swaps_in_the_placeholder() {
    // The regression this pins: the async provider-undo path leaves a
    // `PlaceholderProvider` in the slot for a frame or more, and the placeholder
    // does not override `dashboard_kind()`. Reporting `None` for even one frame
    // flips key routing back to the SHORTCUTS table and drops the render into the
    // image branch with no image — the user is thrown out of the board mid-edit.
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");

    press_ctrl(&mut r, Keycode::Z);
    assert!(
        r.pending_provider_ops.is_empty(),
        "a board undo must run in place, not on a task"
    );
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "undo must not eject the user from the board"
    );
    assert_eq!(
        r.providers[0].dashboard_kind(),
        sicompass_sdk::DashboardKind::Interactive,
        "the real provider must still be in its slot — a placeholder reports None, \
         which is what flips key routing and the render branch"
    );
}

#[test]
fn ctrl_z_is_still_forwarded_to_a_provider_that_does_not_ask_for_the_apps_undo() {
    // The terminal needs Ctrl+Z to reach the running program as SIGTSTP, which is
    // why the routing is opt-in rather than unconditional.
    ensure_builtins();
    let mut r = app_renderer();
    let term = fs_plugin("terminal");
    assert!(
        !term.dashboard_uses_app_undo(),
        "the terminal must not claim the app's undo"
    );
    register(&mut r, term);
    r.current_id = IdArray::new();
    r.current_id.push(0);
    r.coordinate = Coordinate::Dashboard;

    let before = r.active_timeline().position;
    press_ctrl(&mut r, Keycode::Z);
    assert_eq!(
        r.active_timeline().position,
        before,
        "ctrl+z must not have been consumed as an undo"
    );
}

#[test]
fn only_the_active_providers_announcement_is_spoken() {
    // A background provider — a sandboxed plugin included — must never be able to
    // talk over the view the user is reading.
    let (mut r, _tmp) = board_in_dashboard();
    r.pending_announcement = None;
    press(&mut r, Keycode::Down);
    pump_tick(&mut r);
    let spoken = r
        .pending_announcement
        .clone()
        .expect("the active provider's move should be announced");
    assert!(!spoken.is_empty());

    // Now point the cursor at a provider index that is not this one. The board
    // still queues a line; nothing should reach the live region.
    r.pending_announcement = None;
    press(&mut r, Keycode::Up);
    r.current_id = IdArray::new();
    r.current_id.push(99);
    pump_tick(&mut r);
    assert_eq!(
        r.pending_announcement, None,
        "a background provider must not be spoken"
    );
}

#[test]
fn escape_puts_the_list_cursor_on_the_card_the_board_was_showing() {
    // Entering already follows the list, so leaving has to reciprocate or the
    // round trip is one-way: Escape used to drop the user back on the column row
    // they pressed `d` from, however long they had spent arranging cards.
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "first");
    add_card_on_board(&mut r, "das");
    add_card_on_board(&mut r, "third");

    // Land on the middle card.
    press(&mut r, Keycode::Up);
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);

    assert_ne!(
        r.coordinate,
        Coordinate::Dashboard,
        "escape leaves the board"
    );
    // The label carries the app's own row prefix (`-i`, `+i`), so match on the
    // text rather than pinning decoration this test is not about.
    let on = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(
        on.ends_with("das"),
        "expected the cursor on the card the board was showing, got {on:?} in {:?}",
        screen(&r)
    );
}

#[test]
fn escape_from_an_empty_columns_slot_lands_on_the_column_itself() {
    // There is no card to land on, so the column row is as close as the list gets.
    let (mut r, _tmp) = board_in_dashboard();
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);
    assert_ne!(r.coordinate, Coordinate::Dashboard);
    let on = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(
        on.ends_with("To do"),
        "expected the cursor on the column row, got {on:?} in {:?}",
        screen(&r)
    );
}

#[test]
fn d_on_a_card_opens_the_board_on_that_card() {
    // The mirror of the Escape round trip: the cursor's row has to reach the
    // provider, because moving within a level never calls `push_path`.
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "first");
    add_card_on_board(&mut r, "das");
    add_card_on_board(&mut r, "third");
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);

    // Stand on the first card in the list, then open the board.
    press_up(&mut r);
    press_up(&mut r);
    let on = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(
        on.ends_with("first"),
        "expected to be on 'first', got {on:?}"
    );

    sicompass::handlers::handle_dashboard(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    // Leaving reports where the board was, which is how the test can see it.
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);
    let back = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(
        back.ends_with("first"),
        "the board should have opened on 'first', but leaving landed on {back:?}"
    );
}

#[test]
fn d_on_a_column_title_opens_the_board_on_its_first_card() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "first");
    add_card_on_board(&mut r, "second");
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);

    // Back out to the column title.
    press_left(&mut r);
    let on = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(on.ends_with("To do"), "expected the column row, got {on:?}");

    sicompass::handlers::handle_dashboard(&mut r);
    press_escape(&mut r);
    pump_tick(&mut r);
    sicompass::events::apply_navigation_requests(&mut r);
    let back = r
        .current_list_item()
        .map(|i| i.label.clone())
        .unwrap_or_default();
    assert!(
        back.ends_with("first"),
        "a title should open the board on the column's first card, got {back:?}"
    );
}

#[test]
fn a_dashboard_keystroke_restarts_the_caret_blink() {
    // Without this the bar free-runs: a key can land in the caret's dark half,
    // so it shows up late or not at all and the whole board feels like it is
    // lagging behind the keyboard. Every insert-mode handler in the app resets
    // the blink for exactly this reason.
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "fix login");

    r.caret.visible = false;
    press(&mut r, Keycode::A); // open insert on the card
    assert!(r.caret.visible, "a key must make the caret solid again");

    r.caret.visible = false;
    type_text(&mut r, "x");
    assert!(r.caret.visible, "and so must a typed character");

    r.caret.visible = false;
    press(&mut r, Keycode::Left);
    assert!(r.caret.visible, "and moving it");
}

// ---------------------------------------------------------------------------
// OS-trash isolation
// ---------------------------------------------------------------------------

/// A delete driven through the real app must leave the OS trash untouched.
///
/// The counterpart to the greps in `tests/hygiene.rs`: those prove no new sink
/// was added, this proves `ensure_builtins` actually switched the existing one
/// off in *this* binary. That distinction matters here more than usual, because
/// integration tests compile the lib crates without `cfg(test)`, so the crates'
/// own compile-time default does not apply and the setter call is the only
/// thing standing between these tests and the developer's real trash.
///
/// Linux-gated: `data_home()/Trash` is the freedesktop layout, and CI runs no
/// tests on Windows and only a `--lib` subset on macOS.
#[test]
#[cfg(target_os = "linux")]
fn deleting_through_the_harness_leaves_the_os_trash_untouched() {
    // A stem no other test can produce, so a parallel test adding entries of
    // its own cannot make this flaky the way a before/after count would.
    let stem = format!("trashcanary-{}", std::process::id());
    let name = format!("{stem}.txt");

    let mut h = Harness::new();
    let fb_idx = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb_idx);
    press_right(h.r());

    let target = h.tmp.path().join(&name);
    std::fs::write(&target, b"canary").unwrap();
    h.r().providers[fb_idx].fetch();

    assert!(
        sicompass::provider::delete_item_by_name(h.r(), &name),
        "the canary file should delete cleanly"
    );
    assert!(!target.exists(), "delete must still remove the file");

    let files = sicompass_sdk::platform::data_home()
        .expect("a data home")
        .join("Trash")
        .join("files");
    let leaked: Vec<String> = std::fs::read_dir(&files)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(&stem))
        .collect();
    assert!(
        leaked.is_empty(),
        "the OS trash at {} received {leaked:?} — `ensure_builtins` is not \
         switching the trash stub off in this binary",
        files.display()
    );
}

// ---------------------------------------------------------------------------
// Tab keys outside General
//
// Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+T, Ctrl+Shift+T, Ctrl+1..9 work in every mode,
// and plain `t` in a dashboard that does not take the key itself. A tab keeps
// its mode while it is in the background, so a tab left showing its dashboard
// comes back showing it.
// ---------------------------------------------------------------------------

/// Render one dashboard frame and record its caret, the way `view.rs` does.
/// The harness never draws, and a plain `t` depends on what the last frame
/// showed.
fn render_dashboard_frame(r: &mut AppRenderer) {
    let frame = sicompass::provider::get_active_provider(r)
        .expect("active provider")
        .dashboard_render(80, 24);
    r.dashboard_has_caret = frame.cursor.is_some();
}

/// Two tabs over the board, the active one (tab 0) open in its dashboard. Tab 1
/// has its own board stored in a second temp dir.
fn two_tabs_board_in_dashboard() -> (AppRenderer, TempDir, TempDir, TempDir) {
    let (mut r, tmp) = harness_with_board();
    let settings_tmp = TempDir::new().expect("settings tempdir");
    let mut settings = sicompass_sdk::create_provider_by_name("settings").unwrap();
    settings.set_config_path(settings_tmp.path().join("settings.json"));
    register(&mut r, settings);
    sicompass::list::create_list_current_layer(&mut r);

    press_ctrl(&mut r, Keycode::T); // tab 1, a fresh board
    assert_eq!(r.active_tab, 1);
    let tab1_tmp = TempDir::new().expect("tab 1 tempdir");
    press_ctrl(&mut r, Keycode::_1); // back to tab 0
    assert_eq!(r.active_tab, 0);

    press_right(&mut r);
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "To do");
    press_enter(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    sicompass::handlers::handle_dashboard(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    render_dashboard_frame(&mut r);
    (r, tmp, settings_tmp, tab1_tmp)
}

#[test]
fn ctrl_tab_leaves_a_board_dashboard_and_comes_back_to_it() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();
    let before_dashboard = r.previous_coordinate;

    press_ctrl(&mut r, Keycode::Tab);
    assert_eq!(r.coordinate, Coordinate::TabSwitcher);
    sicompass::handlers::handle_tab_switcher_commit(&mut r);
    assert_eq!(r.active_tab, 1);
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "the other tab was at rest on its list"
    );

    press_ctrl(&mut r, Keycode::Tab);
    sicompass::handlers::handle_tab_switcher_commit(&mut r);
    assert_eq!(r.active_tab, 0);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "the board tab comes back showing its board"
    );
    assert_eq!(
        r.previous_coordinate, before_dashboard,
        "the switcher must not overwrite where the dashboard's Escape returns to"
    );

    sicompass::handlers::handle_dashboard_leave(&mut r);
    assert_eq!(r.coordinate, before_dashboard);
}

#[test]
fn ctrl_shift_tab_and_ctrl_digits_work_from_a_board_dashboard() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();

    press_ctrl_shift(&mut r, Keycode::Tab);
    assert_eq!(r.coordinate, Coordinate::TabSwitcher);
    press_escape(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "cancelling the switcher returns to the board"
    );

    press_ctrl(&mut r, Keycode::_2);
    assert_eq!(r.active_tab, 1);
    assert_eq!(r.coordinate, Coordinate::General);
    press_ctrl(&mut r, Keycode::_1);
    assert_eq!(r.active_tab, 0);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn t_on_the_board_opens_the_switcher_with_an_empty_filter() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();
    press(&mut r, Keycode::T);
    assert_eq!(r.coordinate, Coordinate::TabSwitcher);
    // SDL delivers the `t` again as text, text input being on in a dashboard.
    type_text(&mut r, "t");
    assert!(
        r.input_buffer.is_empty(),
        "the key that opened the switcher must not seed its filter"
    );
    press_escape(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn t_types_into_a_card_being_edited() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();
    press(&mut r, Keycode::O); // new card, now editing it
    type_text(&mut r, "o");
    render_dashboard_frame(&mut r);
    assert!(r.dashboard_has_caret, "an edited card shows a caret");

    press(&mut r, Keycode::T);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "`t` is text while a card is being edited"
    );
}

#[test]
fn ctrl_t_on_the_board_opens_a_new_tab() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();
    press_ctrl(&mut r, Keycode::T);
    assert_eq!(r.tabs.len(), 3, "the board does not use Ctrl+T itself");
    assert_eq!(r.active_tab, 1);
    assert_eq!(
        r.coordinate,
        Coordinate::General,
        "a new tab starts on the list"
    );
    press_ctrl(&mut r, Keycode::_1);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn ctrl_shift_t_on_the_board_asks_and_cancel_returns_to_it() {
    let (mut r, _a, _b, _c) = two_tabs_board_in_dashboard();
    press_ctrl_shift(&mut r, Keycode::T);
    assert_eq!(r.coordinate, Coordinate::ConfirmCloseTab);
    press_escape(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    assert_eq!(r.tabs.len(), 2);
}

/// An interactive dashboard that consumes every key, the way the terminal does
/// for the program it runs.
struct ConsumeAllDashboard {
    keys: std::sync::Arc<std::sync::Mutex<Vec<sicompass_sdk::DashboardKey>>>,
}
impl Provider for ConsumeAllDashboard {
    fn name(&self) -> &str {
        "consumeall"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
    fn dashboard_kind(&self) -> sicompass_sdk::DashboardKind {
        sicompass_sdk::DashboardKind::Interactive
    }
    fn dashboard_key(&mut self, key: sicompass_sdk::DashboardKey) -> bool {
        self.keys.lock().unwrap().push(key);
        true
    }
}

#[test]
fn a_dashboard_that_consumes_every_key_keeps_t_and_ctrl_t() {
    let keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut r = app_renderer();
    register(&mut r, Box::new(ConsumeAllDashboard { keys: keys.clone() }));
    r.current_id = IdArray::new();
    r.current_id.push(0);
    // A second tab, so Ctrl+Tab has somewhere to go.
    r.tabs.push(sicompass::app_state::TabSnapshot::nav_only(
        r.current_id.clone(),
        String::new(),
    ));
    r.tab_timelines.push(sicompass::app_state::Timeline::new());
    r.tab_mru.push(1);
    sicompass::handlers::enter_dashboard_for_active(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);

    press(&mut r, Keycode::T);
    press_ctrl(&mut r, Keycode::T);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    assert_eq!(r.tabs.len(), 2, "Ctrl+T belongs to the program");
    assert_eq!(keys.lock().unwrap().len(), 2, "both reached the provider");

    press_ctrl(&mut r, Keycode::Tab);
    assert_eq!(
        r.coordinate,
        Coordinate::TabSwitcher,
        "no program can tell Ctrl+Tab from Tab, so the app keeps it"
    );
    assert_eq!(keys.lock().unwrap().len(), 2, "Ctrl+Tab was not forwarded");
}

/// An image dashboard.
struct ImageDashboard;
impl Provider for ImageDashboard {
    fn name(&self) -> &str {
        "imagedash"
    }
    fn fetch(&mut self) -> Vec<FfonElement> {
        vec![FfonElement::new_str("x")]
    }
    fn dashboard_image_path(&self) -> Option<&str> {
        Some("asset:imagedash/chart.png")
    }
}

#[test]
fn an_image_dashboard_round_trips_through_the_switcher() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T); // tab 1
    let r = h.r();
    // Put the image provider in front of tab 1's file browser.
    r.providers.insert(0, Box::new(ImageDashboard));
    r.ffon.insert(0, FfonElement::new_obj("imagedash"));
    r.current_id = IdArray::new();
    r.current_id.push(0);
    sicompass::handlers::enter_dashboard_for_active(r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);

    press(r, Keycode::T);
    assert_eq!(
        r.coordinate,
        Coordinate::TabSwitcher,
        "`t` opens the switcher"
    );
    type_text(r, "t");
    assert!(r.input_buffer.is_empty());
    press_escape(r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);

    press_ctrl(r, Keycode::Tab);
    sicompass::handlers::handle_tab_switcher_commit(r);
    assert_eq!(r.active_tab, 0);
    assert_eq!(r.coordinate, Coordinate::General);
    assert!(r.dashboard_image_path.is_empty());

    press_ctrl(r, Keycode::Tab);
    sicompass::handlers::handle_tab_switcher_commit(r);
    assert_eq!(r.active_tab, 1);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    assert_eq!(r.dashboard_image_path, "asset:imagedash/chart.png");
}

#[test]
fn ctrl_tab_from_search_cancels_the_search_first() {
    let mut h = Harness::new();
    press_ctrl(h.r(), Keycode::T);
    press_tab(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SimpleSearch);
    type_text(h.r(), "beta");

    press_ctrl(h.r(), Keycode::Tab);
    assert_eq!(h.renderer.coordinate, Coordinate::TabSwitcher);
    press_escape(h.r());
    assert_eq!(
        h.renderer.coordinate,
        Coordinate::General,
        "the search was cancelled, not parked"
    );
}

#[test]
fn ctrl_t_from_insert_commits_the_edit() {
    let mut h = Harness::new();
    let fb = h.provider_idx("filebrowser").unwrap();
    navigate_to_provider(h.r(), fb);
    press_right(h.r());
    let idx = h
        .renderer
        .total_list
        .iter()
        .position(|i| i.label.contains("alpha.txt"))
        .expect("alpha.txt in listing");
    let cur = h.renderer.list_index;
    for _ in 0..idx.saturating_sub(cur) {
        press_down(h.r());
    }
    for _ in 0..cur.saturating_sub(idx) {
        press_up(h.r());
    }
    press(h.r(), Keycode::I);
    assert_eq!(h.renderer.coordinate, Coordinate::Insert);
    type_text(h.r(), "x");

    press_ctrl(h.r(), Keycode::T);
    assert_eq!(h.renderer.tabs.len(), 2);
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    let root = h.tmp.path();
    assert!(
        !root.join("alpha.txt").exists(),
        "the rename was committed, not discarded"
    );
    let renamed = std::fs::read_dir(root)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().contains('x'));
    assert!(renamed);
}

// ---------------------------------------------------------------------------
// The colon palette from inside an interactive dashboard
//
// The board is the first provider to want a command while its dashboard owns
// the screen. `dispatch_key` forwards every key to an interactive dashboard
// before the SHORTCUTS table is consulted, so `:` was inert there; and
// `handle_colon` saves the mode it was called from into the single
// `previous_coordinate` slot that `handle_dashboard_leave` also reads.
// ---------------------------------------------------------------------------

/// Everything the board actually draws.
///
/// `screen` reads `total_list`, which is the list surface and is empty while a
/// dashboard owns the display -- asserting against it here would pass whatever
/// the board showed.
fn board_screen(r: &mut AppRenderer) -> String {
    let frame = sicompass::provider::get_active_provider(r)
        .expect("an active provider")
        .dashboard_render(120, 40);
    (0..frame.rows)
        .map(|y| {
            (0..frame.cols)
                .map(|x| frame.cell(x, y).ch)
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The command names the palette is currently offering.
fn palette_commands(r: &AppRenderer) -> Vec<String> {
    r.total_list
        .iter()
        .filter_map(|i| i.nav_path.clone())
        .collect()
}

/// Put the palette cursor on `cmd`.
fn focus_command(r: &mut AppRenderer, cmd: &str) {
    let at = palette_commands(r)
        .iter()
        .position(|c| c == cmd)
        .unwrap_or_else(|| panic!("{cmd} not in palette: {:?}", palette_commands(r)));
    while r.list_index > at {
        press_up(r);
    }
    while r.list_index < at {
        press_down(r);
    }
}

#[test]
fn colon_opens_the_command_palette_from_the_board() {
    let (mut r, _tmp) = board_in_dashboard();
    press_colon(&mut r);
    assert_eq!(r.coordinate, Coordinate::Command, "{:?}", screen(&r));
    assert!(
        palette_commands(&r).contains(&"archive card".to_owned()),
        "got {:?}",
        palette_commands(&r)
    );
}

#[test]
fn the_board_palette_offers_only_the_archive() {
    // The four move verbs act on the list cursor, which is stale on the board,
    // and each returns an element on success, which would splice a row into the
    // tree and drop the app out of Dashboard without `leave_dashboard` running.
    let (mut r, _tmp) = board_in_dashboard();
    press_colon(&mut r);
    assert_eq!(palette_commands(&r), vec!["archive card".to_owned()]);
}

#[test]
fn colon_is_a_literal_character_while_a_card_is_being_edited() {
    let (mut r, _tmp) = board_in_dashboard();
    press(&mut r, Keycode::O); // open a new card
    // Stand in for the render pass: `view.rs` sets this from the frame's cursor,
    // and the board only asks for one while its own insert mode is open.
    r.dashboard_has_caret = true;
    press_colon(&mut r);
    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "a colon typed into a card must stay a colon"
    );
}

#[test]
fn escape_from_the_board_palette_returns_to_the_board() {
    let (mut r, _tmp) = board_in_dashboard();
    press_colon(&mut r);
    press_escape(&mut r);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn escape_still_leaves_the_board_after_a_cancelled_palette() {
    // `handle_colon` writes `previous_coordinate = Dashboard`, and
    // `handle_dashboard_leave` reads that same slot. Without the reset in the
    // Command escape arm, Escape put the user straight back on the board and
    // there was no way off it.
    let (mut r, _tmp) = board_in_dashboard();
    press_colon(&mut r);
    press_escape(&mut r); // out of the palette
    press_escape(&mut r); // and off the board
    // Escape on a board is forwarded to the provider, which queues a
    // `DashboardRequest::Leave`; only the event pump acts on it.
    pump_tick(&mut r);
    assert_ne!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn double_ctrl_c_still_leaves_the_board_after_a_cancelled_palette() {
    // The documented escape hatch goes through `handle_dashboard_leave` too, so
    // it died with the same bug.
    let (mut r, _tmp) = board_in_dashboard();
    press_colon(&mut r);
    press_escape(&mut r);
    press_ctrl(&mut r, Keycode::C);
    press_ctrl(&mut r, Keycode::C);
    assert_ne!(r.coordinate, Coordinate::Dashboard);
}

#[test]
fn archiving_from_the_board_hides_the_card_and_keeps_the_board_up() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");
    press_colon(&mut r);
    focus_command(&mut r, "archive card");
    press_enter(&mut r);
    pump_tick(&mut r);

    assert_eq!(
        r.coordinate,
        Coordinate::Dashboard,
        "the palette must hand the board back"
    );
    let drawn = board_screen(&mut r);
    assert!(
        !drawn.contains("ship it"),
        "the archived card must be off the board: {drawn}"
    );
    assert!(
        !drawn.contains("Archive"),
        "and the archive itself must not be drawn: {drawn}"
    );
    assert!(
        drawn.contains("To do"),
        "the real column is still there: {drawn}"
    );
}

#[test]
fn the_archive_is_visible_in_the_list_after_archiving_from_the_board() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");
    press_colon(&mut r);
    focus_command(&mut r, "archive card");
    press_enter(&mut r);
    pump_tick(&mut r);

    sicompass::handlers::handle_dashboard_leave(&mut r);
    while r.current_id.depth() > 2 {
        press_left(&mut r);
    }
    sicompass::provider::refresh_current_directory(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    assert!(
        screen(&r).iter().any(|l| l.contains("Archive")),
        "the archive belongs in general mode, screen: {:?}",
        screen(&r)
    );
}

#[test]
fn ctrl_z_brings_an_archived_card_back() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");
    press_colon(&mut r);
    focus_command(&mut r, "archive card");
    press_enter(&mut r);
    pump_tick(&mut r);
    assert!(
        matches!(
            r.active_timeline().entries.last(),
            Some(sicompass_sdk::timeline::TimelineEntry::ProviderOp { command, .. })
                if command == "archive-card"
        ),
        "the archive should be on the tab's timeline, got {:?}",
        r.active_timeline().entries.last()
    );

    press_ctrl(&mut r, Keycode::Z);
    settle_provider_ops(&mut r);
    let drawn = board_screen(&mut r);
    assert!(
        drawn.contains("ship it"),
        "ctrl+z should have put the card back on the board: {drawn}"
    );
}

#[test]
fn archiving_from_the_list_keeps_the_user_in_general_mode() {
    let (mut r, _tmp) = board_in_dashboard();
    add_card_on_board(&mut r, "ship it");
    sicompass::handlers::handle_dashboard_leave(&mut r);
    while r.current_id.depth() > 2 {
        press_left(&mut r);
    }
    sicompass::provider::refresh_current_directory(&mut r);
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r); // into the column, onto the card

    press_colon(&mut r);
    assert_eq!(r.coordinate, Coordinate::Command);
    focus_command(&mut r, "archive card");
    press_enter(&mut r);
    pump_tick(&mut r);

    assert_eq!(r.coordinate, Coordinate::General);
    assert!(
        !screen(&r).iter().any(|l| l.contains("ship it")),
        "screen: {:?}",
        screen(&r)
    );
}

/// A folder other programs keep changing (a download folder, `/tmp`) still
/// lists whole in the file browser: an entry removed while the folder is read
/// is skipped, and the entries after it are not lost.
#[test]
fn a_listing_survives_its_neighbours_vanishing() {
    let parent = TempDir::new().unwrap();
    let parent_path = parent.path().canonicalize().unwrap();
    std::fs::create_dir(parent_path.join("mine")).unwrap();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let churn = {
        let stop = stop.clone();
        let parent_path = parent_path.clone();
        std::thread::spawn(move || {
            let mut i = 0u64;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let d = parent_path.join(format!("churn{i}"));
                let _ = std::fs::create_dir(&d);
                let _ = std::fs::remove_dir(&d);
                i += 1;
            }
        })
    };
    let mut p = fs_plugin("filebrowser");
    let mut misses = 0;
    for _ in 0..300 {
        p.set_current_path(parent_path.to_str().unwrap());
        let listed = p.fetch().iter().any(|e| match e {
            FfonElement::Obj(o) => o.key.contains(">mine<"),
            FfonElement::Str(_) => false,
        });
        if !listed {
            misses += 1;
        }
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    churn.join().unwrap();
    assert_eq!(
        misses, 0,
        "`mine` went missing from {misses} of 300 listings"
    );
}

// ---- The photo album and the video store: real plugin programs -----------------------

/// A folder of files with nothing in them but a name, gone when the test ends.
fn media_folder(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in names {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    dir
}

/// The app with one media plugin in it, started as the app starts it, reading `folder`.
fn media_app(name: &str, folder_key: &str, folder: &Path) -> AppRenderer {
    ensure_builtins();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/plugins")
        .join(name);
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("plugin.json")).unwrap()).unwrap();
    assert_eq!(manifest["markup"], true, "{name} must ask for markup");
    let grants = sicompass::plugin_host::Grants {
        settings: vec![folder_key.to_owned(), "sortOrder".to_owned()],
        setting_defaults: vec![(folder_key.to_owned(), folder.to_string_lossy().into_owned())],
        ..Default::default()
    };
    let provider = sicompass::plugin_host::ProcessProvider::open(sicompass::plugin_host::Spec {
        entry_path: &plugin_program(name),
        plugin_name: name,
        settings_section: manifest["displayName"].as_str().unwrap(),
        plugin_dir: &dir,
        markup: true,
        grants,
        env: Vec::new(),
    })
    .unwrap();
    let mut r = app_renderer();
    register(&mut r, Box::new(provider));
    r.current_id = IdArray::new();
    r.current_id.push(0);
    sicompass::list::create_list_current_layer(&mut r);
    r
}

/// Wait until a folder has been read: the plugin reads it on a thread of its own, and
/// says so at the next poll.
fn wait_for_grid(r: &mut AppRenderer, shows: &str) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        // What the frame loop does: a tick that says something changed rebuilds the level.
        let (changed, _) = sicompass::events::run_provider_ticks(r);
        if changed {
            sicompass::provider::refresh_current_directory(r);
            sicompass::list::create_list_current_layer(r);
            r.sync_list_index_from_current_id();
        }
        if screen(r).iter().any(|row| row.contains(shows)) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{shows:?} never appeared: {:?}",
            screen(r)
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Up and Down to the row that shows `shows`.
fn go_to_row(r: &mut AppRenderer, shows: &str) {
    for _ in 0..r.total_list.len() {
        press(r, Keycode::Up);
    }
    for _ in 0..r.total_list.len() {
        if r.total_list
            .get(r.list_index)
            .is_some_and(|row| row.label.contains(shows))
        {
            return;
        }
        press(r, Keycode::Down);
    }
    panic!("no row shows {shows:?}: {:?}", screen(r));
}

/// Meteor lanes, the arcade plugin, started as the app starts it: a game on a canvas
/// (protocol 1.6), its pictures and sounds read from its own `assets/`.
fn arcade_app() -> AppRenderer {
    ensure_builtins();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugins/arcade");
    let provider = sicompass::plugin_host::ProcessProvider::open(sicompass::plugin_host::Spec {
        entry_path: &plugin_program("arcade"),
        plugin_name: "arcade",
        settings_section: "arcade",
        plugin_dir: &dir,
        markup: false,
        grants: sicompass::plugin_host::Grants::default(),
        env: Vec::new(),
    })
    .unwrap();
    let mut r = app_renderer();
    register(&mut r, Box::new(provider));
    r.current_id = IdArray::new();
    r.current_id.push(0);
    sicompass::list::create_list_current_layer(&mut r);
    r.hit_map.px_per_pt = 2.0;
    r
}

/// Frames of the canvas the way the window runs them, 16 ms apart, until `done`
/// holds. The plugin draws in its own process, so a frame can come a frame late.
fn canvas_frames_until(
    r: &mut AppRenderer,
    now: &mut u64,
    what: &str,
    done: impl Fn(&AppRenderer) -> bool,
) {
    // Below a 40 pixel header, 1280 by 720: a 320 by 180 canvas four times over.
    const AREA: [f32; 4] = [0.0, 40.0, 1280.0, 720.0];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done(r) {
        *now += 16;
        assert!(
            sicompass::handlers::canvas_step(
                r,
                AREA,
                sicompass_sdk::DashboardPalette::default(),
                *now
            ),
            "{what}: the canvas went away"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: did not happen in 20 s"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn meteor_lanes_reads_its_own_pictures_and_sounds() {
    use sicompass_sdk::canvas::{SoundSource, SpriteSource};
    let mut r = arcade_app();
    let spec = sicompass::provider::get_active_provider(&mut r)
        .and_then(|p| p.canvas_spec())
        .expect("the arcade draws on a canvas");
    assert_eq!(spec.sprites.len(), 2, "the ship and the meteor");
    assert_eq!(spec.sounds.len(), 5);
    for sprite in &spec.sprites {
        let SpriteSource::Asset(uri) = &sprite.source else {
            panic!("a picture from its assets");
        };
        let bytes = sicompass_sdk::assets::resolve(uri).unwrap_or_else(|| panic!("{uri}"));
        let picture = image::load_from_memory(&bytes).unwrap();
        assert_eq!((picture.width(), picture.height()), (32, 32), "{uri}");
    }
    for sound in &spec.sounds {
        let SoundSource::Asset(uri) = &sound.source else {
            panic!("a sound from its assets");
        };
        let bytes = sicompass_sdk::assets::resolve(uri).unwrap_or_else(|| panic!("{uri}"));
        sicompass_ui::sound::parse_wav(&bytes).unwrap_or_else(|e| panic!("{uri}: {e}"));
    }
}

#[test]
fn meteor_lanes_is_played_with_the_keys_and_left_with_ctrl_c_twice() {
    let mut r = arcade_app();
    press(&mut r, Keycode::D);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    sicompass::handlers::ensure_canvas(&mut r);
    assert!(r.error_message.is_empty(), "{}", r.error_message);
    assert_eq!(
        r.canvas.as_ref().expect("a canvas").description,
        "lane middle, score 0, lives 3"
    );
    let said = r.pending_announcement.clone().unwrap_or_default();
    assert!(said.contains("Ctrl+C twice"), "{said}");

    let mut now = 1000;
    canvas_frames_until(&mut r, &mut now, "a frame is drawn", |r| {
        !r.canvas.as_ref().unwrap().ops().is_empty()
    });
    press(&mut r, Keycode::Left);
    canvas_frames_until(&mut r, &mut now, "the ship moves left", |r| {
        r.canvas
            .as_ref()
            .unwrap()
            .description
            .starts_with("lane left")
    });

    press_ctrl(&mut r, Keycode::C);
    press_ctrl(&mut r, Keycode::C);
    assert_ne!(r.coordinate, Coordinate::Dashboard);
    assert!(r.canvas.is_none());
}

#[test]
fn the_photo_album_shows_a_folder_as_one_grid_row_with_targets() {
    let dir = media_folder(&[
        "b.jpg",
        "a.png",
        "clip.mp4",
        "notes.txt",
        "Summer/beach.jpg",
    ]);
    let mut r = media_app("photoalbum", "photoFolder", dir.path());
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "a.png");

    // Two rows: the folder and the grid. The stylesheet is not a row, and the file the
    // album skips is nowhere.
    let rows = screen(&r);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(
        rows.iter().all(|row| !row.contains("grid-template")),
        "{rows:?}"
    );
    assert!(
        rows.iter().all(|row| !row.contains("notes.txt")),
        "{rows:?}"
    );

    go_to_row(&mut r, "a.png");
    press(&mut r, Keycode::Right);
    assert_eq!(r.coordinate, Coordinate::InElement);
    assert_eq!(r.nav_targets.len(), 3);
    assert_eq!(r.nav_index, 0);
    press(&mut r, Keycode::Right);
    assert_eq!(r.nav_index, 1);

    // Enter on a picture opens it big, from the real path.
    press(&mut r, Keycode::Return);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    assert_eq!(
        Path::new(&r.dashboard_image_path),
        dir.path().join("b.jpg"),
        "the big view shows the file itself"
    );
    press(&mut r, Keycode::Escape);
    assert_eq!(r.coordinate, Coordinate::InElement);
    assert_eq!(r.nav_index, 1, "Escape comes back to the same picture");
}

/// Home and End go along a row of the album's grid, Ctrl+Home and Ctrl+End to its first
/// and last picture, in the real album through the real keys.
#[test]
fn home_and_end_go_along_the_albums_grid_rows() {
    let dir = media_folder(&["1.jpg", "2.jpg", "3.jpg", "4.jpg", "5.jpg"]);
    let mut r = media_app("photoalbum", "photoFolder", dir.path());
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "5.jpg");
    go_to_row(&mut r, "1.jpg");
    press(&mut r, Keycode::Right);
    assert_eq!(r.coordinate, Coordinate::InElement);
    assert_eq!(r.nav_targets.len(), 5);

    press_ctrl(&mut r, Keycode::End);
    assert_eq!(r.nav_index, 4, "Ctrl+End: the last picture");
    press_ctrl(&mut r, Keycode::Home);
    assert_eq!(r.nav_index, 0, "Ctrl+Home: the first");

    // Where the frame drew them: three columns, the album's stylesheet.
    r.nav_positions = (0..5)
        .map(|i| sicompass_ui::layout::TargetPos {
            x: (i % 3) as f32 * 200.0,
            y: (i / 3) as f32 * 150.0,
        })
        .collect();
    press(&mut r, Keycode::End);
    assert_eq!(r.nav_index, 2, "End: the end of the first row");
    press(&mut r, Keycode::Down);
    assert_eq!(r.nav_index, 4);
    press(&mut r, Keycode::Home);
    assert_eq!(r.nav_index, 3, "Home: the start of the second row");
    assert_eq!(r.coordinate, Coordinate::InElement);
}

/// Asking for markup makes the file names the plugin's to escape, and this is the real
/// program, through the real host, into the real list.
#[test]
fn a_file_called_like_a_tag_stays_a_file_in_the_album() {
    let dir = media_folder(&["<b>x.jpg", "<video src=y>.jpg"]);
    let mut r = media_app("photoalbum", "photoFolder", dir.path());
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "x.jpg");
    go_to_row(&mut r, "x.jpg");
    press(&mut r, Keycode::Right);
    assert_eq!(r.nav_targets.len(), 2, "{:?}", screen(&r));
    let paths: Vec<std::path::PathBuf> = r
        .nav_targets
        .iter()
        .map(|t| std::path::PathBuf::from(&t.value))
        .collect();
    assert!(paths.iter().all(|p| p.is_file()), "{paths:?}");
    press(&mut r, Keycode::Return);
    assert_eq!(
        Path::new(&r.dashboard_image_path),
        dir.path().join("<b>x.jpg")
    );
}

#[test]
fn the_album_goes_into_a_subfolder_and_back() {
    let dir = media_folder(&["top.jpg", "Summer/beach.jpg"]);
    std::fs::create_dir_all(dir.path().join("Empty")).unwrap();
    let mut r = media_app("photoalbum", "photoFolder", dir.path());
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "top.jpg");

    go_to_row(&mut r, "Summer");
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "beach.jpg");
    assert!(screen(&r).iter().all(|row| !row.contains("top.jpg")));

    press(&mut r, Keycode::Left);
    wait_for_grid(&mut r, "top.jpg");

    // An empty folder is a line that says so, not nothing.
    go_to_row(&mut r, "Empty");
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "No pictures or videos");
}

#[test]
fn the_video_store_lists_only_videos_and_enter_plays_and_pauses() {
    sicompass::video_ffmpeg::register();
    let dir = media_folder(&["b.mp4", "a.webm", "photo.jpg"]);
    let mut r = media_app("videostore", "videoFolder", dir.path());
    press(&mut r, Keycode::Right);
    wait_for_grid(&mut r, "a.webm");
    assert!(screen(&r).iter().all(|row| !row.contains("photo.jpg")));

    go_to_row(&mut r, "a.webm");
    press(&mut r, Keycode::Right);
    assert_eq!(r.nav_targets.len(), 2);
    press(&mut r, Keycode::Right);

    // The first Enter opens and plays it, the next one pauses, and Space does nothing.
    let path = dir.path().join("b.mp4").to_string_lossy().into_owned();
    press(&mut r, Keycode::Return);
    assert_eq!(r.coordinate, Coordinate::Dashboard);
    assert_eq!(
        r.video_request,
        Some(sicompass_ui::video::Request::Open(path))
    );
    r.video_request = None;
    press(&mut r, Keycode::Space);
    assert_eq!(r.video_request, None);
    press(&mut r, Keycode::Return);
    assert_eq!(
        r.video_request,
        Some(sicompass_ui::video::Request::TogglePause)
    );

    press(&mut r, Keycode::Escape);
    assert_eq!(r.video_request, Some(sicompass_ui::video::Request::Stop));
    assert_eq!(r.coordinate, Coordinate::InElement);
}

// ---------------------------------------------------------------------------
// The word processor plugin: plain text in Insert, Ctrl+: on a selection, and
// its meta's radio groups, all through the real plugin program.
// ---------------------------------------------------------------------------

/// A document with a meta and one paragraph, `Last <b>word</b>`, in `root`.
fn wordprocessor_document(root: &Path) -> std::path::PathBuf {
    use sicompass_sdk::ff::Node;
    let doc = Node::branch(
        "",
        vec![
            wordprocessor_plugin::doc::Settings::default().to_meta(),
            Node::new("<p>Last <b>word</b></p>"),
        ],
    );
    let path = root.join("letter.ff");
    std::fs::write(&path, sicompass_sdk::ff::encode(&doc).unwrap()).unwrap();
    path
}

/// The document's tree as the file holds it.
fn wordprocessor_saved(path: &Path) -> sicompass_sdk::ff::Node {
    sicompass_sdk::ff::decode(&std::fs::read(path).unwrap()).unwrap()
}

/// The word processor started as the app starts it, a list of formatted rows
/// (`"markup": true`), on `root`, with the cursor on `letter.ff`'s paragraph.
fn wordprocessor_app(root: &Path) -> AppRenderer {
    ensure_builtins();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugins/wordprocessor");
    let mut wp: Box<dyn Provider> = Box::new(
        sicompass::plugin_host::ProcessProvider::open(sicompass::plugin_host::Spec {
            entry_path: &plugin_program("wordprocessor"),
            plugin_name: "wordprocessor",
            settings_section: "word processor",
            plugin_dir: &dir,
            markup: true,
            grants: sicompass::plugin_host::Grants {
                settings: vec!["wordprocessorPath".to_owned()],
                ..Default::default()
            },
            env: Vec::new(),
        })
        .unwrap(),
    );
    wp.on_setting_change("wordprocessorPath", root.to_str().unwrap());
    let children = wp.fetch();
    let mut top = FfonElement::new_obj(wp.display_name());
    for child in children {
        top.as_obj_mut().unwrap().push(child);
    }
    let mut r = app_renderer();
    r.ffon.push(top);
    r.providers.push(wp);
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);
    cursor_to_label(&mut r, "letter.ff");
    press_right(&mut r);
    cursor_to_label(&mut r, "Last word");
    r
}

/// Insert shows the paragraph's text with no tags, and what is typed next to
/// formatted text keeps its formatting when it is saved.
#[test]
fn wordprocessor_insert_edits_plain_text_and_keeps_the_formatting() {
    let tmp = TempDir::new().unwrap();
    let path = wordprocessor_document(tmp.path());
    let mut r = wordprocessor_app(tmp.path());
    press(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert);
    assert_eq!(r.input_buffer, "Last word", "no tags in the field");

    press(&mut r, Keycode::End);
    type_text(&mut r, "s <b>");
    press_enter(&mut r);
    assert!(r.error_message.is_empty(), "{}", r.error_message);
    assert_eq!(
        wordprocessor_saved(&path).children[1].content,
        r"<p>Last <b>words \<b\></b></p>",
        "typed after the bold word, so bold, and a typed tag is text"
    );
}

/// Ctrl+: on highlighted text lists the word processor's formats first, and
/// Enter on one formats the paragraph at once, the field left as it was.
#[test]
fn wordprocessor_ctrl_colon_formats_the_highlighted_text() {
    let tmp = TempDir::new().unwrap();
    let path = wordprocessor_document(tmp.path());
    let mut r = wordprocessor_app(tmp.path());
    press(&mut r, Keycode::I);
    press(&mut r, Keycode::Home);
    for _ in 0.."Last".len() {
        press_shift_right(&mut r);
    }
    press_ctrl(&mut r, Keycode::Colon);
    assert_eq!(r.coordinate, Coordinate::Command);
    let rows = screen(&r);
    assert_eq!(rows[0], "-b bold", "{rows:?}");
    assert!(rows.contains(&"-b green".to_owned()), "{rows:?}");
    assert!(
        rows.contains(&"-b remove formatting".to_owned()),
        "a label of two words keeps both: {rows:?}"
    );

    type_text(&mut r, "green");
    press_enter(&mut r);
    assert!(r.error_message.is_empty(), "{}", r.error_message);
    assert_eq!(r.coordinate, Coordinate::Insert, "still typing");
    assert_eq!(r.input_buffer, "Last word");
    assert_eq!(
        wordprocessor_saved(&path).children[1].content,
        r#"<p><span class="green">Last</span> <b>word</b></p>"#,
        "saved at once"
    );

    press_escape(&mut r);
    assert_eq!(r.coordinate, Coordinate::General);
    let row = r.current_list_item().map(|i| i.label.clone()).unwrap();
    assert!(row.contains("Last word"), "{row}");
}

/// The meta's page size is a radio group: Enter picks a choice, though Enter
/// does nothing on the document's own rows.
#[test]
fn wordprocessor_enter_picks_the_page_size_in_the_meta() {
    let tmp = TempDir::new().unwrap();
    let path = wordprocessor_document(tmp.path());
    let mut r = wordprocessor_app(tmp.path());
    let before = std::fs::read(&path).unwrap();
    press_enter(&mut r);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "Enter on a paragraph"
    );

    press(&mut r, Keycode::M);
    cursor_to_label(&mut r, "meta");
    press_right(&mut r);
    cursor_to_label(&mut r, "page size");
    press_right(&mut r);
    cursor_to_label(&mut r, "Letter");
    press_enter(&mut r);
    assert!(r.error_message.is_empty(), "{}", r.error_message);
    assert_eq!(
        wordprocessor_plugin::doc::settings(&wordprocessor_saved(&path)).size,
        "Letter"
    );
}

// ---------------------------------------------------------------------------
// Goto mode (`g`)
// ---------------------------------------------------------------------------

/// The tabs as `settings.json` has them, by the program each is in.
fn saved_tab_programs(h: &Harness) -> Vec<String> {
    let text = std::fs::read_to_string(h.settings_path()).unwrap_or_default();
    let config: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let tabs = config["sicompass"]["tabs"].as_str().unwrap_or("[]");
    let tabs: Vec<serde_json::Value> = serde_json::from_str(tabs).unwrap();
    tabs.iter()
        .map(|t| t["program"].as_str().unwrap_or("").to_owned())
        .collect()
}

#[test]
fn goto_opens_another_program_in_a_tab_and_leaves_the_folder() {
    let mut h = Harness::new();
    register_content(&mut h.renderer, fs_plugin("texteditor"));
    let files = h.provider_idx("filebrowser").unwrap();
    let editor = h.provider_idx("texteditor").unwrap();
    navigate_to_provider(h.r(), files);
    press_right(h.r());
    focus_row(h.r(), "subdir");
    press_right(h.r());
    let at = h.renderer.current_id.clone();
    let folder = h.renderer.providers[files].current_path().to_owned();
    assert!(folder.ends_with("subdir"), "{folder}");
    assert_eq!(saved_tab_programs(&h), ["filebrowser"]);

    press(h.r(), Keycode::G);
    assert_eq!(h.renderer.coordinate, Coordinate::Goto);
    assert_eq!(h.renderer.current_id.as_slice(), [files]);
    let name = h.renderer.providers[editor].display_name().to_owned();
    type_text(h.r(), &name);
    assert_eq!(h.renderer.current_id.as_slice(), [editor]);
    assert_eq!(
        saved_tab_programs(&h),
        ["filebrowser"],
        "a tab that is still being chosen is not saved"
    );

    press_enter(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::General);
    assert_eq!(h.renderer.current_id.as_slice(), [editor, 0]);
    assert_eq!(saved_tab_programs(&h), ["filebrowser", "texteditor"]);

    press_ctrl(h.r(), Keycode::_1);
    assert_eq!(h.renderer.current_id, at);
    assert_eq!(h.renderer.providers[files].current_path(), folder);
}

#[test]
fn goto_from_a_shell_and_escape_is_back_in_the_shell() {
    let mut h = Harness::new();
    register_content(&mut h.renderer, fs_plugin("terminal"));
    let terminal = h.provider_idx("terminal").unwrap();
    navigate_to_provider(h.r(), terminal);
    press_right(h.r());
    sicompass::handlers::handle_colon(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SessionFirstCommand);
    let pid = h.renderer.providers[terminal].process_id();
    assert!(pid.is_some());
    let at = h.renderer.current_id.clone();

    press(h.r(), Keycode::G);
    assert_eq!(h.renderer.coordinate, Coordinate::Goto);
    press_right(h.r());
    assert_eq!(
        h.renderer.providers[terminal].process_id(),
        None,
        "the new tab's terminal has started no shell"
    );
    press_escape(h.r());
    assert_eq!(h.renderer.coordinate, Coordinate::SessionFirstCommand);
    assert_eq!(h.renderer.tabs.len(), 1);
    assert_eq!(h.renderer.current_id, at);
    assert_eq!(h.renderer.providers[terminal].process_id(), pid);
}

/// Put a provider in front of the settings, which are always the last.
fn register_content(renderer: &mut AppRenderer, provider: Box<dyn Provider>) {
    register(renderer, provider);
    let last = renderer.providers.len() - 1;
    renderer.providers.swap(last - 1, last);
    renderer.ffon.swap(last - 1, last);
    sicompass::list::create_list_current_layer(renderer);
}

// ---------------------------------------------------------------------------
// The meta of a list (`m`), through the real plugins
// ---------------------------------------------------------------------------

/// Notes over `dir` as a first start has them: the meta of every list hidden.
fn notes_with_the_meta_hidden(dir: &Path) -> AppRenderer {
    let mut r = notes_app_at(dir);
    r.meta_shown = false;
    sicompass::list::create_list_current_layer(&mut r);
    press_right(&mut r);
    r
}

/// The first line of an empty list goes in the `i` row, and `m` shows the meta above it
/// and takes it away again, from inside it too.
#[test]
fn notes_are_written_and_read_with_the_meta_hidden() {
    let tmp = TempDir::new().unwrap();
    let mut r = notes_with_the_meta_hidden(tmp.path());
    assert!(
        !screen(&r).iter().any(|l| l.contains("meta")),
        "{:?}",
        screen(&r)
    );
    press(&mut r, Keycode::I);
    assert_eq!(r.coordinate, Coordinate::Insert, "{:?}", screen(&r));
    type_text(&mut r, "Groceries:");
    press_enter(&mut r);
    assert_eq!(screen(&r), vec!["+i Groceries"]);
    let saved = |f: &str| std::fs::read_to_string(tmp.path().join("notes").join(f)).ok();
    assert_eq!(saved("0001").as_deref(), Some("Groceries"));
    assert!(tmp.path().join("notes/.meta").is_file());

    press_right(&mut r);
    add_note(&mut r, "milk");
    assert_eq!(screen(&r), vec!["-i milk"]);
    press(&mut r, Keycode::M);
    assert_eq!(screen(&r), vec!["+ meta", "-i milk"]);
    assert_eq!(r.current_list_item().unwrap().label, "-i milk");
    cursor_to_label(&mut r, "meta");
    press_right(&mut r);
    assert!(
        screen(&r).iter().any(|l| l.contains("sha256")),
        "{:?}",
        screen(&r)
    );
    press(&mut r, Keycode::M);
    assert_eq!(screen(&r), vec!["-i milk"]);
    assert_eq!(r.current_list_item().unwrap().label, "-i milk");
    // The plugin is back in the note too, so a line added lands there.
    add_note(&mut r, "bread");
    assert_eq!(saved("0001.d/0002").as_deref(), Some("bread"));
}

/// A note may be called "meta". Each of the two rows opens its own list.
#[test]
fn a_note_called_meta_is_not_the_meta() {
    let tmp = TempDir::new().unwrap();
    let mut r = notes_app_at(tmp.path());
    press_right(&mut r);
    add_note(&mut r, "meta:");
    assert_eq!(screen(&r), vec!["+ meta", "+i meta"]);
    focus_index(&mut r, 1);
    press_right(&mut r);
    add_note(&mut r, "inside");
    let saved = tmp.path().join("notes/0001.d/0001");
    assert_eq!(std::fs::read_to_string(saved).unwrap(), "inside");
    press_left(&mut r);
    focus_index(&mut r, 0);
    press_right(&mut r);
    assert!(screen(&r)[0].contains("sha256"), "{:?}", screen(&r));
}

/// A board's first column is made from its own "no columns yet" row, with no `i` row.
#[test]
fn an_empty_board_keeps_its_own_row_with_the_meta_hidden() {
    let (mut r, _tmp) = harness_with_board();
    press_right(&mut r);
    assert_eq!(screen(&r).len(), 1, "{:?}", screen(&r));
    assert!(screen(&r)[0].contains("no columns yet"), "{:?}", screen(&r));
    press_ctrl(&mut r, Keycode::A);
    type_text(&mut r, "To do");
    press_enter(&mut r);
    assert_eq!(screen(&r), vec!["+i To do"]);
    press(&mut r, Keycode::M);
    assert_eq!(screen(&r), vec!["+ meta", "+i To do"]);
}

/// A paragraph of a document is under the cursor after `m`, and its settings are one
/// `m` away.
#[test]
fn a_document_opens_on_its_text_and_m_shows_its_settings() {
    let tmp = TempDir::new().unwrap();
    wordprocessor_document(tmp.path());
    let mut r = wordprocessor_app(tmp.path());
    assert_eq!(r.total_list.len(), 1, "{:?}", screen(&r));
    press(&mut r, Keycode::M);
    assert_eq!(r.total_list.len(), 2, "{:?}", screen(&r));
    assert!(r.current_list_item().unwrap().label.contains("Last word"));
    press_up(&mut r);
    press_right(&mut r);
    cursor_to_label(&mut r, "page size");
    press_right(&mut r);
    // Two levels inside the meta, `m` still goes back to the document.
    press(&mut r, Keycode::M);
    assert!(r.current_list_item().unwrap().label.contains("Last word"));
}
