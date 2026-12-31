//! `ProcessProvider` against real plugin processes: `examples/process_fixture.rs`,
//! `examples/process_fixture_future.rs` and `examples/process_fixture_old.rs`,
//! which `cargo test` builds.
//!
//! Each test installs the fixture into a plugin directory of its own (its
//! executable, `plugin.json`, `locales/`) and drives it through the `Provider`
//! trait, the way the app does.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sicompass::plugin_host::Grants;
use sicompass::plugin_host::{ProcessProvider, Spec};
use sicompass_sdk::canvas::{CanvasEvent, CanvasFrame, CanvasInput};
use sicompass_sdk::{DashboardKey, DashboardKeysym, FfonElement, Provider, TimelineEntry};

include!("support/examples.rs");

/// `target/<profile>/examples/<name>`, building it when `cargo test --test
/// process_plugin` did not.
fn example(name: &str) -> PathBuf {
    let profile = profile_dir();
    let path = profile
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

/// A plugin directory holding `example` as its `plugin` executable.
fn install(example_name: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("plugin{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example(example_name), &exe).unwrap();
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

fn grants(storage: Option<&Path>) -> Grants {
    Grants {
        settings: vec!["greeting".into()],
        setting_defaults: vec![("greeting".into(), "hi".into())],
        service_tier: Some("acme/pro".into()),
        storage_dir: storage.map(Path::to_path_buf),
        renders_pages: true,
    }
}

fn open_in(dir: &Path, grants: Grants) -> Result<ProcessProvider, String> {
    // Never the user's own trash or browser, whatever the fixture asks for.
    sicompass::plugin_host::desktop::_set_test_mode(true);
    ProcessProvider::open(Spec {
        entry_path: &dir.join("plugin"),
        plugin_name: "fixture",
        settings_section: "fixture",
        plugin_dir: dir,
        markup: false,
        grants,
        env: Vec::new(),
    })
}

fn texts(elements: &[FfonElement]) -> Vec<String> {
    elements
        .iter()
        .filter_map(|e| e.as_str().map(str::to_owned))
        .collect()
}

/// Whether a process is still there.
#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        // A zombie has exited; only its parent has not looked yet.
        Ok(stat) => !stat.contains(") Z "),
        Err(_) => false,
    }
}

#[cfg(target_os = "linux")]
fn gone_within(pid: u32, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

#[test]
fn a_plugin_process_is_a_provider() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();

    // `describe` and `fetch` translated through the app's bundles, which
    // loaded the plugin's own locales.
    assert_eq!(p.display_name(), "Fixture");
    let rows = texts(&p.fetch());
    assert_eq!(rows[0], "Hello through the app");
    // The declared setting's default arrived with `init`.
    assert_eq!(rows[1], "greeting: hi");

    p.on_setting_change("greeting", "hey");
    p.on_setting_change("emailPassword", "secret");
    assert_eq!(texts(&p.fetch())[1], "greeting: hey");

    // Navigation keeps the path, and the poll after it answers for the new level.
    assert!(p.at_root());
    p.push_path("a");
    assert_eq!(p.current_path(), "/a");
    assert!(!p.at_root());
    p.pop_path();
    assert_eq!(p.current_path(), "/");

    // A command that moves the plugin is noticed straight away.
    assert!(p.execute_command("jump", ""));
    assert_eq!(p.current_path(), "/elsewhere");

    // stdout is not the channel.
    assert!(p.execute_command("print", ""));
    assert_eq!(texts(&p.fetch()).len(), 4);
    assert!(p.take_error().is_none());
    p.cleanup();
}

#[test]
fn a_token_only_for_its_own_service() {
    sicompass_sdk::license::register_token_source(|tier| Some(format!("token-for-{tier}")));
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    p.execute_command("token", "acme/pro");
    assert_eq!(texts(&p.fetch())[2], "note: token-for-acme/pro");
    p.execute_command("token", "friendlyflow/cloud");
    assert_eq!(texts(&p.fetch())[2], "note: none");
}

#[test]
fn its_storage_folder_is_created_and_handed_over() {
    let dir = install("process_fixture");
    let data = tempfile::tempdir().unwrap();
    let storage = data.path().join("fixture");
    let mut p = open_in(dir.path(), grants(Some(&storage))).unwrap();
    assert!(storage.is_dir());
    assert_eq!(
        texts(&p.fetch())[3],
        format!("storage: {}", storage.display())
    );
    p.execute_command("write-storage", "kept");
    assert_eq!(
        std::fs::read_to_string(storage.join("written.txt")).unwrap(),
        "kept"
    );
}

#[test]
fn config_timeline_and_dashboard_cross_whole() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();

    let cfg = dir.path().join("cfg.txt");
    std::fs::write(&cfg, "loaded").unwrap();
    assert!(p.load_config(&cfg));
    assert_eq!(texts(&p.fetch())[2], "note: loaded");
    assert!(p.save_config(&cfg));
    assert_eq!(std::fs::read_to_string(&cfg).unwrap(), "saved loaded");

    p.execute_command("edit", "x");
    let entries = p.take_timeline_entries();
    assert_eq!(entries.len(), 1);
    let mut error = String::new();
    sicompass_sdk::block_on(p.undo(&entries[0], &mut error));
    assert!(error.is_empty(), "{error}");
    assert_eq!(texts(&p.fetch())[2], "note: undid edit x");
    match &entries[0] {
        TimelineEntry::ProviderOp { payload, .. } => {
            assert_eq!(payload, &FfonElement::new_str("x"))
        }
        other => panic!("{other:?}"),
    }

    p.dashboard_key(DashboardKey {
        keysym: DashboardKeysym::Char('a'),
        ctrl: false,
        shift: false,
        alt: false,
    });
    let frame = p.dashboard_render(10, 2);
    assert_eq!((frame.cols, frame.rows, frame.cells.len()), (10, 2, 20));
    let first: String = frame.cells[..6].iter().map(|c| c.ch).collect();
    assert_eq!(first, "keys 1");
    assert_eq!(frame.cursor, Some((0, 0)));
}

#[test]
fn pages_are_rendered_for_the_links_that_asked() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(sicompass_sdk::url_fetcher::renderer_available());
    let wanted = |u: &str| u.contains("process-plugin-test");
    sicompass_sdk::url_fetcher::request_render("https://process-plugin-test.example/a");
    sicompass_sdk::url_fetcher::request_render("https://process-plugin-test.example/decline");
    // One tick asks; the plugin finishes in the poll that follows.
    p.tick();
    p.tick();
    let mut got = sicompass_sdk::url_fetcher::take_rendered_where(wanted);
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(
        got[0].1,
        vec![FfonElement::new_str(
            "rendered https://process-plugin-test.example/a"
        )]
    );
    assert_eq!(
        got[1].1,
        vec![FfonElement::new_str(
            "https://process-plugin-test.example/decline could not be rendered"
        )]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn the_tab_switcher_sees_its_program_and_letting_go_stops_both() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.execute_command("spawn-child", ""));
    p.tick();
    let shell = p.process_id().expect("the child it runs");
    let plugin = p.plugin_pid();
    assert_ne!(shell, plugin);
    assert!(alive(shell) && alive(plugin));
    // A tab closed without `cleanup`: the plugin cleans up on its own.
    drop(p);
    assert!(
        gone_within(plugin, Duration::from_secs(5)),
        "the plugin exited"
    );
    assert!(
        gone_within(shell, Duration::from_secs(5)),
        "its child was stopped"
    );
}

#[test]
fn a_panic_disables_the_plugin_and_says_so_once() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.execute_command("boom", ""));
    let err = p.take_error().expect("an error row");
    assert!(err.contains("panicked"), "{err}");
    assert!(err.contains("the fixture was told to panic"), "{err}");
    assert!(p.is_poisoned());
    assert!(p.fetch().is_empty());
    p.tick();
    assert_eq!(p.take_error(), None, "once, not every frame");
}

#[test]
fn a_hung_plugin_is_stopped_at_the_deadline() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    p.set_call_deadline(Some(Duration::from_millis(300)));
    let start = Instant::now();
    assert!(!p.execute_command("hang", ""));
    assert!(start.elapsed() < Duration::from_secs(5));
    let err = p.take_error().expect("an error row");
    assert!(err.contains("took too long"), "{err}");
    assert!(p.is_poisoned());
    #[cfg(target_os = "linux")]
    assert!(gone_within(p.plugin_pid(), Duration::from_secs(2)));
}

#[test]
fn a_plugin_from_a_newer_protocol_is_refused_with_a_reason() {
    let dir = install("process_fixture_future");
    let err = open_in(dir.path(), grants(None)).err().expect("refused");
    assert!(err.contains("protocol 99.0"), "{err}");
    assert!(err.contains("update it from the Store"), "{err}");
}

/// A plugin that speaks 1.1 is asked whether a row can be added, and its
/// answer is the provider's.
#[test]
fn a_current_plugin_is_asked_whether_a_row_can_be_added() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert_eq!(p.cannot_add_here(), None);
    p.set_current_path("/full");
    assert_eq!(
        p.cannot_add_here().as_deref(),
        Some("nothing fits in /full")
    );
    assert!(!p.is_poisoned());
}

/// A 1.0 plugin cannot read that question and would exit on it, so it is
/// never asked: the user may try, and the create says why on Enter.
#[test]
fn a_plugin_from_before_1_1_is_not_asked_and_keeps_running() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert_eq!(p.cannot_add_here(), None);
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin that speaks 1.2 says whether scroll mode may fetch ahead, and
/// one that keeps the SDK's default lets it.
#[test]
fn a_current_plugin_is_asked_whether_scroll_mode_may_fetch_ahead() {
    let dir = install("process_fixture");
    let p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.allows_scroll_prefetch());
    assert!(!p.is_poisoned());
}

/// A plugin from before 1.2 is never asked, and could not have said no, so
/// scroll mode fetches nothing ahead from it.
#[test]
fn a_plugin_from_before_1_2_is_not_asked_and_is_not_fetched_ahead() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.allows_scroll_prefetch());
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin that speaks 1.3 walks on its own thread, and the host hands what
/// it found over batch by batch until the walk is over.
#[test]
fn a_current_plugin_runs_an_extended_search() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    p.set_current_path("/docs");
    assert!(p.start_extended_search());
    let mut found = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let progress = p.take_extended_search_items();
        found.extend(progress.items);
        if progress.done {
            assert!(!progress.cut_short, "it saw everything");
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the walk never ended");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let paths: Vec<_> = found.iter().map(|i| i.nav_path.as_str()).collect();
    assert_eq!(paths, ["/docs/sub/deep", "/docs/sub/deeper"]);
    assert_eq!(found[0].label, "- deep");
    assert_eq!(found[0].breadcrumb, "sub > ");
    p.stop_extended_search();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin from before 1.3 would exit on the walk's requests, so it is never
/// sent them: there is no walk, and Ctrl+F searches what is loaded.
#[test]
fn a_plugin_from_before_1_3_is_not_asked_to_search() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.start_extended_search());
    assert_eq!(
        p.take_extended_search_items(),
        sicompass_sdk::ExtendedSearchProgress::default()
    );
    p.stop_extended_search();
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin that speaks 1.4 says what a line can be written from.
#[test]
fn a_current_plugin_is_asked_what_a_line_is_written_from() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    p.set_current_path("/docs");
    let c = p.completions();
    assert_eq!(c.words[0].data, "echo");
    assert_eq!(c.lines[0].data, "ls /docs");
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin from before 1.4 would exit on that request, so it is never sent
/// it, and has nothing to offer.
#[test]
fn a_plugin_from_before_1_4_is_not_asked_what_a_line_is_written_from() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert_eq!(
        p.completions(),
        sicompass_sdk::provider::Completions::default()
    );
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

// ---- Many rows at once (protocol 1.9) -----------------------------------------

#[test]
fn a_current_plugin_does_one_thing_to_many_rows() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.visual_here(), "it says where");
    p.set_current_path("/docs");
    assert!(p.visual_here());
    p.visual_begin().unwrap();
    let rows = [FfonElement::new_str("a"), FfonElement::new_obj("b")];
    p.paste_rows("x", &rows).unwrap();
    p.visual_end().unwrap();
    assert!(texts(&p.fetch()).contains(&"note: begin 2 after x end".to_owned()));
    p.set_current_path("/full");
    assert_eq!(p.visual_end(), Err("nothing fits in /full".into()));
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

#[test]
fn a_current_plugin_moves_files_on_a_thread_of_its_own() {
    use sicompass_sdk::file_job::{FileJob, FileStep};
    let dir = install("process_fixture");
    let (files, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = |n: &str| files.path().join(n).to_string_lossy().into_owned();
    // More than one message can hold when they are put back, 4 MiB each.
    for n in 0..20 {
        std::fs::write(at(&n.to_string()), vec![b'x'; 4 << 20]).unwrap();
    }
    let mut p = open_in(dir.path(), grants(Some(bin.path()))).unwrap();
    let mut run = |steps: Vec<FileStep>| {
        assert!(p.start_file_job(FileJob { steps }));
        let (mut done, mut failed) = (Vec::new(), Vec::new());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let progress = p.take_file_job();
            done.extend(progress.done);
            failed.extend(progress.failed);
            if progress.ended {
                break;
            }
            assert!(Instant::now() < deadline, "the job never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!p.is_poisoned(), "{:?}", p.take_error());
        (done, failed)
    };

    let (done, failed) = run((0..20)
        .map(|n| FileStep::Trash {
            path: at(&n.to_string()),
        })
        .chain([FileStep::Trash { path: at("gone") }])
        .collect());
    assert_eq!((done.len(), failed.len()), (20, 1));
    assert_eq!(std::fs::read_dir(files.path()).unwrap().count(), 0);

    let (back, failed) = run(done
        .into_iter()
        .map(|d| FileStep::Restore {
            side_effect: d.side_effect,
        })
        .collect());
    assert_eq!((back.len(), failed.len()), (20, 0));
    assert_eq!(std::fs::metadata(at("7")).unwrap().len(), 4 << 20);

    let (done, _) = run(vec![FileStep::Copy {
        from: at("7"),
        to: at("copy"),
    }]);
    assert_eq!(done.len(), 1);
    assert_eq!(std::fs::read_dir(files.path()).unwrap().count(), 21);
}

/// A plugin from before 1.9 would exit on these requests, so it is never sent
/// them: it has no visual mode and no file jobs.
#[test]
fn a_plugin_from_before_1_9_is_not_asked_about_many_rows() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.visual_here());
    assert_eq!(p.visual_begin(), Ok(()));
    assert_eq!(p.visual_end(), Ok(()));
    assert!(p.paste_rows("", &[]).is_err());
    assert!(!p.start_file_job(Default::default()));
    assert!(p.take_file_job().ended);
    p.stop_file_job();
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

// ---- Trash mode (protocol 1.10) -------------------------------------------------

#[test]
fn a_current_plugin_shows_the_trash_and_says_where_a_row_is() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.trash_here(), "it says where");
    p.set_current_path("/trash");
    assert!(p.trash_here());
    // It asks the app what the trash holds, which in a test is never the user's.
    assert_eq!(p.file_of("no file is called this"), None);
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin from before 1.10 would exit on these requests.
#[test]
fn a_plugin_from_before_1_10_is_not_asked_about_the_trash() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(!p.trash_here());
    assert_eq!(p.file_of("a"), None);
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin that dies takes its job with it, and nobody waits for it.
#[test]
fn a_job_of_a_plugin_that_is_gone_has_ended() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    p.execute_command("boom", "");
    assert!(p.is_poisoned());
    assert!(p.take_file_job().ended);
    assert!(!p.visual_here());
    assert!(p.visual_end().is_err());
}

// ---- The canvas (protocol 1.6) -------------------------------------------------

fn canvas_input(dt_ms: u32, events: Vec<CanvasEvent>) -> CanvasInput {
    CanvasInput {
        width: 320.0,
        height: 180.0,
        px_per_unit: 4.0,
        dt_ms,
        now_ms: 0,
        events,
        held: Vec::new(),
        palette: None,
        reduce_motion: false,
        focused: true,
    }
}

fn key_down(key: DashboardKeysym) -> CanvasEvent {
    CanvasEvent::KeyDown {
        key,
        ctrl: false,
        shift: false,
        alt: false,
        repeat: false,
    }
}

/// Ask for frames 16 ms apart, the way the app does, until one comes.
fn next_canvas_frame(p: &mut ProcessProvider, first: CanvasInput) -> CanvasFrame {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut input = first;
    loop {
        if let Some(frame) = p.canvas_frame(input) {
            return frame;
        }
        assert!(Instant::now() < deadline, "no frame came");
        std::thread::sleep(Duration::from_millis(16));
        input = canvas_input(16, Vec::new());
    }
}

/// A plugin that speaks 1.6 describes its canvas and draws its frames, with
/// everything that happened in between.
#[test]
fn a_canvas_and_its_frames_cross_whole() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    let spec = p.canvas_spec().expect("a canvas");
    assert_eq!(spec.description, "fixture canvas");
    assert_eq!(spec.sprites.len(), 2, "its own picture is kept");
    let frame = next_canvas_frame(
        &mut p,
        canvas_input(
            0,
            vec![
                key_down(DashboardKeysym::Left),
                key_down(DashboardKeysym::Right),
            ],
        ),
    );
    assert_eq!(frame.ops.len(), 2);
    assert_eq!(frame.description.as_deref(), Some("frame 1 keys 2 dt 0"));
    assert!(!frame.idle);
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A plugin from before 1.6 would exit on the request, so it is never asked,
/// and keeps its cell grid.
#[test]
fn a_plugin_from_before_1_6_is_not_asked_for_a_canvas() {
    let dir = install("process_fixture_old");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.canvas_spec().is_none());
    p.tick();
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A frame the plugin is slow to draw does not hold up the window: the app
/// keeps the last one on screen, and what happens meanwhile reaches the plugin
/// with the next frame, with all the time that went by.
#[test]
fn a_slow_frame_does_not_hold_up_the_window() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.execute_command("canvas-slow", ""));
    p.canvas_spec().unwrap();

    let asked = Instant::now();
    assert!(p.canvas_frame(canvas_input(0, Vec::new())).is_none());
    assert!(
        asked.elapsed() < Duration::from_millis(150),
        "{:?}",
        asked.elapsed()
    );
    // While it draws: a key, and a poll that does not wait.
    let started = Instant::now();
    assert!(p.tick());
    assert!(
        p.canvas_frame(canvas_input(16, vec![key_down(DashboardKeysym::Up)]))
            .is_none()
    );
    assert!(
        started.elapsed() < Duration::from_millis(150),
        "{:?}",
        started.elapsed()
    );

    let first = next_canvas_frame(&mut p, canvas_input(16, Vec::new()));
    assert_eq!(first.description.as_deref(), Some("frame 1 keys 0 dt 0"));
    // The key and the time since went with the next.
    let second = next_canvas_frame(&mut p, canvas_input(16, Vec::new()));
    let words = second.description.unwrap();
    assert!(words.starts_with("frame 2 keys 1 dt "), "{words}");
    let dt: u32 = words.rsplit(' ').next().unwrap().parse().unwrap();
    assert!(dt >= 32, "the time it was drawing is not lost: {dt}");
    assert!(!p.is_poisoned(), "{:?}", p.take_error());
}

/// A paused game's idle frame is not taken at its word while something it has
/// not seen is still to be sent: the app goes on asking until it has seen it.
#[test]
fn an_idle_frame_waits_for_what_came_while_it_was_drawn() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.execute_command("canvas-slow", ""));
    p.canvas_spec().unwrap();
    // Escape pauses it, and a key comes while that frame is drawn.
    assert!(
        p.canvas_frame(canvas_input(0, vec![key_down(DashboardKeysym::Escape)]))
            .is_none()
    );
    assert!(
        p.canvas_frame(canvas_input(16, vec![key_down(DashboardKeysym::Up)]))
            .is_none()
    );
    let paused = next_canvas_frame(&mut p, canvas_input(16, Vec::new()));
    assert!(!paused.idle, "the key after it has still to go");
    let after = next_canvas_frame(&mut p, canvas_input(16, Vec::new()));
    assert!(after.idle);
    assert!(after.description.unwrap().starts_with("frame 2 keys 2"));
}

/// A canvas may show only the plugin's own assets.
#[test]
fn another_plugins_asset_is_left_out_of_a_canvas_and_said() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    assert!(p.execute_command("canvas-foreign", ""));
    let spec = p.canvas_spec().unwrap();
    assert_eq!(spec.sprites.len(), 1);
    assert_eq!(spec.sprites[0].id, 1);
    let error = p.take_error().expect("the refusal is said");
    assert!(error.contains("asset:someone-else/dot.png"), "{error}");
    assert!(!p.is_poisoned());
}

/// A plugin that never finishes a frame cannot keep the user on its canvas:
/// leaving waits a little, then stops it.
#[test]
fn leaving_a_hung_canvas_stops_the_plugin() {
    let dir = install("process_fixture");
    let mut p = open_in(dir.path(), grants(None)).unwrap();
    let pid = p.plugin_pid();
    assert!(p.execute_command("canvas-hang", ""));
    p.canvas_spec().unwrap();
    assert!(p.canvas_frame(canvas_input(0, Vec::new())).is_none());
    let left = Instant::now();
    p.leave_dashboard();
    assert!(
        left.elapsed() < Duration::from_secs(8),
        "{:?}",
        left.elapsed()
    );
    assert!(p.is_poisoned());
    let error = p.take_error().unwrap();
    assert!(error.contains("stopped answering"), "{error}");
    #[cfg(target_os = "linux")]
    assert!(gone_within(pid, Duration::from_secs(5)));
    let _ = pid;
    // And the canvas leaves rather than wait on it.
    assert!(p.canvas_frame(canvas_input(16, Vec::new())).unwrap().leave);
}

#[test]
fn a_missing_executable_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let err = open_in(dir.path(), grants(None)).err().expect("refused");
    assert!(err.contains("cannot start"), "{err}");
}

/// A real plugin, by hand: `SICOMPASS_TEST_PLUGIN=<plugin dir> cargo test -p
/// sicompass --test process_plugin -- --ignored a_real_plugin`, where the
/// directory holds its `plugin.json`, executable, `assets/` and `locales/`
/// (an unpacked release, or a checkout with the built executable copied in).
/// It must start, describe itself, fetch its root and stop again, without an
/// error row.
#[test]
#[ignore = "needs SICOMPASS_TEST_PLUGIN"]
fn a_real_plugin_starts_fetches_and_stops() {
    let dir = PathBuf::from(std::env::var("SICOMPASS_TEST_PLUGIN").expect("SICOMPASS_TEST_PLUGIN"));
    let m = sicompass::plugin_manifest::parse_manifest(
        &std::fs::read_to_string(dir.join("plugin.json")).unwrap(),
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let grants = Grants {
        settings: m.settings.iter().map(|s| s.key.clone()).collect(),
        // As `plugin_manifest::grants_for` builds them for the app.
        setting_defaults: m
            .settings
            .iter()
            .filter(|s| !s.default.is_empty())
            .map(|s| {
                (
                    s.key.clone(),
                    sicompass::plugin_manifest::expand_home(&s.default),
                )
            })
            .collect(),
        storage_dir: m.permissions.storage.then(|| data.path().join(&m.name)),
        service_tier: m.service.as_ref().map(|s| s.tier.clone()),
        renders_pages: m.renders_pages,
    };
    let mut p = ProcessProvider::open(Spec {
        entry_path: &dir.join(&m.entry),
        plugin_name: &m.name,
        settings_section: &m.display_name,
        plugin_dir: &dir,
        markup: false,
        grants,
        env: Vec::new(),
    })
    .unwrap();
    println!("{} ({})", p.display_name(), p.name());
    let root = p.fetch();
    for e in &root {
        println!(
            "  {}",
            e.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{e:?}"))
        );
    }
    assert!(!root.is_empty(), "an empty root");
    p.tick();
    assert_eq!(p.take_error(), None);
    let pid = p.plugin_pid();
    p.cleanup();
    drop(p);
    #[cfg(target_os = "linux")]
    assert!(gone_within(pid, Duration::from_secs(5)));
    let _ = pid;
}
