# Project Instructions

## Environment (Nix: NixOS, other Linux, and macOS)

The whole toolchain comes from the flake dev shell in [flake.nix](flake.nix).
Nothing is installed system-wide.

`flake.nix` also exposes `packages.default`, so `nix build` and `nix run`
produce the installable Linux package. It reads the version from
`[workspace.package]` in `Cargo.toml`, so there is only one version to bump.

- **Check once per session**, then stick with the answer: `command -v cargo`.
  - Non-empty: the shell was launched from inside `nix develop`, so run
    `cargo test ...` directly.
  - Empty: prefix every toolchain command with `nix develop -c`, e.g.
    `nix develop -c cargo test -p sicompass-tutorial`.
- `nix develop -c <cmd>` always prints a `warning: Git tree ... is dirty` line on
  stderr first. That warning is noise, not a failure.
- Crate package names differ from directory names: `lib/lib_<x>` is package
  `sicompass-<x>`.
  Crates under `src/` keep their directory name. `cargo test -p` takes the
  package name.
- Editing `flake.nix` itself: see [.claude/rules/nix-flake.md](.claude/rules/nix-flake.md).

## The user tests first, then the patches go

The user tries every change by hand before it is committed. So a task ends with
a plain `cargo build -p sicompass` in this checkout succeeding, with no
`SICOMPASS_PLUGIN_PATH=` or any other workaround: that build also builds every
sibling plugin (`src/build.rs`), and it is the one the user runs.

- While an SDK or renderer change is unpublished, the local `[patch]` sections
  stay **on**: `[patch.crates-io]` for the SDK in this repo, in
  `../sicompass-ui` and in **every sibling plugin checkout** that fails without
  it (a plugin using new API, such as `../filebrowser-plugin-sicompass`), and
  the `sicompass-ui` patch here.
- They are commented out again only as part of a commit, after the user has
  tested, never as tidying at the end of a task.
- If that build fails in a sibling checkout, switch its patch on. Do not hand
  the user a command that skips the plugins.

## Sibling repos

sicompass is being split into sibling repos under the same parent directory,
all driven from this checkout. [.claude/repos.json](.claude/repos.json) lists
them. So far:

- `../desicompass`, the Wayland compositor, together with the NixOS module
  (`services.desicompass.*`) that wires it, the app and the greeter into a
  session.
- `../loginsicompass`, the greetd login screen.
- `../sicompass-ui`, the renderer shared with the greeter, with the shaders
  and the embedded fonts. A git dependency, see "the sicompass-ui split" below.
- `../sicompass-plugin-sdk`, the SDK and the plugin kit (on crates.io).

The Store (`lib/lib_store`, package `sicompass-store`) installs plugins from
the signed store list `lib/lib_store/store.json`. Edit it only through
`/store`, which re-signs it with `~/.config/sicompass/store.key`. Never read or
print that key. See [docs/plugin-platform.md](docs/plugin-platform.md) §8-9.

`/commit-and-push`, `/release`, `/sync` and `/update-cargo` take a repo name as
their first argument and then follow that repo's own copy of the skill (see
[.claude/repo-selection.md](.claude/repo-selection.md)). `/split-repo` moves a
crate out, keeping its history. Edits under `../<repo>` fire this repo's hooks,
and `run-tests.sh` runs the suite of the repo that owns the edited file.

## Code Style

### Documentation prose (`README.md`)

In `README.md`, do not use em dashes or semicolons. Use commas instead, or
split into separate sentences (parentheses are fine for true parentheticals).
The help texts have the same rule and more, see below.

## Help texts: the tutorial and the beginner's manual

Four texts tell a user what the keys do. Keep them true in the same change as
anything they describe: a key, a mode, an element type or its mark in the list
prefix, or what is said after an action.

- **The tutorial** (`lib/lib_tutorial`, hands-on, the app only). Rules:
  [docs/tutorial-guidelines.md](docs/tutorial-guidelines.md), summed up in
  [lib/lib_tutorial/CLAUDE.md](lib/lib_tutorial/CLAUDE.md).
- **The beginner's manual** (Tab, `manual-NN` in `../sicompass-ui/locales`, short
  and linear). Rules: `../sicompass-ui/docs/manual-guidelines.md`.
- **The modes manual** (Ctrl+Shift+M, `modes-manual-<mode>` in
  `../sicompass-ui/locales`): one line for every mode, opened on the one you are in. A
  new, renamed or changed mode gets its line there in the same change, also a mode by
  name only, such as insert scroll mode. Rules: "The modes manual" in
  `../sicompass-ui/docs/manual-guidelines.md`.
- **The login screen's manual** (`login-manual-NN` in `../loginsicompass/locales`),
  under the manual's rules.

Every string is in all four languages, with no em dashes and no semicolons. Tests
hold that in each repo. A soft hook,
[.claude/hooks/check-help-texts.sh](.claude/hooks/check-help-texts.sh), reminds
once per file when an edit to keys or speech (sicompass-ui's shortcuts, handlers,
element mode, events and locales, the greeter's page) left a text that describes
it unchanged. It never blocks: update the text, or say in your reply why it needs
nothing. Check `README.md` too when a feature it lists changes.

## Generated files that are committed

Two things are generated by a script and committed, rather than built:

- `assets/icons/*` and `src/wix/Product.ico` —
  [scripts/gen-icons.sh](scripts/gen-icons.sh). Rerun after editing either
  master SVG. The 256 px PNG is also the window icon, which the renderer
  embeds from its own copy: copy it into `../sicompass-ui/assets/icon-256x256.png`
  too, tag that repo, and move the pin. `tests/packaging.rs` fails until you do.
- `THIRD-PARTY-LICENSES.html` — `cargo about generate about.hbs`. `licenses.yml`
  fails if it drifts.

(The compiled shaders moved with the renderer to `../sicompass-ui`, whose
`scripts/gen-shaders.sh` regenerates them.)

Each script's header explains why it is not a build step. The short version:
they change about once a year, and the alternative is putting a non-Rust
toolchain on the critical path of every build on three CI runners, in the Nix
derivation, and on every contributor's machine.

## Architecture: standalone binary

Shaders, fonts and every provider asset are compiled into the executable
(`shaders.rs` and `fonts.rs` in the sicompass-ui repo, and `include_bytes!` in
each provider crate). `fonts/` here holds only the font license texts, which
every package must ship because the fonts are inside the binary.
`tests/packaging.rs` checks them against `sicompass_ui::fonts::LICENSES`. There is no runtime resource tree and nothing is located
relative to the executable, which is what makes one binary work from an archive,
a `.deb`, an `.rpm`, an AppImage, a macOS `.app`, the Windows MSI and Nix
without a wrapper script. The top-level `assets/` holds packaging inputs only
(icons, the `.desktop` entry), and `src/tests/packaging.rs` enforces
that.

**A file the app reads at runtime belongs in the crate that owns it**, not in
`assets/`: put it in `lib/lib_<x>/assets/`, `include_bytes!` it, and publish it
in `register()` with `sicompass_sdk::assets::register_bytes("<provider>", "<file>", BYTES)`.
Refer to it as `asset:<provider>/<file>` wherever a path used to go — an
`<image>`/`<link>` tag, `dashboard_image_path()` — and the host resolves it. A
plugin does the same, with its files in `<plugin_dir>/assets/`; see
[docs/process-plugins.md](docs/process-plugins.md).

Shipping a loose file instead means editing **four** hand-maintained lists that
nothing verifies (`include` in `dist-workspace.toml` reaches the archives only,
plus the cargo-packager `resources`, the `generate-rpm` assets and
`wix/main.wxs`). That is what made every release up to 0.1.8 unable to start.
See [docs/releasing.md](docs/releasing.md).

## Architecture: paid cloud sync

The app's half of the commercial client is `lib_store`'s `payments` module
(certificates, checkout, the tier pages' controls, redeem tokens, usage), shown
in Store > tiers. The server is the **separate, private** repo `../server` (the
Ed25519 signing key must never sit in GPL client code).

The syncs themselves are the plugins'. Notes and project management are
plugins now (`../notes-plugin-sicompass`, `../projectmanagement-plugin-sicompass`)
and sync the way a third party's plugin would, with the `sicompass-sync`
library (`sicompass-sync/` in `../sicompass-plugin-sdk`, which has no payment code
despite its old name, `sicompass-payments`). The app gives a plugin two
things through `sicompass_sdk::plugin::license`: where the user stands with a
tier (`license::standing`), and the redeem token, only for the tier its
`plugin.json` names as `service` (`license::token`, gated by
`Grants::service_tier`).

Four things are easy to get wrong here:

- **The paywall is on the service, never on the data.** `payments/cert.rs`
  says verification is display-only, and that stays true: a plugin shows and
  saves the user's data whatever `license.standing` says. Only the copy on our
  server is gated.
- **A token is for one plugin's own service.** `license::token` answers only
  for `service.tier`. Widening it would hand every plugin the user's
  credential for a server that holds their data. This is the app's manners,
  not a boundary: a plugin is a program with the user's rights, and could
  read `settings.json` itself. Keep the manners anyway.
- **Tier pages are served from the Store's own tree**, not grafted into
  another provider, so a refresh after redeeming keeps the page (and the typed
  token) where it was.
- **A service switch shows only while its tier is held.** The checkbox a
  plugin names as `service.switch` ("enable cloud sync") is hidden until the
  user pays (`programs::follow_services`). The Store ticks it in
  `settings.json` at a redeem and at an install while the tier is held
  (`sicompass_store::service_switches`), never at a renewal, and nothing
  unticks it. The app follows the file, because in a session the Store runs in
  the superkey.

The sync is two-way. Every object in a store has a Merkle hash
(`sicompass_sync::merkle`, a wire format both plugins and the server share), so
both sides can tell which objects are out of date. A plugin merges another
computer's changes into its store itself (three-way, against the copy both last
agreed on), and never writes a merge over an edit made while it ran. The server
never merges: it refuses an upload whose `base` is no longer what it holds
(409), and `plugin_backups.updated_at` is each plugin's last change there.

## Architecture: plugins

A plugin is a program of its own: the app starts it (one process per tab it is
opened in) and talks to it over its stdin and stdout
(`sicompass_sdk::plugin_ipc`). The host is `src/plugin_host/`. Follow
[docs/process-plugins.md](docs/process-plugins.md). Easy to get wrong:

- **It is asleep until the user goes into it.** The list of programs shows it
  from a snapshot of an earlier start, and its row is empty. A new call in
  `ProcessProvider` has to say whether it starts the plugin or answers without
  it. One the app makes of every program, or every frame, must not start it.
- **It runs with the user's rights.** `plugin.json` permissions are what it
  declares, shown in the Store and approved by the user (the fingerprint is
  prefixed `process;`), never limits the app enforces. Do not describe them as
  a sandbox anywhere.
- **The app waits for every call**, on its UI thread, with no deadline. Slow
  work belongs on the plugin's own thread, reported through `poll`. The one
  exception is a canvas frame (a game, protocol 1.6): at most one is
  outstanding, and the window draws the last one until it comes (`CanvasPipe`).
- **The tests run the real plugins.** `src/Cargo.toml` pins each
  plugin repo by git rev as a dev-dependency, `examples/plugin_<name>.rs`
  makes it a program, and `tests/fixtures/plugins/<name>` holds its
  `plugin.json`, `locales/` and `assets/` (if it has any) from that same rev. Move the rev and refresh the
  folder together. Claude and the web browser get an environment with no real
  `claude` or Chrome to find (`no_programs_env`, `fake_chrome::dir`).
- **`SICOMPASS_PLUGIN_PATH`** names plugin folders the computer's configuration
  provides (the desicompass dev session's plugins, built from local checkouts).
  They win over the user's copy, run without approval and the Store leaves them
  alone. A **debug build** sets it itself when it is unset
  (`dev_plugins`): every sibling `<x>-plugin-sicompass` with a
  `target/debug/<x>-plugin` is linked into `target/dev-plugins/`. A debug
  `cargo build` here also runs `cargo build` in every sibling checkout
  (`src/build.rs`, only when one's sources changed, and a checkout that does
  not build fails the build), so `cargo build` here is all it takes to run
  both. `SICOMPASS_PLUGIN_PATH= cargo build` skips the plugins, and
  `SICOMPASS_PLUGIN_PATH= target/debug/sicompass` runs the Store's copies. Discovery goes through the SDK's `installed_plugins::discover_all`
  everywhere, never `plugins_dir()` alone.
- WASM components (0.2) are gone: `"type": "wasm"`, or no `type`, is refused
  with "update it from the Store".

## Architecture: video

A `<video>` row plays in the window, like a picture. The player is in the renderer
(`sicompass-ui`'s `video.rs`) and has no decoder, so the greeter links none. The app
registers FFmpeg (`src/video_ffmpeg.rs`, `sicompass_ui::video::register_backend`).
Every build has it, there is no on/off feature. `bundled-ffmpeg` only says how it links:
statically in CI and releases, from `scripts/setup-ffmpeg.sh` and `.ps1`, which run before
cargo the way the FreeType scripts do. See [docs/video.md](docs/video.md).

## Architecture: text fields

Every editable value is an `<input>`, edited by the app's shared Insert mode
(wrapping, wrap-aware Up/Down, selection, one background block, Ctrl+Enter
newline). A surface that edits text itself (a dashboard) builds on
`sicompass_sdk::input` rather than its own string and caret. Follow
[docs/multiline-input.md](docs/multiline-input.md).

## Releasing

See [docs/releasing.md](docs/releasing.md) for the tag-to-artifact pipeline,
the pre-release checklist, and the post-release smoke test.

desicompass and loginsicompass have their own, smaller pipeline for Linux, and
each has its own `/release <repo>`. The order across the repos is in
[docs/releasing.md](docs/releasing.md#the-session-repos).

## Testing

- If tests fail, fix the code — never leave a task with failing tests.

## Test Integrity

- Never remove or weaken test assertions to make a failing test pass. Fix the code instead.
- If a test itself is genuinely wrong and needs changing, **ask the user first** before modifying it.

## Architecture: Unified undo/redo (TimelineEntry model)

All reversible actions flow through `sicompass_sdk::timeline::TimelineEntry`.
When working on undo/redo, or adding any reversible provider action, follow
[docs/undo-redo-timeline.md](docs/undo-redo-timeline.md): the entry variants and
their coalescing rules, per-tab `Timeline` ownership, the `Provider` trait
hooks, the irreversibility caveats, and the legacy-stack migration state.

## Architecture: SDK boundary (hard rule)

Neither the `sicompass` app crate (`src/**`, outside `src/tests/` and
`src/examples/`) nor the renderer
crate `sicompass-ui` (the sicompass-ui repo, which enforces it with its own
Stop hook) may import any `lib_*` crate directly. All communication flows through `sicompass-sdk` (the `Provider`
trait, the factory registry, setting-injection hooks) plus the thin registration
crate `sicompass-builtins`. No exceptions — this includes `sicompass-settings`,
which is reached via `sdk::create_provider_by_name("settings")` and configured
through the `Provider` trait.

Tests (`src/tests/**` and `#[cfg(test)]` blocks) may import concrete
lib crates for mock injection — these deps live in `[dev-dependencies]`.

A Stop hook (`.claude/hooks/check-sdk-boundary.sh`) enforces this automatically
at the end of each Claude turn.

## Architecture: accessibility settings in a desicompass session

Standalone, sicompass keeps the accessibility settings (screen reader, font
scale, colour scheme, language, shoulder-surfing protection) in its own
`settings.json`, over `/etc/sicompass/accessibility.json`. In a desicompass
session (`session_mode::is_session_mode()`) they are one machine-wide object
shared with the superkey and the login screen instead, both ways:
`/var/lib/sicompass/accessibility.json`, read and written through
`sicompass_ui::accessibility::SharedAccessibility`
(`programs::session_accessibility`, carried by `boot::ProgramsHooks`). The
desicompass NixOS module makes that directory writable by a `sicompass-a11y`
group holding the greeter and the users.

- In a session these are not sicompass's to change: its settings page has no
  rows for them (`Provider::set_external_setting_keys`, which hides even the
  built-in colour scheme radio). The superkey and the login screen change them.
  sicompass applies the shared values at startup
  (`programs::apply_shared_accessibility`) and follows every change made
  elsewhere, every frame (`programs::follow_shared_accessibility`).
- Below the shared file sits `/etc/sicompass/accessibility.json`. Every save
  and every change followed from elsewhere is logged (`accessibility:` in the
  journal).
- sicompass is the session's only owner of Orca. The superkey writes the
  `screenReader` switch; sicompass starts and stops the screen reader.
- The tutorial and the Store are the superkey's in a session too: sections of
  the superkey's list (Super+T, and Super+S twice quickly, Super+S alone
  being its settings),
  and sicompass does not load them (`programs::SESSION_OWNED_PROGRAMS`).
- The superkey's Store tells sicompass nothing. The Store records approvals
  in `settings.json` and trashes data folders itself, in whichever process
  runs it, and sicompass follows the plugin folders and the approvals
  (`programs::follow_plugins_folder`, every frame, throttled to a second).

## Architecture: the greeter

The greetd login screen is its own repo, `../loginsicompass`
(github:friendlyflow/loginsicompass), a separate binary that draws with the
app's renderer (`sicompass-ui`) and must never link this app crate. Its
`docs/greeter.md` covers the page it shows, the greetd conversation, user and
session enumeration, the password's lifetime, the GPU-failure supervisor, and
how to run it nested without touching the boot path.

## Architecture: the sicompass-ui split (hard rule)

The renderer lives in its own repo, `../sicompass-ui`
(github:friendlyflow/sicompass-ui), and this workspace depends on it by git
(`rev` between releases, `tag` at a release). Its `CLAUDE.md` is the full
reference. Work on the renderer and the app together by uncommenting the
`[patch."https://github.com/friendlyflow/sicompass-ui"]` section at the bottom
of `Cargo.toml`, and comment it out again before committing. It is shared by
two binaries: the `sicompass` application and the `loginsicompass` greetd
greeter. It holds the SDL3 window, the Vulkan device, font rasterisation, the
list layout, the key handlers and the AccessKit bridge. The app crate (`src/`) keeps
what only an *application* has: the provider catalogue and the `settings.json`
that selects from it (`programs`), the plugin host (`plugin_host`), the
self-updater and the Windows Start Menu entry.

**`sicompass-ui` must not depend on `sicompass-builtins`, `sicompass-updater`
or `reqwest`.** That is the rule the split exists to enforce: linking
the application into a login screen cost 465 crates, including a bundled SQLite,
a headless-Chromium driver, an IMAP client and an SMTP client, none of which a
login screen ever calls. The sicompass-ui repo's Stop hook checks this.

Where the renderer needs something only the embedder can answer, it asks:

- `registry::HostHooks` — twelve methods, every one defaulting to a no-op, stored
  on `AppRenderer`. The app installs `boot::ProgramsHooks`; the greeter takes
  the defaults, which are all correct for something with no settings file, no
  updater and no tabs. Integration tests must install the app's hooks too (see
  `app_renderer()` in `tests/integration.rs`), or opening a tab silently builds
  an empty provider set.
- `http::register_body_fetcher` — an HTTP client for following `<link>` and for
  `<image>` values that are URLs. Same shape as
  `sicompass_sdk::register_url_fetcher`. Unregistered, an HTTP link reports that
  it cannot be followed and the node still renders.
- `app_state::AppConfig` — everything the window used to hardcode (title,
  `app_id`, size, custom titlebar, maximized, fullscreen, icon, font scale).
  `Default` reproduces the application exactly, and a test asserts it, so a
  field added here must default to whatever the line it replaced did.

Because `AppState` now belongs to another crate, Rust's orphan rule stops the
app adding an inherent `AppState::new()`. Application startup is the free
function `boot::app_state()` instead.
