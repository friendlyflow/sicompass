// Release builds on Windows link against the "windows" subsystem so launching
// sicompass does not also open a console window behind it. Debug builds keep
// the console, because that is where panics and `RUST_LOG` output go during
// development. The release-build consequence is that `eprintln!` and the
// `--check` report have nowhere to appear, which is why `--check` also writes
// itself to the rolling log in `platform::log_dir()`.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

// All modules are declared in lib.rs; the binary just re-uses them.
use sicompass::boot;
use sicompass::dev_plugins;
use sicompass::render;
use sicompass::start_menu;
use std::process;
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

/// GitHub owner/repo for the self-update check. Derived from the
/// `repository = "https://github.com/<owner>/<repo>"` URL in
/// `src/Cargo.toml` (kept here as a literal so the updater
/// thread doesn't need to parse Cargo metadata at runtime).
const GITHUB_OWNER: &str = "friendlyflow";
const GITHUB_REPO: &str = "sicompass";

fn main() {
    // First of all, while this is the only thread.
    // SAFETY: no other thread exists yet.
    unsafe { sicompass::child_env::keep_library_path_to_ourselves() };

    // A debug build runs the plugins built in the checkouts beside this one,
    // not the Store's copies. First, while this is the only thread: it sets
    // an environment variable. See `dev_plugins`.
    // SAFETY: no other thread exists yet.
    let dev_plugins = unsafe { dev_plugins::use_sibling_checkouts() };

    // Register all built-in providers with the SDK factory and manifest registries.
    // Must happen before load_programs() so create_provider_by_name() resolves them.
    sicompass_builtins::register_all();

    // Video. After the providers, before the window.
    sicompass::video_ffmpeg::register();

    // No working-directory fixup here, and no resource-root probe: shaders, fonts
    // and every provider asset are compiled into the binary, so there is no runtime
    // resource tree to find. `register_all()` above is what publishes the assets,
    // which is why it comes first.

    // Set up dual logging: always write debug to a log file, optionally stderr via RUST_LOG.
    let log_dir =
        sicompass_sdk::platform::log_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    sicompass_sdk::platform::make_dirs(&log_dir);
    let file_appender = tracing_appender::rolling::daily(&log_dir, "sicompass.log");
    let file_layer = fmt::layer()
        .with_writer(file_appender)
        .with_ansi(false)
        .with_filter(EnvFilter::new("debug"));
    let stderr_layer = fmt::layer().with_filter(EnvFilter::from_default_env());
    tracing_subscriber::registry()
        .with(file_layer)
        .with(stderr_layer)
        .init();

    match dev_plugins {
        Some(Ok(names)) => tracing::info!(
            "debug build: plugins from their checkouts' target/debug: {}",
            names.join(", ")
        ),
        Some(Err(e)) => tracing::warn!("debug build: no plugins from the checkouts: {e}"),
        None => {}
    }

    if std::env::args().any(|a| a == "--check") {
        process::exit(render::check_runtime_files(
            "sicompass",
            env!("CARGO_PKG_VERSION"),
        ));
    }

    // Make sure this install has a Start Menu entry (Windows, non-MSI installs
    // only). Runs on its own thread and never blocks startup. Placed after the
    // `--check` exit above so the diagnostic stays a pure read.
    start_menu::spawn_registration();

    // The renderer has no HTTP client of its own, so give it ours before any
    // `<link>` can be followed. See `boot::register_http_client`.
    boot::register_http_client();

    // ---- Background update check -----------------------------------------
    // The app's own update and the plugins', in one message (`updates`).
    // Spawned before the window so the check runs concurrently with window
    // and Vulkan setup. Anything that fails (no network, no release) is
    // logged and swallowed: startup never blocks.
    let update_state = read_auto_update_check_setting().then(|| {
        let state = sicompass::updates::SharedUpdates::default();
        let state_for_thread = std::sync::Arc::clone(&state);
        let app_checker = sicompass::updates::looks_for_app_update().then(|| {
            let app_version = sicompass_updater::parse_version(env!("CARGO_PKG_VERSION"))
                .unwrap_or_else(|_| semver::Version::new(0, 0, 0));
            sicompass_updater::UpdateChecker::new(app_version, GITHUB_OWNER, GITHUB_REPO)
        });
        let _ = std::thread::Builder::new()
            .name("sicompass-updater".into())
            .spawn(move || sicompass::updates::check(&state_for_thread, app_checker));
        state
    });

    let hooks = boot::ProgramsHooks {
        update_state,
        shared_accessibility: sicompass::programs::session_accessibility(),
        buffers_dir: boot::buffers_dir(),
        ..Default::default()
    };
    match boot::app_state(hooks) {
        Ok(mut app) => app.run(),
        Err(e) => {
            eprintln!("sicompass: {e}");
            process::exit(1);
        }
    }
}

/// Read `sicompass.autoUpdateCheck` from settings.json. Defaults to `true`
/// when the file or key is absent so updates work out of the box; users
/// can disable via the settings UI checkbox.
fn read_auto_update_check_setting() -> bool {
    let Some(path) = sicompass_sdk::platform::main_config_path() else {
        return true;
    };
    let Ok(data) = std::fs::read_to_string(&path) else {
        return true;
    };
    let Ok(root) = serde_json::from_str::<serde_json::Value>(&data) else {
        return true;
    };
    root.get("sicompass")
        .and_then(|v| v.as_object())
        .and_then(|sc| sc.get("autoUpdateCheck"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}
