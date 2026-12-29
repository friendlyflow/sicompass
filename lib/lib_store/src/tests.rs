//! The Store against a local HTTP server serving a signed store list and
//! signed releases, the way GitHub does.
//!
//! wiremock needs an async runtime to start and program the server, while the
//! Store downloads with blocking reqwest on its own threads. So each test owns
//! a runtime used only for the server, and drives the
//! provider from plain synchronous code.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sicompass_sdk::package::{self, RELEASE_FILE, ReleaseInfo, SIGNATURE_FILE};
use sicompass_sdk::plugin_manifest::parse_manifest;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const REPO: &str = "friendlyflow/demo-plugin-sicompass";

struct Keys {
    store_secret: String,
    store_public: String,
    plugin_secret: String,
    plugin_public: String,
}

fn keys() -> Keys {
    let (store_secret, store_public) = package::generate_keypair().unwrap();
    let (plugin_secret, plugin_public) = package::generate_keypair().unwrap();
    Keys {
        store_secret,
        store_public,
        plugin_secret,
        plugin_public,
    }
}

/// A signed release: `release.json`, `release.json.sig` and this platform's
/// archive.
struct Release {
    json: Vec<u8>,
    sig: String,
    archive: Vec<u8>,
}

fn plugin_json(version: &str, permissions: &str, min_app: &str) -> String {
    plugin_json_with(version, permissions, min_app, "")
}

/// `extra` is more top-level fields, each starting with a comma.
fn plugin_json_with(version: &str, permissions: &str, min_app: &str, extra: &str) -> String {
    format!(
        r#"{{ "name": "demo", "displayName": "demo", "type": "process", "entry": "plugin",
             "version": "{version}", "minAppVersion": "{min_app}",
             "permissions": {{ {permissions} }} {extra} }}"#
    )
}

/// What the tests' fake programs contain.
const PROGRAM: &[u8] = b"a program, not really";

/// Build and sign a release of `demo`. `archived_manifest` is what goes into
/// the archive, when it should differ from the one `release.json` describes.
/// It is built for this platform only.
fn release_with(keys: &Keys, manifest: &str, archived_manifest: Option<&str>) -> Release {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("plugin.json"),
        archived_manifest.unwrap_or(manifest),
    )
    .unwrap();
    let m = parse_manifest(manifest).unwrap();
    let files = package::collect_files(dir.path(), &m).unwrap();
    let archive =
        package::build_process_archive(dir.path(), &files, &m, this_target(), PROGRAM).unwrap();
    let info = ReleaseInfo::new_process(
        &m,
        &std::collections::BTreeMap::from([(this_target().to_owned(), archive.clone())]),
    )
    .unwrap();
    let json = serde_json::to_vec_pretty(&info).unwrap();
    let sig = package::sign(&json, &keys.plugin_secret).unwrap();
    Release { json, sig, archive }
}

/// A release of `demo` as a plugin process, with a fake build for each of
/// `targets`, and the archive for this platform when it is among them.
struct ProcessRelease {
    json: Vec<u8>,
    sig: String,
    archives: Vec<(String, Vec<u8>)>,
}

fn process_release(
    keys: &Keys,
    version: &str,
    permissions: &str,
    targets: &[&str],
) -> ProcessRelease {
    let manifest = format!(
        r#"{{ "name": "demo", "displayName": "demo", "type": "process", "entry": "plugin",
             "version": "{version}", "permissions": {{ {permissions} }} }}"#
    );
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("plugin.json"), &manifest).unwrap();
    let m = parse_manifest(&manifest).unwrap();
    let files = package::collect_files(dir.path(), &m).unwrap();
    let mut archives = std::collections::BTreeMap::new();
    for t in targets {
        let exe = format!("a build for {t}").into_bytes();
        archives.insert(
            (*t).to_owned(),
            package::build_process_archive(dir.path(), &files, &m, t, &exe).unwrap(),
        );
    }
    let info = ReleaseInfo::new_process(&m, &archives).unwrap();
    let json = serde_json::to_vec_pretty(&info).unwrap();
    let sig = package::sign(&json, &keys.plugin_secret).unwrap();
    ProcessRelease {
        json,
        sig,
        archives: archives.into_iter().collect(),
    }
}

impl Server {
    fn serve_process_release(&self, r: &ProcessRelease) {
        let at = |file: &str| format!("/{REPO}/releases/latest/download/{file}");
        self.serve(&at(RELEASE_FILE), r.json.clone());
        self.serve(&at(SIGNATURE_FILE), r.sig.clone().into_bytes());
        for (target, archive) in &r.archives {
            self.serve(&at(&package::archive_file(target)), archive.clone());
        }
    }
}

fn this_target() -> &'static str {
    sicompass_sdk::plugin_abi::plugin_target().expect("the tests run where plugins do")
}

fn release(keys: &Keys, version: &str, permissions: &str) -> Release {
    release_with(keys, &plugin_json(version, permissions, "0.1.0"), None)
}

struct Server {
    rt: tokio::runtime::Runtime,
    server: MockServer,
}

impl Server {
    fn start() -> Self {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let server = rt.block_on(MockServer::start());
        Server { rt, server }
    }

    fn uri(&self) -> String {
        self.server.uri()
    }

    fn serve(&self, at: &str, body: Vec<u8>) {
        self.rt.block_on(
            Mock::given(method("GET"))
                .and(path(at))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
                .mount(&self.server),
        );
    }

    fn reset(&self) {
        self.rt.block_on(self.server.reset());
    }

    /// A store list offering `demo`, signed by `signer`.
    fn serve_store(&self, keys: &Keys, signer: &str, revoked: &[&str]) {
        self.serve_store_with(keys, signer, revoked, None);
    }

    /// A store list offering `demo` frozen at release `tag`.
    fn serve_frozen_store(&self, keys: &Keys, tag: &str) {
        self.serve_store_with(keys, &keys.store_secret, &[], Some(tag));
    }

    fn serve_store_with(&self, keys: &Keys, signer: &str, revoked: &[&str], frozen: Option<&str>) {
        let mut store = serde_json::json!({
            "version": 1,
            "tiers": {},
            "plugins": [{
                "name": "demo",
                "repo": REPO,
                "pubkey": keys.plugin_public,
                "category": "examples",
                "revoked": revoked,
            }]
        });
        if let Some(tag) = frozen {
            store["plugins"][0]["frozen"] = serde_json::json!(tag);
        }
        let json = serde_json::to_vec_pretty(&store).unwrap();
        let sig = package::sign(&json, signer).unwrap();
        self.serve("/store/store.json", json);
        self.serve("/store/store.json.sig", sig.into_bytes());
    }

    /// A store list offering nothing.
    fn serve_empty_store(&self, keys: &Keys) {
        let json = br#"{ "version": 1, "plugins": [] }"#.to_vec();
        let sig = package::sign(&json, &keys.store_secret).unwrap();
        self.serve("/store/store.json", json);
        self.serve("/store/store.json.sig", sig.into_bytes());
    }

    fn serve_release(&self, r: &Release) {
        self.serve_release_at(&format!("/{REPO}/releases/latest/download/"), r);
    }

    /// The three release files under `folder` (starting and ending in `/`).
    fn serve_release_at(&self, folder: &str, r: &Release) {
        let at = |file: &str| format!("{folder}{file}");
        self.serve(&at(RELEASE_FILE), r.json.clone());
        self.serve(&at(SIGNATURE_FILE), r.sig.clone().into_bytes());
        self.serve(
            &at(&package::archive_file(this_target())),
            r.archive.clone(),
        );
    }
}

type Fired = Arc<Mutex<Vec<(String, String)>>>;

struct Harness {
    store: StoreProvider,
    fired: Fired,
    plugins: tempfile::TempDir,
    data: tempfile::TempDir,
}

fn harness(server: &Server, keys: &Keys) -> Harness {
    let plugins = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut store = StoreProvider::new()
        .with_sources(
            http::http_fetch(),
            &format!("{}/store/", server.uri()),
            &server.uri(),
            &[keys.store_public.as_str()],
            plugins.path().to_path_buf(),
        )
        .with_data_dir(data.path().to_path_buf())
        // Its own settings file: what the user had before is read from there.
        .with_settings_path(data.path().join("settings.json"));
    let fired: Fired = Arc::default();
    let sink = fired.clone();
    // Only heard: the Store records the approvals itself.
    store.set_apply_callback(Box::new(move |k, v| {
        sink.lock().unwrap().push((k.to_owned(), v.to_owned()));
    }));
    Harness {
        store,
        fired,
        plugins,
        data,
    }
}

impl Harness {
    fn settings(&self) -> PathBuf {
        self.data.path().join("settings.json")
    }

    /// The approvals recorded in the harness's own settings file.
    fn approvals(&self) -> HashMap<String, String> {
        approvals::read(&self.settings())
    }

    /// Tick until the running job is done.
    fn settle(&mut self) {
        let start = Instant::now();
        while self.store.is_working() {
            self.store.tick();
            assert!(start.elapsed() < Duration::from_secs(20), "the Store hung");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Open `programs` and wait for the list: the lines of the list itself.
    fn open_programs(&mut self) -> Vec<String> {
        self.store.set_current_path("/");
        self.store.push_path("programs");
        self.store.fetch();
        self.settle();
        lines(self.store.fetch())
    }

    /// The lines inside `demo`'s entry.
    fn entry(&mut self) -> Vec<String> {
        self.store.set_current_path("/programs/demo");
        let out = lines(self.store.fetch());
        self.store.set_current_path("/programs");
        out
    }

    fn press(&mut self, button: &str) {
        self.store.on_button_press(button);
        self.settle();
    }

    fn fired(&self) -> Vec<(String, String)> {
        self.fired.lock().unwrap().clone()
    }

    fn installed_version(&self) -> Option<String> {
        install::installed(self.plugins.path())
            .get("demo")
            .and_then(|i| i.manifest.version.clone())
    }

    /// Nothing may linger in staging after an install, whatever its outcome.
    fn assert_staging_clean(&self) {
        let staging = self.plugins.path().join(install::STAGING_DIR);
        let left: Vec<_> = std::fs::read_dir(&staging)
            .map(|d| d.flatten().map(|e| e.file_name()).collect())
            .unwrap_or_default();
        assert!(left.is_empty(), "left in staging: {left:?}");
    }
}

/// Every element as text: a string as is, an object by its key.
fn lines(elements: Vec<FfonElement>) -> Vec<String> {
    elements
        .into_iter()
        .map(|e| match e {
            FfonElement::Str(s) => s,
            FfonElement::Obj(o) => o.key,
        })
        .collect()
}

fn has(lines: &[String], needle: &str) -> bool {
    lines.iter().any(|l| l.contains(needle))
}

fn t_with(key: &str, args: &[(&str, &str)]) -> String {
    let mut a = localize::Args::new();
    for (k, v) in args {
        a.set(*k, v.to_string());
    }
    localize::t_args(key, &a)
}

#[test]
fn a_listed_plugin_installs_after_its_access_is_shown() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    let mut h = harness(&server, &keys);

    let list = h.open_programs();
    let not_installed = localize::t("store-state-not-installed");
    assert!(has(&list, &format!("demo, {not_installed}")), "{list:?}");

    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with("store-access-hosts", &[("list", "example.com")])
        ),
        "{entry:?}"
    );
    assert!(has(&entry, "<button>install:demo</button>"), "{entry:?}");

    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    assert!(
        h.plugins
            .path()
            .join("demo")
            .join(sicompass_sdk::plugin_abi::executable_name(
                "plugin",
                this_target()
            ))
            .is_file()
    );
    assert_eq!(h.fired(), vec![(PLUGIN_INSTALLED.into(), "demo".into())]);
    h.assert_staging_clean();

    // The list now says so, and the entry offers only to uninstall.
    let list = lines(h.store.fetch());
    let installed = t_with("store-state-installed", &[("version", "1.0.0")]);
    assert!(has(&list, &format!("demo, {installed}")), "{list:?}");
    let entry = h.entry();
    assert!(!has(&entry, "<button>install:"), "{entry:?}");
    assert!(has(&entry, "<button>uninstall:demo</button>"), "{entry:?}");
}

#[test]
fn a_store_list_signed_by_an_unknown_key_is_not_believed() {
    let (server, keys) = (Server::start(), keys());
    let (stranger, _) = package::generate_keypair().unwrap();
    server.serve_store(&keys, &stranger, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let mut h = harness(&server, &keys);

    // The test keys do not verify the compiled-in copy either, so nothing is
    // offered at all.
    let list = h.open_programs();
    assert!(!has(&list, "demo"), "{list:?}");
    assert!(
        list.iter().any(|l| l.contains("no trusted store key")),
        "{list:?}"
    );
}

#[test]
fn a_release_signed_by_another_key_is_not_offered() {
    let (server, keys) = (Server::start(), keys());
    let mut forged = release(&keys, "1.0.0", "");
    let (other, _) = package::generate_keypair().unwrap();
    forged.sig = package::sign(&forged.json, &other).unwrap();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&forged);
    let mut h = harness(&server, &keys);

    h.open_programs();
    let entry = h.entry();
    assert!(!has(&entry, "<button>install:"), "{entry:?}");
    assert!(has(&entry, "signature"), "{entry:?}");

    // Pressing it anyway does nothing.
    h.press("install:demo");
    assert_eq!(h.installed_version(), None);
    assert!(h.fired().is_empty());
}

#[test]
fn a_tampered_archive_is_refused_and_nothing_is_installed() {
    let (server, keys) = (Server::start(), keys());
    let mut r = release(&keys, "1.0.0", "");
    r.archive.push(0);
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&r);
    let mut h = harness(&server, &keys);

    h.open_programs();
    h.press("install:demo");
    assert_eq!(h.installed_version(), None);
    assert!(h.fired().is_empty());
    assert!(has(&h.entry(), "SHA-256"), "{:?}", h.entry());
    h.assert_staging_clean();
}

#[test]
fn an_archive_asking_for_more_than_its_release_says_is_refused() {
    let (server, keys) = (Server::start(), keys());
    // release.json (signed) says no access, the plugin.json inside says a host.
    let r = release_with(
        &keys,
        &plugin_json("1.0.0", "", "0.1.0"),
        Some(&plugin_json(
            "1.0.0",
            r#""allowedHosts": ["evil.example"]"#,
            "0.1.0",
        )),
    );
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&r);
    let mut h = harness(&server, &keys);

    h.open_programs();
    h.press("install:demo");
    assert_eq!(h.installed_version(), None);
    assert!(h.fired().is_empty());
    assert!(has(&h.entry(), "permissions"), "{:?}", h.entry());
    h.assert_staging_clean();
}

#[test]
fn a_release_published_after_it_was_shown_must_be_shown_again() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let mut h = harness(&server, &keys);
    h.open_programs();

    // A new release, asking for a host, appears before the user presses Install.
    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.1.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    h.press("install:demo");
    assert_eq!(h.installed_version(), None);
    assert!(h.fired().is_empty());

    // Checking again shows it, and then it installs.
    h.press("refresh");
    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with("store-access-hosts", &[("list", "example.com")])
        ),
        "{entry:?}"
    );
    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.1.0"));
}

#[test]
fn an_update_asking_for_more_access_says_so_and_needs_the_press() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    let mut h = harness(&server, &keys);
    h.open_programs();
    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));

    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.1.0",
        r#""allowedHosts": ["example.com", "second.example"]"#,
    ));
    h.press("refresh");
    let list = lines(h.store.fetch());
    let update = t_with(
        "store-state-update",
        &[("version", "1.0.0"), ("new", "1.1.0")],
    );
    assert!(has(&list, &format!("demo, {update}")), "{list:?}");
    let entry = h.entry();
    assert!(has(&entry, &localize::t("store-more-access")), "{entry:?}");
    assert!(
        has(
            &entry,
            &format!(
                "<button>update:demo</button>{}",
                t_with("store-approve-update", &[("version", "1.1.0")])
            )
        ),
        "{entry:?}"
    );
    // Nothing changed on disk until the press.
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));

    h.press("update:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.1.0"));
    assert_eq!(
        h.fired(),
        vec![
            (PLUGIN_INSTALLED.into(), "demo".into()),
            (PLUGIN_UPDATED.into(), "demo".into())
        ]
    );
    h.assert_staging_clean();
}

#[test]
fn an_update_asking_for_less_is_offered_plainly() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    let mut h = harness(&server, &keys);
    h.open_programs();
    h.press("install:demo");

    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.1.0", ""));
    h.press("refresh");
    let entry = h.entry();
    assert!(!has(&entry, &localize::t("store-more-access")), "{entry:?}");
    assert!(
        has(
            &entry,
            &format!(
                "<button>update:demo</button>{}",
                t_with("store-update", &[("version", "1.1.0")])
            )
        ),
        "{entry:?}"
    );
}

#[test]
fn a_revoked_release_cannot_be_installed() {
    let (server, keys) = (Server::start(), keys());
    let r = release(&keys, "1.0.0", "");
    // A release is withdrawn by the hash of an archive, this platform's here.
    let sha = package::sha256_hex(&r.archive);
    server.serve_store(&keys, &keys.store_secret, &[sha.as_str()]);
    server.serve_release(&r);
    let mut h = harness(&server, &keys);

    h.open_programs();
    let entry = h.entry();
    assert!(has(&entry, &localize::t("store-revoked")), "{entry:?}");
    assert!(!has(&entry, "<button>install:"), "{entry:?}");

    // Even when asked directly, the install path refuses it.
    let offer = h.store.offers[0].clone();
    let err = install::install(
        &h.store.fetch,
        offer.source.as_ref().unwrap(),
        offer.release.as_ref().unwrap(),
        h.plugins.path(),
    )
    .unwrap_err();
    assert!(err.contains("withdrawn"), "{err}");
    assert_eq!(h.installed_version(), None);
}

/// The release a frozen entry stays at, under its tag's folder.
fn serve_tagged(server: &Server, tag: &str, r: &Release) {
    server.serve_release_at(&format!("/{REPO}/releases/download/{tag}/"), r);
}

#[test]
fn a_frozen_plugin_installs_its_frozen_release_and_says_why() {
    let (server, keys) = (Server::start(), keys());
    server.serve_frozen_store(&keys, "v1.0.0");
    serve_tagged(&server, "v1.0.0", &release(&keys, "1.0.0", ""));
    // Released after the developer's tier lapsed: never offered.
    server.serve_release(&release(&keys, "2.0.0", ""));
    let mut h = harness(&server, &keys);

    let list = h.open_programs();
    let paused = localize::t("store-state-frozen");
    assert!(
        has(
            &list,
            &format!(
                "demo, {}, {paused}",
                localize::t("store-state-not-installed")
            )
        ),
        "{list:?}"
    );
    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with("store-version-frozen", &[("version", "1.0.0")])
        ),
        "{entry:?}"
    );
    assert!(
        !has(&entry, &t_with("store-version", &[("version", "1.0.0")])),
        "{entry:?}"
    );
    assert!(!has(&entry, "2.0.0"), "{entry:?}");
    assert!(has(&entry, &localize::t("store-frozen")), "{entry:?}");
    assert!(has(&entry, "<button>install:demo"), "{entry:?}");

    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    let list = h.open_programs();
    assert!(has(&list, &paused), "{list:?}");
    let entry = h.entry();
    assert!(!has(&entry, "<button>update:"), "{entry:?}");
    assert!(has(&entry, "<button>uninstall:demo"), "{entry:?}");
    h.assert_staging_clean();
}

#[test]
fn a_frozen_plugin_updates_an_older_install_to_its_release_and_no_further() {
    let (server, keys) = (Server::start(), keys());
    let h = installed_then_released(&server, &keys, "", "");
    server.reset();
    server.serve_frozen_store(&keys, "v1.1.0");
    serve_tagged(&server, "v1.1.0", &release(&keys, "1.1.0", ""));
    server.serve_release(&release(&keys, "1.2.0", ""));
    let sources = h.sources(&server, &keys);

    let pending = updates::check(&sources);
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert_eq!(pending[0].to, "1.1.0");
    assert_eq!(
        updates::install(&sources, &pending[0]).as_deref(),
        Ok("1.1.0")
    );
    // 1.2.0 is the latest release, but not the frozen one.
    assert!(updates::check(&sources).is_empty());
    h.assert_staging_clean();
}

#[test]
fn a_newer_install_than_the_frozen_release_is_left_alone() {
    let (server, keys) = (Server::start(), keys());
    server.serve_frozen_store(&keys, "v1.0.0");
    serve_tagged(&server, "v1.0.0", &release(&keys, "1.0.0", ""));
    let mut h = harness(&server, &keys);
    let dir = h.plugins.path().join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), plugin_json("1.5.0", "", "0.1.0")).unwrap();

    let list = h.open_programs();
    assert!(has(&list, &localize::t("store-state-frozen")), "{list:?}");
    let entry = h.entry();
    assert!(has(&entry, &localize::t("store-frozen")), "{entry:?}");
    assert!(!has(&entry, "<button>update:"), "{entry:?}");
    assert!(!has(&entry, "<button>install:"), "{entry:?}");
    assert!(has(&entry, "<button>uninstall:demo"), "{entry:?}");
    assert!(updates::check(&h.sources(&server, &keys)).is_empty());
    assert_eq!(h.installed_version().as_deref(), Some("1.5.0"));
}

#[test]
fn an_older_release_never_replaces_a_newer_install() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let mut h = harness(&server, &keys);
    let dir = h.plugins.path().join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), plugin_json("2.0.0", "", "0.1.0")).unwrap();

    h.open_programs();
    let entry = h.entry();
    assert!(!has(&entry, "<button>update:"), "{entry:?}");
    assert!(!has(&entry, "<button>install:"), "{entry:?}");

    let offer = h.store.offers[0].clone();
    let err = install::install(
        &h.store.fetch,
        offer.source.as_ref().unwrap(),
        offer.release.as_ref().unwrap(),
        h.plugins.path(),
    )
    .unwrap_err();
    assert!(err.contains("not newer"), "{err}");
    assert_eq!(h.installed_version().as_deref(), Some("2.0.0"));
}

#[test]
fn a_release_for_a_newer_sicompass_is_shown_but_not_installable() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release_with(
        &keys,
        &plugin_json("1.0.0", "", "99.0.0"),
        None,
    ));
    let mut h = harness(&server, &keys);

    h.open_programs();
    let entry = h.entry();
    assert!(
        has(&entry, &t_with("store-needs-app", &[("version", "99.0.0")])),
        "{entry:?}"
    );
    assert!(!has(&entry, "<button>install:"), "{entry:?}");
}

#[test]
fn uninstall_removes_the_program_and_tells_the_app() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", r#""storage": true"#));
    let mut h = harness(&server, &keys);
    // Something else in the plugins folder must survive.
    let neighbour = h.plugins.path().join("neighbour");
    std::fs::create_dir_all(&neighbour).unwrap();
    std::fs::write(neighbour.join("keep.txt"), "x").unwrap();

    h.open_programs();
    // A program with its own folder: what it is comes first, never "only its
    // own folder", which a program with the user's rights is not.
    assert!(has(&h.entry(), &localize::t("store-access-program")));
    assert!(!has(&h.entry(), &localize::t("store-access-own-folder")));
    h.press("install:demo");
    h.press("uninstall:demo");

    assert!(!h.plugins.path().join("demo").exists());
    assert!(neighbour.join("keep.txt").is_file());
    assert_eq!(
        h.fired(),
        vec![
            (PLUGIN_INSTALLED.into(), "demo".into()),
            (PLUGIN_REMOVED.into(), "demo".into())
        ]
    );
    let entry = h.entry();
    assert!(
        has(&entry, &t_with("store-uninstalled", &[("name", "demo")])),
        "{entry:?}"
    );
    assert!(has(&entry, "<button>install:demo</button>"), "{entry:?}");
    h.assert_staging_clean();
}

#[test]
fn the_root_does_not_touch_the_network() {
    let (server, keys) = (Server::start(), keys());
    let mut h = harness(&server, &keys);
    let root = lines(h.store.fetch());
    assert_eq!(
        root,
        vec![
            localize::t("store-programs"),
            localize::t("store-tiers"),
            localize::t("store-publish")
        ]
    );
    assert!(!h.store.is_working());
    let received = server.rt.block_on(server.server.received_requests());
    assert_eq!(received.map(|r| r.len()), Some(0));
}

/// Notes and project management used to come with the app. A user who had
/// them has their data folder but not the plugin, and the Store is where they
/// learn that installing opens it again: at the top, before anything loads.
#[test]
fn the_root_points_out_programs_whose_data_is_here_without_the_network() {
    let (server, keys) = (Server::start(), keys());
    let mut h = harness(&server, &keys);
    std::fs::create_dir_all(h.data.path().join("notes")).unwrap();
    std::fs::write(h.data.path().join("notes/0001"), "Groceries").unwrap();

    let root = lines(h.store.fetch());
    assert!(root[0].contains("notes"), "{root:?}");
    assert_eq!(
        root[1..],
        [
            localize::t("store-programs"),
            localize::t("store-tiers"),
            localize::t("store-publish")
        ]
    );
    // Only the one with data: project management was never used here.
    assert!(!root[0].contains("projectmanagement"), "{root:?}");
    let received = server.rt.block_on(server.server.received_requests());
    assert_eq!(received.map(|r| r.len()), Some(0));
}

/// The file browser and the text editor keep no data folder. A user who had
/// them has their settings section, and that is pointed out the same way.
#[test]
fn the_root_points_out_programs_the_user_had_before() {
    let (server, keys) = (Server::start(), keys());
    let mut h = harness(&server, &keys);
    std::fs::write(
        h.data.path().join("settings.json"),
        r#"{ "file browser": { "sortOrder": "alphanumerically" }, "weather": {} }"#,
    )
    .unwrap();

    let root = lines(h.store.fetch());
    assert!(root[0].contains("filebrowser"), "{root:?}");
    assert!(!root[0].contains("texteditor"), "{root:?}");
    let received = server.rt.block_on(server.server.received_requests());
    assert_eq!(received.map(|r| r.len()), Some(0));
}

/// An empty data folder is nothing to point out.
#[test]
fn an_empty_data_folder_is_not_pointed_out() {
    let (server, keys) = (Server::start(), keys());
    let mut h = harness(&server, &keys);
    std::fs::create_dir_all(h.data.path().join("notes")).unwrap();
    let root = lines(h.store.fetch());
    assert_eq!(
        root,
        vec![
            localize::t("store-programs"),
            localize::t("store-tiers"),
            localize::t("store-publish")
        ]
    );
}

/// The app shows a level it has again on Left without asking for it. After an install or
/// uninstall the Store asks for a refresh of each such level once, when the user is there.
#[test]
fn the_levels_above_an_entry_are_refreshed_after_an_install() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let mut h = harness(&server, &keys);
    // What the app does when a refresh is asked for.
    let refreshed = |h: &mut Harness| {
        let asked = h.store.needs_refresh();
        if asked {
            h.store.clear_needs_refresh();
            h.store.fetch();
        }
        asked
    };
    h.open_programs();
    h.store.push_path("demo, not installed");
    h.store.fetch();
    for button in ["install:demo", "uninstall:demo"] {
        refreshed(&mut h);
        assert!(!h.store.needs_refresh());
        h.press(button);
        assert!(refreshed(&mut h), "{button}: the entry");
        assert!(!refreshed(&mut h), "{button}: once");
        h.store.pop_path();
        assert!(refreshed(&mut h), "{button}: the list above");
        assert!(!refreshed(&mut h), "{button}: once");
        h.store.pop_path();
        assert!(refreshed(&mut h), "{button}: the top");
        assert!(!refreshed(&mut h), "{button}: once");
        h.store.push_path("programs");
        assert!(!refreshed(&mut h), "{button}: seen already");
        h.store.push_path("demo, whatever it is now");
    }
    // Another tab's Store, or an update, changed what is installed.
    h.store.on_setting_change(PLUGINS_CHANGED, "");
    assert!(refreshed(&mut h));
}

/// In the list, the program with data here says so in its row, comes first,
/// and says inside that installing opens the data again. Once installed, the
/// Store stops pointing.
#[test]
fn a_program_whose_data_is_here_says_so_until_it_is_installed() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", r#""storage": true"#));
    let mut h = harness(&server, &keys);
    std::fs::create_dir_all(h.data.path().join("demo")).unwrap();
    std::fs::write(h.data.path().join("demo/0001"), "kept").unwrap();

    let list = h.open_programs();
    let waiting = localize::t("store-state-data-waiting");
    assert!(has(&list, &format!("demo, {waiting}")), "{list:?}");
    let entry = h.entry();
    let path = h.data.path().join("demo").display().to_string();
    assert!(
        has(&entry, &t_with("store-data-waiting", &[("path", &path)])),
        "{entry:?}"
    );
    // Never offered for the trash: nothing was uninstalled.
    assert!(!has(&entry, "<button>trashdata:"), "{entry:?}");
    h.store.set_current_path("/");
    assert!(lines(h.store.fetch())[0].contains("demo"));

    h.store.set_current_path("/programs");
    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    h.store.set_current_path("/");
    assert_eq!(
        lines(h.store.fetch()),
        vec![
            localize::t("store-programs"),
            localize::t("store-tiers"),
            localize::t("store-publish")
        ]
    );
}

#[test]
fn every_locale_has_every_key() {
    let keys_of = |src: &str| -> std::collections::BTreeSet<String> {
        src.lines()
            .filter_map(|l| l.split_once(" = ").map(|(k, _)| k.trim().to_owned()))
            .filter(|k| !k.starts_with('#'))
            .collect()
    };
    let en = keys_of(include_str!("../locales/en-US.ftl"));
    for (lang, src) in [
        ("nl-BE", include_str!("../locales/nl-BE.ftl")),
        ("fr-BE", include_str!("../locales/fr-BE.ftl")),
        ("de-BE", include_str!("../locales/de-BE.ftl")),
    ] {
        assert_eq!(keys_of(src), en, "{lang}");
    }
}

/// Put `demo` in the plugins folder the way a user installing by hand would.
fn install_by_hand(h: &Harness, manifest: &str) {
    let dir = h.plugins.path().join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), manifest).unwrap();
    std::fs::write(dir.join("plugin"), PROGRAM).unwrap();
}

#[test]
fn a_plugin_installed_by_hand_updates_from_its_update_address() {
    let (server, keys) = (Server::start(), keys());
    server.serve_empty_store(&keys);
    let trust = format!(
        r#", "updateUrl": "{}/hand/demo", "pubkey": "{}""#,
        server.uri(),
        keys.plugin_public
    );
    server.serve_release_at(
        "/hand/demo/",
        &release_with(&keys, &plugin_json_with("1.1.0", "", "0.1.0", &trust), None),
    );
    let mut h = harness(&server, &keys);
    install_by_hand(&h, &plugin_json_with("1.0.0", "", "0.1.0", &trust));

    let list = h.open_programs();
    let update = t_with(
        "store-state-update",
        &[("version", "1.0.0"), ("new", "1.1.0")],
    );
    assert!(has(&list, &format!("demo, {update}")), "{list:?}");
    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with(
                "store-by-hand",
                &[("url", &format!("{}/hand/demo/", server.uri()))]
            )
        ),
        "{entry:?}"
    );
    h.press("update:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.1.0"));
    assert_eq!(h.fired(), vec![(PLUGIN_UPDATED.into(), "demo".into())]);
}

#[test]
fn an_update_of_a_hand_install_signed_with_a_new_key_is_refused() {
    let (server, keys) = (Server::start(), keys());
    server.serve_empty_store(&keys);
    let installed_with = format!(
        r#", "updateUrl": "{}/hand/demo", "pubkey": "{}""#,
        server.uri(),
        keys.plugin_public
    );
    // Signed with the installed key, but naming another one for the future.
    let (_, other_public) = package::generate_keypair().unwrap();
    let rotating = format!(
        r#", "updateUrl": "{}/hand/demo", "pubkey": "{other_public}""#,
        server.uri()
    );
    server.serve_release_at(
        "/hand/demo/",
        &release_with(
            &keys,
            &plugin_json_with("1.1.0", "", "0.1.0", &rotating),
            None,
        ),
    );
    let mut h = harness(&server, &keys);
    install_by_hand(&h, &plugin_json_with("1.0.0", "", "0.1.0", &installed_with));

    h.open_programs();
    h.press("update:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    assert!(h.fired().is_empty());
    assert!(has(&h.entry(), "another signing key"), "{:?}", h.entry());
    h.assert_staging_clean();
}

#[test]
fn a_hand_install_without_an_update_address_can_only_be_uninstalled() {
    let (server, keys) = (Server::start(), keys());
    server.serve_empty_store(&keys);
    let mut h = harness(&server, &keys);
    install_by_hand(&h, &plugin_json("1.0.0", "", "0.1.0"));

    let list = h.open_programs();
    assert!(has(&list, "demo, "), "{list:?}");
    let entry = h.entry();
    assert!(
        has(&entry, &localize::t("store-by-hand-no-updates")),
        "{entry:?}"
    );
    assert!(!has(&entry, "<button>update:"), "{entry:?}");
    assert!(has(&entry, "<button>uninstall:demo</button>"), "{entry:?}");

    h.press("uninstall:demo");
    assert_eq!(h.installed_version(), None);
    assert_eq!(h.fired(), vec![(PLUGIN_REMOVED.into(), "demo".into())]);
}

#[test]
fn after_an_uninstall_the_data_folder_is_offered_for_the_trash_never_by_default() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", r#""storage": true"#));
    let mut h = harness(&server, &keys);
    let data = h.data.path().join("demo");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("notes.txt"), "mine").unwrap();

    h.open_programs();
    h.press("install:demo");
    // While installed, the data folder is not offered at all.
    assert!(!has(&h.entry(), "<button>trashdata:"), "{:?}", h.entry());
    // Nor may it be asked for.
    h.press("trashdata:demo");
    assert_eq!(h.fired(), vec![(PLUGIN_INSTALLED.into(), "demo".into())]);

    h.press("uninstall:demo");
    // Uninstalling leaves the data where it is, and offers it separately.
    assert!(data.join("notes.txt").is_file());
    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with("store-data-kept", &[("path", &data.display().to_string())])
        ),
        "{entry:?}"
    );
    assert!(has(&entry, "<button>trashdata:demo</button>"), "{entry:?}");

    // The Store moves it itself (into a private folder under test), and the
    // app is not asked.
    let fired = h.fired().len();
    h.press("trashdata:demo");
    assert!(!data.exists(), "the data folder was not moved");
    assert_eq!(h.fired().len(), fired, "{:?}", h.fired());
    let entry = h.entry();
    assert!(has(&entry, &localize::t("store-data-trashed")), "{entry:?}");
    assert!(!has(&entry, "<button>trashdata:"), "{entry:?}");
}

#[test]
fn a_data_folder_a_built_in_program_shares_is_never_offered() {
    sicompass_sdk::register_builtin_manifest(sicompass_sdk::BuiltinManifest::new(
        "sharedname",
        "shared name",
    ));
    let mut store = StoreProvider::new().with_data_dir(std::env::temp_dir());
    store.uninstalled.insert("sharedname".to_owned());
    store.uninstalled.insert("other".to_owned());
    assert!(store.data_folder("sharedname").is_none());
    assert!(store.data_folder("other").is_some());
}

#[test]
fn any_server_is_said_plainly_and_never_as_a_star() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", r#""allowedHosts": ["*"]"#));
    let mut h = harness(&server, &keys);
    h.open_programs();
    let entry = h.entry();
    assert!(
        has(&entry, &localize::t("store-access-any-server")),
        "{entry:?}"
    );
    assert!(
        !entry.iter().any(|l| l.contains("connects to *")),
        "{entry:?}"
    );
}

#[test]
fn any_server_on_a_port_is_said_plainly_and_never_as_a_star() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""sockets": ["*:993", "*:465", "imap.example.org:143"]"#,
    ));
    let mut h = harness(&server, &keys);
    h.open_programs();
    let entry = h.entry();
    assert!(
        has(
            &entry,
            &t_with("store-access-any-server-ports", &[("list", "993, 465")])
        ),
        "{entry:?}"
    );
    assert!(
        has(
            &entry,
            &t_with("store-access-sockets", &[("list", "imap.example.org:143")])
        ),
        "{entry:?}"
    );
    assert!(!entry.iter().any(|l| l.contains('*')), "{entry:?}");
}

#[test]
fn the_releases_of_a_long_list_are_fetched_side_by_side_and_listed_in_order() {
    let (server, keys) = (Server::start(), keys());
    let names: Vec<String> = (0..8).map(|i| format!("p{i}")).collect();
    let entries: Vec<_> = names
        .iter()
        .map(|n| {
            serde_json::json!({
                "name": n,
                "repo": format!("friendlyflow/{n}-plugin-sicompass"),
                "pubkey": keys.plugin_public,
            })
        })
        .collect();
    let json =
        serde_json::to_vec(&serde_json::json!({ "version": 1, "plugins": entries })).unwrap();
    let sig = package::sign(&json, &keys.store_secret).unwrap();
    server.serve("/store/store.json", json);
    server.serve("/store/store.json.sig", sig.into_bytes());
    for n in &names {
        let manifest = format!(
            r#"{{ "name": "{n}", "displayName": "{n}", "type": "process", "entry": "plugin",
                 "version": "1.0.0", "minAppVersion": "0.1.0" }}"#
        );
        server.serve_release_at(
            &format!("/friendlyflow/{n}-plugin-sicompass/releases/latest/download/"),
            &release_with(&keys, &manifest, None),
        );
    }

    // Each release.json takes a while to arrive, the way GitHub's redirects
    // do, and the fetch counts how many are on their way at once.
    let in_flight = Arc::new(Mutex::new((0usize, 0usize)));
    let counter = in_flight.clone();
    let real = http::http_fetch();
    let slow: http::Fetch = Arc::new(move |url: &str| {
        if !url.ends_with(RELEASE_FILE) {
            return real(url);
        }
        {
            let mut c = counter.lock().unwrap();
            c.0 += 1;
            c.1 = c.1.max(c.0);
        }
        std::thread::sleep(Duration::from_millis(300));
        counter.lock().unwrap().0 -= 1;
        real(url)
    });
    let plugins = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let mut store = StoreProvider::new()
        .with_sources(
            slow,
            &format!("{}/store/", server.uri()),
            &server.uri(),
            &[keys.store_public.as_str()],
            plugins.path().to_path_buf(),
        )
        .with_data_dir(data.path().to_path_buf())
        .with_settings_path(data.path().join("settings.json"));
    store.set_current_path("/");
    store.push_path("programs");
    store.fetch();
    let start = Instant::now();
    while store.is_working() {
        store.tick();
        assert!(start.elapsed() < Duration::from_secs(20), "the Store hung");
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        in_flight.lock().unwrap().1,
        names.len(),
        "every release was fetched at the same time"
    );
    let listed: Vec<String> = lines(store.fetch())
        .into_iter()
        .filter(|l| l.starts_with('p'))
        .collect();
    let expected: Vec<String> = names
        .iter()
        .map(|n| format!("{n}, {}", localize::t("store-state-not-installed")))
        .collect();
    assert_eq!(listed, expected, "in the order the store list gives");
}

/// A Store over `fetch` that keeps its downloads in `cache`, as the app's does.
fn cached_store(server: &Server, keys: &Keys, fetch: http::Fetch, cache: &Path) -> StoreProvider {
    let plugins = cache.join("plugins");
    let data = cache.join("data");
    StoreProvider::new()
        .with_sources(
            fetch,
            &format!("{}/store/", server.uri()),
            &server.uri(),
            &[keys.store_public.as_str()],
            plugins,
        )
        .with_data_dir(data.clone())
        .with_settings_path(data.join("settings.json"))
        .with_cache_dir(cache.join("store"))
}

/// A network that answers only once `open` is set, the way a slow connection
/// keeps the Store waiting.
fn gated(open: Arc<(Mutex<bool>, std::sync::Condvar)>) -> http::Fetch {
    let real = http::http_fetch();
    Arc::new(move |url: &str| {
        let (lock, cvar) = &*open;
        drop(
            cvar.wait_while(lock.lock().unwrap(), |open| !*open)
                .unwrap(),
        );
        real(url)
    })
}

/// Open `programs` and tick until the list shows `demo`, or `limit` passes.
fn programs_within(store: &mut StoreProvider, limit: Duration) -> Vec<String> {
    store.set_current_path("/");
    store.push_path("programs");
    let start = Instant::now();
    loop {
        store.tick();
        let list = lines(store.fetch());
        if has(&list, "demo, ") || start.elapsed() > limit {
            return list;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn settle_store(store: &mut StoreProvider) {
    let start = Instant::now();
    while store.is_working() {
        store.tick();
        assert!(start.elapsed() < Duration::from_secs(20), "the Store hung");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_list_downloaded_last_time_shows_at_once_while_the_store_is_checked() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let dir = tempfile::tempdir().unwrap();

    // The first time there is nothing kept: the list waits for the network.
    let mut first = cached_store(&server, &keys, http::http_fetch(), dir.path());
    programs_within(&mut first, Duration::from_secs(20));
    settle_store(&mut first);

    // Next time, with a network that has not answered yet.
    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.1.0", ""));
    let open = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let mut next = cached_store(&server, &keys, gated(open.clone()), dir.path());
    let list = programs_within(&mut next, Duration::from_secs(5));
    let not_installed = localize::t("store-state-not-installed");
    assert!(has(&list, &format!("demo, {not_installed}")), "{list:?}");
    assert!(has(&list, &localize::t("store-checking")), "{list:?}");
    next.set_current_path("/programs/demo");
    let entry = lines(next.fetch());
    assert!(
        has(&entry, &t_with("store-version", &[("version", "1.0.0")])),
        "the kept release: {entry:?}"
    );

    // Then the network answers, and the fresh list replaces the kept one.
    *open.0.lock().unwrap() = true;
    open.1.notify_all();
    settle_store(&mut next);
    let entry = lines(next.fetch());
    assert!(
        has(&entry, &t_with("store-version", &[("version", "1.1.0")])),
        "{entry:?}"
    );
    next.set_current_path("/programs");
    let list = lines(next.fetch());
    assert!(!has(&list, &localize::t("store-checking")), "{list:?}");
    assert!(has(&list, "<button>refresh</button>"), "{list:?}");
}

#[test]
fn offline_the_list_downloaded_last_time_is_kept() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let dir = tempfile::tempdir().unwrap();
    let mut first = cached_store(&server, &keys, http::http_fetch(), dir.path());
    programs_within(&mut first, Duration::from_secs(20));
    settle_store(&mut first);

    let offline: http::Fetch = Arc::new(|url: &str| Err(format!("{url}: no network")));
    let mut next = cached_store(&server, &keys, offline, dir.path());
    programs_within(&mut next, Duration::from_secs(5));
    settle_store(&mut next);
    let list = lines(next.fetch());
    assert!(has(&list, "demo, "), "{list:?}");
    assert!(has(&list, &localize::t("store-offline")), "{list:?}");
    next.set_current_path("/programs/demo");
    let entry = lines(next.fetch());
    assert!(
        has(&entry, &t_with("store-version", &[("version", "1.0.0")])),
        "{entry:?}"
    );
}

#[test]
fn a_kept_file_that_no_longer_matches_its_signature_is_not_shown() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    let dir = tempfile::tempdir().unwrap();
    let mut first = cached_store(&server, &keys, http::http_fetch(), dir.path());
    programs_within(&mut first, Duration::from_secs(20));
    settle_store(&mut first);

    // Someone changes the kept release: another version, same signature.
    let kept = dir.path().join("store");
    let mut changed = 0;
    for file in std::fs::read_dir(&kept).unwrap() {
        let path = file.unwrap().path();
        let body = std::fs::read_to_string(&path).unwrap_or_default();
        if body.contains("\"1.0.0\"") {
            std::fs::write(&path, body.replace("\"1.0.0\"", "\"9.0.0\"")).unwrap();
            changed += 1;
        }
    }
    assert_eq!(changed, 1, "one kept release.json");

    let open = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let mut next = cached_store(&server, &keys, gated(open.clone()), dir.path());
    programs_within(&mut next, Duration::from_millis(500));
    next.set_current_path("/programs/demo");
    let entry = lines(next.fetch());
    assert!(!has(&entry, "9.0.0"), "{entry:?}");
    assert!(has(&entry, &localize::t("store-checking")), "{entry:?}");
    *open.0.lock().unwrap() = true;
    open.1.notify_all();
    settle_store(&mut next);
    let entry = lines(next.fetch());
    assert!(
        has(&entry, &t_with("store-version", &[("version", "1.0.0")])),
        "{entry:?}"
    );
}

#[test]
fn a_plugin_process_says_it_runs_as_a_program_and_installs_runnable() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    // A build for another platform is listed too, and never downloaded.
    let other = if this_target() == "aarch64-apple-darwin" {
        "x86_64-pc-windows-msvc"
    } else {
        "aarch64-apple-darwin"
    };
    server.serve_process_release(&process_release(
        &keys,
        "1.0.0",
        r#""process": ["git"]"#,
        &[this_target(), other],
    ));
    let mut h = harness(&server, &keys);
    h.open_programs();
    let entry = h.entry();
    let program = localize::t("store-access-program");
    let at = entry
        .iter()
        .position(|l| l == &program)
        .unwrap_or_else(|| panic!("{entry:?}"));
    assert!(
        entry[at + 1].contains(&t_with("store-access-programs", &[("list", "git")])),
        "the declared access follows: {entry:?}"
    );
    assert!(!has(&entry, &localize::t("store-access-none")), "{entry:?}");

    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    let exe = h
        .plugins
        .path()
        .join("demo")
        .join(sicompass_sdk::plugin_abi::executable_name(
            "plugin",
            this_target(),
        ));
    assert_eq!(
        std::fs::read(&exe).unwrap(),
        format!("a build for {}", this_target()).into_bytes()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    h.assert_staging_clean();
}

#[test]
fn a_plugin_process_without_a_build_for_this_computer_is_not_offered() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_process_release(&process_release(
        &keys,
        "1.0.0",
        "",
        &["riscv64gc-unknown-linux-musl"],
    ));
    let mut h = harness(&server, &keys);
    h.open_programs();
    let entry = h.entry();
    assert!(has(&entry, "no build for this computer"), "{entry:?}");
    assert!(!has(&entry, "<button>install:"), "{entry:?}");
}

#[test]
fn a_wasm_plugin_from_before_is_replaced_by_its_program() {
    // What sicompass 0.2 left on disk: a WASM component, its manifest without a
    // `type`. This sicompass cannot read it, so the Store offers the program as
    // an install, and installing replaces the whole folder.
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_process_release(&process_release(
        &keys,
        "2.0.0",
        r#""process": ["git"]"#,
        &[this_target()],
    ));
    let mut h = harness(&server, &keys);
    let old = h.plugins.path().join("demo");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(
        old.join("plugin.json"),
        r#"{ "name": "demo", "displayName": "demo", "entry": "plugin.wasm", "version": "1.0.0" }"#,
    )
    .unwrap();
    std::fs::write(old.join("plugin.wasm"), b"\0asm").unwrap();

    h.open_programs();
    let entry = h.entry();
    assert!(
        has(&entry, &localize::t("store-access-program")),
        "{entry:?}"
    );
    assert!(has(&entry, "<button>install:demo</button>"), "{entry:?}");
    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("2.0.0"));
    assert!(
        !old.join("plugin.wasm").exists(),
        "the old component went with the old version"
    );
}

#[test]
fn a_withdrawn_build_of_a_plugin_process_is_not_installed() {
    let (server, keys) = (Server::start(), keys());
    let r = process_release(&keys, "1.0.0", "", &[this_target()]);
    let sha = package::sha256_hex(&r.archives[0].1);
    server.serve_store(&keys, &keys.store_secret, &[sha.as_str()]);
    server.serve_process_release(&r);
    let mut h = harness(&server, &keys);
    h.open_programs();
    h.press("install:demo");
    assert_eq!(h.installed_version(), None);
    h.assert_staging_clean();
}

#[test]
fn a_plugin_copied_in_by_hand_waits_for_the_users_approval() {
    let (server, keys) = (Server::start(), keys());
    server.serve_empty_store(&keys);
    let mut h = harness(&server, &keys);
    install_by_hand(
        &h,
        &plugin_json_with("1.0.0", r#""process": ["git"]"#, "0.1.0", ""),
    );

    let list = h.open_programs();
    let state = t_with("store-state-not-approved", &[("version", "1.0.0")]);
    assert!(has(&list, &format!("demo, {state}")), "{list:?}");
    let entry = h.entry();
    assert!(has(&entry, &localize::t("store-not-approved")), "{entry:?}");
    // What it is and what it declares, before the user says yes.
    assert!(
        has(&entry, &localize::t("store-access-program")),
        "{entry:?}"
    );
    assert!(
        has(&entry, &t_with("store-access-programs", &[("list", "git")])),
        "{entry:?}"
    );
    assert!(has(&entry, "<button>approve:demo</button>"), "{entry:?}");

    // Approving records it, and tells the app, which starts the plugin.
    h.press("approve:demo");
    assert_eq!(h.fired(), vec![(PLUGIN_INSTALLED.into(), "demo".into())]);
    let m = install::installed(h.plugins.path())
        .remove("demo")
        .unwrap()
        .manifest;
    assert_eq!(
        h.approvals().get("demo"),
        Some(&sicompass_sdk::plugin_abi::approval_fingerprint(&m))
    );
    let list = lines(h.store.fetch());
    let installed = t_with("store-state-installed", &[("version", "1.0.0")]);
    assert!(has(&list, &format!("demo, {installed}")), "{list:?}");
    assert!(!has(&h.entry(), "<button>approve:"), "{:?}", h.entry());

    // A new version on disk declaring more is a new line, so it asks again.
    install_by_hand(
        &h,
        &plugin_json_with("1.0.1", r#""process": ["git", "ssh"]"#, "0.1.0", ""),
    );
    assert!(
        has(&h.entry(), "<button>approve:demo</button>"),
        "{:?}",
        h.entry()
    );
}

/// `demo` in a folder this computer's configuration provides, with `h`'s Store
/// told about that folder. The returned guard keeps the folder alive.
fn provide_by_system(h: &mut Harness, manifest: &str) -> tempfile::TempDir {
    let system = tempfile::tempdir().unwrap();
    let dir = system.path().join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.json"), manifest).unwrap();
    std::fs::write(dir.join("plugin"), PROGRAM).unwrap();
    let store = std::mem::take(&mut h.store);
    h.store = store.with_system_plugin_dirs(vec![system.path().to_owned()]);
    system
}

#[test]
fn a_plugin_the_configuration_provides_is_shown_and_never_changed() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "2.0.0", r#""process": ["git"]"#));
    let mut h = harness(&server, &keys);
    // The user's own, older copy, which the system one hides.
    install_by_hand(&h, &plugin_json("1.0.0", "", "0.1.0"));
    let system = provide_by_system(
        &mut h,
        &plugin_json("0.9.0-dev", r#""process": ["git"]"#, "0.1.0"),
    );

    let list = h.open_programs();
    let state = t_with("store-state-system", &[("version", "0.9.0-dev")]);
    assert!(has(&list, &format!("demo, {state}")), "{list:?}");

    let entry = h.entry();
    let path = system.path().join("demo").display().to_string();
    assert!(
        has(&entry, &t_with("store-system", &[("path", &path)])),
        "{entry:?}"
    );
    // No approval asked, and nothing the Store would do to it: a newer release
    // is listed, but installing it would be hidden behind this copy.
    assert!(!entry.iter().any(|l| l.contains("<button>")), "{entry:?}");

    // Pressed anyway (an old list on screen): refused, and nothing written.
    h.press("update:demo");
    h.press("uninstall:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    assert!(h.fired().is_empty(), "{:?}", h.fired());
    let refused = t_with("store-system-refused", &[("name", "demo")]);
    assert!(has(&h.entry(), &refused), "{:?}", h.entry());
}

/// The approval fingerprint of `demo` as it is on disk now.
fn demo_fingerprint(h: &Harness) -> String {
    let m = install::installed(h.plugins.path())
        .remove("demo")
        .unwrap()
        .manifest;
    sicompass_sdk::plugin_abi::approval_fingerprint(&m)
}

#[test]
fn the_store_records_the_approval_of_what_it_installs_and_forgets_it_on_uninstall() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    let mut h = harness(&server, &keys);
    // Whatever else the file holds is kept.
    std::fs::write(h.settings(), r#"{"Store": {"serverUrl": "x"}}"#).unwrap();

    h.open_programs();
    h.press("install:demo");
    assert_eq!(
        h.approvals().get("demo"),
        Some(&demo_fingerprint(&h)),
        "Install is the approval"
    );
    let first = demo_fingerprint(&h);

    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.1.0",
        r#""allowedHosts": ["example.com", "second.example"]"#,
    ));
    h.press("refresh");
    h.settle();
    h.press("update:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.1.0"));
    assert_ne!(demo_fingerprint(&h), first);
    assert_eq!(
        h.approvals().get("demo"),
        Some(&demo_fingerprint(&h)),
        "Update approves what it asks for now"
    );

    h.press("uninstall:demo");
    assert_eq!(h.approvals().get("demo"), None);
    let text = std::fs::read_to_string(h.settings()).unwrap();
    let root: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(root["Store"]["serverUrl"], "x", "{text}");
}

#[test]
fn an_install_whose_approval_cannot_be_saved_says_so_and_leaves_the_file_alone() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(
        &keys,
        "1.0.0",
        r#""allowedHosts": ["example.com"]"#,
    ));
    let mut h = harness(&server, &keys);
    // Another process half-way through writing it.
    std::fs::write(h.settings(), r#"{"Store": {"#).unwrap();

    h.open_programs();
    h.press("install:demo");
    assert!(h.fired().is_empty(), "{:?}", h.fired());
    assert!(
        has(&h.entry(), "the approval could not be saved"),
        "{:?}",
        h.entry()
    );
    assert_eq!(
        std::fs::read_to_string(h.settings()).unwrap(),
        r#"{"Store": {"#
    );
}

#[test]
fn only_a_plain_name_s_data_folder_is_ever_moved_to_the_trash() {
    let data = tempfile::tempdir().unwrap();
    let mut store = StoreProvider::new().with_data_dir(data.path().join("data"));
    let outside = data.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::create_dir_all(data.path().join("data")).unwrap();
    store.uninstalled.insert("../outside".to_owned());
    store.on_button_press("trashdata:../outside");
    assert!(outside.is_dir(), "a path, not a plugin name, was trashed");
}

// ---- Updates found without opening the Store (`updates`) ---------------------

impl Harness {
    /// Where `h`'s Store looks, for [`updates`].
    fn sources(&self, server: &Server, keys: &Keys) -> updates::Sources {
        updates::Sources {
            fetch: http::http_fetch(),
            store_url: format!("{}/store/", server.uri()),
            releases_url: server.uri(),
            trusted: vec![keys.store_public.clone()],
            plugins_dir: self.plugins.path().to_path_buf(),
            system_plugin_dirs: Vec::new(),
            settings: Some(self.settings()),
        }
    }
}

/// `demo` 1.0.0 installed from the Store, asking for `permissions`, then
/// 1.1.0 asking for `next` on the server.
fn installed_then_released(server: &Server, keys: &Keys, permissions: &str, next: &str) -> Harness {
    server.serve_store(keys, &keys.store_secret, &[]);
    server.serve_release(&release(keys, "1.0.0", permissions));
    let mut h = harness(server, keys);
    h.open_programs();
    h.press("install:demo");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
    server.reset();
    server.serve_store(keys, &keys.store_secret, &[]);
    server.serve_release(&release(keys, "1.1.0", next));
    h
}

#[test]
fn an_update_is_found_without_the_store_and_installed_with_its_approval() {
    let (server, keys) = (Server::start(), keys());
    let hosts = r#""allowedHosts": ["example.com"]"#;
    let h = installed_then_released(&server, &keys, hosts, hosts);
    let sources = h.sources(&server, &keys);

    let pending = updates::check(&sources);
    assert_eq!(pending.len(), 1, "{pending:?}");
    let u = &pending[0];
    assert_eq!(
        (u.name.as_str(), u.from.as_str(), u.to.as_str()),
        ("demo", "1.0.0", "1.1.0")
    );
    assert!(!u.needs_approval, "{u:?}");

    assert_eq!(updates::install(&sources, u).as_deref(), Ok("1.1.0"));
    assert_eq!(h.installed_version().as_deref(), Some("1.1.0"));
    let m = install::installed(h.plugins.path())
        .remove("demo")
        .unwrap()
        .manifest;
    assert_eq!(
        h.approvals().get("demo"),
        Some(&sicompass_sdk::plugin_abi::approval_fingerprint(&m))
    );
    h.assert_staging_clean();
    assert!(updates::check(&sources).is_empty());
}

#[test]
fn an_update_asking_for_more_access_is_found_but_left_to_the_store() {
    let (server, keys) = (Server::start(), keys());
    let h = installed_then_released(
        &server,
        &keys,
        r#""allowedHosts": ["example.com"]"#,
        r#""allowedHosts": ["example.com", "second.example"]"#,
    );
    let sources = h.sources(&server, &keys);

    let pending = updates::check(&sources);
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(pending[0].needs_approval, "{pending:?}");
    let err = updates::install(&sources, &pending[0]).unwrap_err();
    assert!(err.contains("store"), "{err}");
    assert_eq!(h.installed_version().as_deref(), Some("1.0.0"));
}

#[test]
fn an_update_of_a_plugin_never_approved_is_left_to_the_store() {
    let (server, keys) = (Server::start(), keys());
    let hosts = r#""allowedHosts": ["example.com"]"#;
    let h = installed_then_released(&server, &keys, hosts, hosts);
    // As if copied in by hand: on disk, never approved.
    std::fs::write(h.settings(), "{}").unwrap();

    let pending = updates::check(&h.sources(&server, &keys));
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(pending[0].needs_approval, "{pending:?}");
}

#[test]
fn no_update_is_found_when_the_release_is_not_newer_or_needs_a_newer_sicompass() {
    let (server, keys) = (Server::start(), keys());
    let h = installed_then_released(&server, &keys, "", "");
    let sources = h.sources(&server, &keys);

    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.0.0", ""));
    assert!(updates::check(&sources).is_empty());

    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release_with(
        &keys,
        &plugin_json("1.1.0", "", "99.0.0"),
        None,
    ));
    assert!(updates::check(&sources).is_empty());
}

/// Not installable, and not silent: the banner says what it is waiting for.
#[test]
fn an_update_needing_a_newer_sicompass_is_held_back_by_name() {
    let (server, keys) = (Server::start(), keys());
    let h = installed_then_released(&server, &keys, "", "");
    server.reset();
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release_with(
        &keys,
        &plugin_json("1.1.0", "", "99.0.0"),
        None,
    ));

    let checked = updates::check_all(&h.sources(&server, &keys));
    assert!(checked.pending.is_empty(), "{:?}", checked.pending);
    assert_eq!(
        checked.held_back,
        [updates::HeldBack {
            name: "demo".to_owned(),
            to: "1.1.0".to_owned(),
            needs_app: "99.0.0".to_owned(),
        }]
    );
}

#[test]
fn a_plugin_the_configuration_provides_is_never_an_update() {
    let (server, keys) = (Server::start(), keys());
    server.serve_store(&keys, &keys.store_secret, &[]);
    server.serve_release(&release(&keys, "1.1.0", ""));
    let mut h = harness(&server, &keys);
    let system = provide_by_system(&mut h, &plugin_json("1.0.0", "", "0.1.0"));

    let mut sources = h.sources(&server, &keys);
    sources.system_plugin_dirs = vec![system.path().to_owned()];
    assert!(updates::check(&sources).is_empty());
}
