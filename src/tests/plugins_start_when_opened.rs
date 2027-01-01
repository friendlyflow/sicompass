//! A plugin is a process for each tab it is used in, and only for those: the list of
//! programs shows it without starting it.
//!
//! The first half drives `ProcessProvider::open_asleep` with the fixture plugin, the
//! second the app with real plugins and several tabs.
//!
//! Its own test binary, because it points the platform's config, data and cache
//! directories at a temporary folder (`plugins.json`, where the app keeps what it knows
//! of each plugin, is in the last). Every test takes [`alone`], since the language, the
//! links waiting for a page and the process count are the whole process's.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use sicompass::plugin_host::{Grants, ProcessProvider, Spec};
use sicompass_sdk::{FfonElement, Provider};

include!("support/examples.rs");

/// `target/<profile>/examples/<name>`, building it when `cargo test --test
/// plugins_start_when_opened` did not.
fn example(name: &str) -> PathBuf {
    let path = profile_dir()
        .join("examples")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !path.exists() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let ok = std::process::Command::new(cargo)
            .args(["build", "-p", "sicompass", "--example", name])
            .status()
            .unwrap()
            .success();
        assert!(ok, "building {name} failed");
    }
    path
}

/// One test at a time, with the platform's directories in a temporary folder.
fn alone() -> MutexGuard<'static, ()> {
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    static ONE: Mutex<()> = Mutex::new(());
    let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
    HOME.get_or_init(|| {
        let home = tempfile::tempdir().unwrap();
        // SAFETY: every test starts here and waits for the lock, so nothing else runs yet.
        unsafe {
            for (name, folder) in [
                ("XDG_CONFIG_HOME", "config"),
                ("XDG_DATA_HOME", "data"),
                ("XDG_CACHE_HOME", "cache"),
                ("XDG_STATE_HOME", "state"),
                ("HOME", "home"),
                ("APPDATA", "config"),
                ("LOCALAPPDATA", "cache"),
            ] {
                let at = home.path().join(folder);
                std::fs::create_dir_all(&at).unwrap();
                std::env::set_var(name, at);
            }
            std::env::set_var(
                sicompass_sdk::platform::PLUGIN_PATH_VAR,
                home.path().join("plugins"),
            );
        }
        // Never the user's own trash or browser.
        sicompass::plugin_host::desktop::_set_test_mode(true);
        home
    });
    sicompass_sdk::localize::set_locale("en-US");
    guard
}

fn make_executable(_exe: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

// ---------------------------------------------------------------------------
// One plugin
// ---------------------------------------------------------------------------

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("plugin{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("process_fixture"), &exe).unwrap();
    make_executable(&exe);
    std::fs::write(
        dir.path().join("plugin.json"),
        r#"{ "name": "fixture", "displayName": "fixture", "type": "process", "entry": "plugin" }"#,
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("locales")).unwrap();
    std::fs::write(
        dir.path().join("locales/en-US.ftl"),
        "fixture-name = Fixture\nfixture-hello = Hello through the app\n",
    )
    .unwrap();
    dir
}

fn asleep(dir: &Path) -> Result<ProcessProvider, String> {
    ProcessProvider::open_asleep(Spec {
        entry_path: &dir.join("plugin"),
        plugin_name: "fixture",
        settings_section: "fixture",
        plugin_dir: dir,
        markup: false,
        grants: Grants {
            settings: vec!["greeting".into()],
            setting_defaults: vec![("greeting".into(), "hi".into())],
            renders_pages: true,
            ..Default::default()
        },
        env: Vec::new(),
    })
}

/// Put a program that does not start in the plugin's place, with the size and the time of
/// the real one, so the app cannot tell.
fn break_unseen(dir: &Path) {
    let exe = dir.join(format!("plugin{}", std::env::consts::EXE_SUFFIX));
    let meta = exe.metadata().unwrap();
    // Beside it and then over it: the one just asked may still be stopping, and a program
    // that runs cannot be written to.
    let broken = dir.join("broken");
    std::fs::write(&broken, vec![0; meta.len() as usize]).unwrap();
    make_executable(&broken);
    let file = std::fs::File::options().write(true).open(&broken).unwrap();
    file.set_modified(meta.modified().unwrap()).unwrap();
    std::fs::rename(&broken, &exe).unwrap();
}

fn shows(rows: &[FfonElement], text: &str) -> bool {
    rows.iter().any(|e| e.as_str() == Some(text))
}

fn save_greeting(value: &str) {
    let path = sicompass_sdk::platform::main_config_path().unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        path,
        serde_json::json!({ "fixture": { "greeting": value } }).to_string(),
    )
    .unwrap();
}

#[test]
fn what_the_list_asks_does_not_start_the_plugin() {
    let _alone = alone();
    let dir = fixture();
    let mut p = asleep(dir.path()).unwrap();
    assert!(p.is_asleep());
    assert_eq!(
        (p.name(), p.display_name().as_str()),
        ("fixture", "Fixture")
    );
    assert_eq!(
        p.dashboard_kind(),
        sicompass_sdk::DashboardKind::Interactive
    );
    assert!(p.supports_config_files());
    assert!(!p.tick());
    p.on_setting_change("greeting", "hello");
    p.set_current_path("/");
    p.commands();
    assert!(!p.visual_here() && !p.trash_here());
    assert!(p.file_of("row").is_none());
    assert!(p.take_timeline_entries().is_empty());
    assert!(p.collect_extended_search_items().is_none());
    p.stop_extended_search();
    p.stop_file_job();
    p.take_file_job();
    p.cleanup();
    assert!(p.is_asleep());
    assert_eq!(p.plugin_pid(), 0);
    assert!(p.take_error().is_none());
}

#[test]
fn going_into_it_starts_it_with_the_settings_of_now() {
    let _alone = alone();
    let dir = fixture();
    save_greeting("before");
    let mut p = asleep(dir.path()).unwrap();
    save_greeting("after");
    p.on_setting_change("greeting", "after");
    assert!(p.is_asleep());
    let rows = p.fetch();
    assert!(shows(&rows, "greeting: after"), "{rows:?}");
    assert!(!p.is_asleep());
    assert_ne!(p.plugin_pid(), 0);
}

#[test]
fn a_path_or_a_command_starts_it_too() {
    let _alone = alone();
    let dir = fixture();
    let mut p = asleep(dir.path()).unwrap();
    p.set_current_path("/docs");
    assert!(!p.is_asleep());
    assert_eq!(p.current_path(), "/docs");

    let mut p = asleep(dir.path()).unwrap();
    assert!(p.execute_command("jump", ""));
    assert_eq!(p.current_path(), "/elsewhere");

    // A dashboard opened on its row in the list, with what only a newer plugin knows.
    let mut p = asleep(dir.path()).unwrap();
    assert!(p.canvas_spec().is_some());
}

#[test]
fn a_link_waiting_for_its_page_starts_the_plugin_that_renders_it() {
    let _alone = alone();
    let dir = fixture();
    let mut p = asleep(dir.path()).unwrap();
    assert!(sicompass_sdk::url_fetcher::renderer_available());
    let url = "https://asleep.example/a";
    assert!(sicompass_sdk::url_fetcher::request_render(url));
    assert!(p.tick());
    assert!(!p.is_asleep());
    p.tick();
    let pages = sicompass_sdk::url_fetcher::take_rendered_where(|u| u == url);
    assert_eq!(pages.len(), 1);
    drop(p);
    assert!(!sicompass_sdk::url_fetcher::renderer_available());
}

/// It is asked once what the list shows, and again only when it is another program or
/// the user reads another language. A program that no longer starts shows which it was.
#[test]
fn it_is_started_to_ask_only_when_it_changed() {
    let _alone = alone();
    let dir = fixture();
    asleep(dir.path()).unwrap();

    break_unseen(dir.path());
    asleep(dir.path()).expect("known, so not started");

    sicompass_sdk::localize::set_locale("nl-BE");
    assert!(asleep(dir.path()).is_err(), "asked again in Dutch");
    sicompass_sdk::localize::set_locale("en-US");
    asleep(dir.path()).expect("still known in English");

    let exe = dir
        .path()
        .join(format!("plugin{}", std::env::consts::EXE_SUFFIX));
    std::fs::remove_file(&exe).unwrap();
    std::fs::write(&exe, b"another program").unwrap();
    assert!(asleep(dir.path()).is_err(), "asked again after an update");
}

#[test]
fn one_that_does_not_start_says_so_each_time_it_is_opened() {
    let _alone = alone();
    let dir = fixture();
    let mut p = asleep(dir.path()).unwrap();
    break_unseen(dir.path());
    for _ in 0..2 {
        assert!(p.fetch().is_empty());
        let why = p.take_error().expect("a reason");
        assert!(why.contains("could not be started"), "{why}");
    }
    assert!(p.is_poisoned() && !p.is_asleep());
}

// ---------------------------------------------------------------------------
// The app
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod tabs {
    use super::*;
    use sicompass::programs;
    use sicompass_ui::app_state::{AppRenderer, Coordinate};
    use sicompass_ui::{handlers, list};
    use std::time::{Duration, Instant};

    const PLUGINS: [&str; 4] = ["arcade", "filebrowser", "notes", "texteditor"];

    /// The plugins this computer's configuration provides, which start unasked.
    fn place_plugins() {
        let root =
            PathBuf::from(std::env::var_os(sicompass_sdk::platform::PLUGIN_PATH_VAR).unwrap());
        for name in PLUGINS {
            let from = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/plugins")
                .join(name);
            let to = root.join(name);
            std::fs::create_dir_all(to.join("locales")).unwrap();
            std::fs::copy(from.join("plugin.json"), to.join("plugin.json")).unwrap();
            for file in std::fs::read_dir(from.join("locales")).unwrap().flatten() {
                std::fs::copy(file.path(), to.join("locales").join(file.file_name())).unwrap();
            }
            if !to.join("plugin").exists() {
                std::fs::copy(example(&format!("plugin_{name}")), to.join("plugin")).unwrap();
                make_executable(&to.join("plugin"));
            }
        }
    }

    /// The plugins that run now, by name, one for each process.
    fn running() -> Vec<String> {
        let me = std::process::id().to_string();
        let root = std::env::var(sicompass_sdk::platform::PLUGIN_PATH_VAR).unwrap();
        let mut names: Vec<String> = std::fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter_map(|p| {
                let stat = std::fs::read_to_string(p.path().join("stat")).ok()?;
                let mut after_name = stat.rsplit_once(") ")?.1.split(' ');
                let (state, parent) = (after_name.next()?, after_name.next()?);
                let exe = std::fs::read_to_string(p.path().join("cmdline")).ok()?;
                let exe = exe.split('\0').next()?.strip_prefix(&root)?.to_owned();
                (state != "Z" && parent == me)
                    .then(|| exe.trim_matches('/').split('/').next().unwrap().to_owned())
            })
            .collect();
        names.sort();
        names
    }

    /// [`running`] once what was let go of had the time to stop.
    fn settled(want: &[&str]) {
        let start = Instant::now();
        while running() != want && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(running(), want);
    }

    /// An app start with these tabs: for each its program, its row numbers below that and
    /// its path.
    fn start(tabs: &[(&str, &[usize], &str)], active: usize) -> AppRenderer {
        sicompass_builtins::register_all();
        place_plugins();
        let saved: Vec<serde_json::Value> = tabs
            .iter()
            .map(|(program, below, path)| {
                let id: Vec<usize> = std::iter::once(0).chain(below.iter().copied()).collect();
                serde_json::json!({ "id": id, "path": path, "program": program })
            })
            .collect();
        let mut r = AppRenderer::new();
        r.hooks = Box::new(sicompass::boot::ProgramsHooks::default());
        let queue = programs::load_programs(&mut r);
        programs::apply_pending_settings(&mut r, &queue, true);
        r.settings_queue = Some(queue);
        let section = serde_json::json!({
            "tabs": serde_json::Value::Array(saved).to_string(),
            "activeTab": active.to_string(),
        });
        programs::apply_tabs_section(&mut r, section.as_object().unwrap());
        list::create_list_current_layer(&mut r);
        r.coordinate = Coordinate::General;
        r
    }

    fn program(r: &AppRenderer) -> &str {
        r.providers[r.current_id.get(0).unwrap()].name()
    }

    #[test]
    fn only_what_the_tabs_are_in_runs() {
        let _alone = alone();
        let mut r = start(
            &[
                ("arcade", &[], "/"),
                ("arcade", &[0], "/"),
                ("notes", &[0], "/"),
                ("notes", &[], "/"),
            ],
            0,
        );
        // Every program is in the list of every tab.
        for name in PLUGINS {
            assert!(r.providers.iter().any(|p| p.name() == name), "{name}");
        }
        settled(&["arcade", "notes"]);

        // And those tabs are where they were.
        r.switch_to_tab(1);
        assert_eq!((program(&r), r.current_id.depth()), ("arcade", 2));
        r.switch_to_tab(2);
        assert_eq!((program(&r), r.current_id.depth()), ("notes", 2));

        // Frames go by without starting any.
        for tab in 0..4 {
            r.switch_to_tab(tab);
            sicompass::events::run_provider_ticks(&mut r);
            list::create_list_current_layer(&mut r);
        }
        settled(&["arcade", "notes"]);
    }

    #[test]
    fn a_new_tab_starts_the_one_it_is_in_and_closing_it_stops_that() {
        let _alone = alone();
        let mut r = start(&[("filebrowser", &[0], "/")], 0);
        settled(&["filebrowser"]);
        handlers::handle_tab_new(&mut r);
        assert_eq!((program(&r), r.current_id.depth()), ("filebrowser", 2));
        settled(&["filebrowser", "filebrowser"]);

        handlers::handle_tab_close(&mut r);
        handlers::handle_enter_confirm_close_tab(&mut r);
        assert_eq!(r.tabs.len(), 1);
        settled(&["filebrowser"]);
    }

    #[test]
    fn right_opens_one_and_it_runs_until_the_tab_is_gone() {
        let _alone = alone();
        let mut r = start(&[("texteditor", &[], "/")], 0);
        settled(&[]);
        handlers::handle_right(&mut r);
        assert_eq!((program(&r), r.current_id.depth()), ("texteditor", 2));
        settled(&["texteditor"]);
        handlers::handle_left(&mut r);
        assert_eq!(r.current_id.depth(), 1);
        settled(&["texteditor"]);
        drop(r);
        settled(&[]);
    }

    #[test]
    fn ctrl_f_on_the_list_of_programs_finds_what_is_in_all_of_them() {
        let _alone = alone();
        let mut r = start(&[("notes", &[], "/")], 0);
        handlers::handle_ctrl_f(&mut r);
        let play = sicompass_sdk::localize::t("arcade-play");
        assert!(
            r.total_list.iter().any(|row| row.label.contains(&play)),
            "{play} in {:?}",
            r.total_list.iter().map(|i| &i.label).collect::<Vec<_>>()
        );
        settled(&PLUGINS);
    }
}
