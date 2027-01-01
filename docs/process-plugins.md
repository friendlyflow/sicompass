# Plugin processes

A plugin is a program of its own. sicompass starts it, talks to it over its stdin
and stdout, and lets it go when the tab closes. This document is the host side:
what the app does with a plugin process, and why it does it that way.

If you are writing a plugin, start with the SDK's `sicompass_sdk::plugin` module
(the `Plugin` trait and `main!`) in the [sicompass-plugin-sdk][sdk] repo, and with
any plugin repo as an example (`salesdemo-plugin-sicompass` is the smallest).

[sdk]: https://github.com/friendlyflow/sicompass-plugin-sdk

## Why a process

Until 0.2.x, plugins were sandboxed WebAssembly components (`docs/wasm-plugins.md`
in git history).
The sandbox was real: a component could reach only the host functions linked into
it, so `plugin.json`'s permissions were enforced by construction. It also cost a
great deal. Every capability a plugin wanted (a PTY, a socket, a child process with
a private pipe, a browser sign-in, background work) had to be a host function first,
and the plugins grew a second copy of their logic for the sandbox beside the
native one their tests used.

A plugin process has neither problem. It is ordinary Rust with `std`: threads,
files, sockets, programs and the network work the way they work everywhere. What
it gives up is the sandbox. **It runs with the user's rights**, like any program
they start.

That has consequences, accepted on purpose:

- `plugin.json`'s `permissions` say what the plugin means to do. The Store shows
  them before install, but nothing here enforces them.
- A plugin can read `settings.json`, which holds other providers' secrets and the
  user's licence certificates. The token scoping in `license.token` is the app's
  manners, not a boundary.
- No Mac App Store or iOS build: Apple forbids running downloaded native code.
- One build per platform in every release.

## The shape of it

| Piece | Where |
|---|---|
| The protocol: records, messages, framing | `sicompass_sdk::plugin_ipc` (SDK `src/plugin_ipc/`) |
| The plugin side: `Plugin`, `main!`, the runtime | `sicompass_sdk::plugin` (SDK `src/plugin/`) |
| Starting a plugin, the channel, letting it go | `src/plugin_host/channel.rs` |
| What a plugin asks the app, and the answers | `src/plugin_host/services.rs` |
| The `Provider` it wears | `src/plugin_host/provider.rs` |
| Discovery and instantiation | `src/programs.rs` (`instantiate_user_plugin`) |

`ProcessProvider` implements the SDK's `Provider` trait, so the rest of the app
cannot tell a plugin from a compiled-in built-in. The app calls `tick` for every
provider on every frame, so one `poll` call answers what five trait methods ask,
and the answer is cached. Values that never change come from one `describe`
call.

## The protocol

Each message is a little-endian `u32` byte count, then the message in postcard
(`plugin_ipc::Message`). Either side may call the other at any time, so every call
carries an id and its reply names it.

1. The plugin speaks first: `Hello { protocol, name }`. The app refuses a plugin
   whose protocol major differs from its own (`PROTOCOL_VERSION`, now `1.11`) and
   says "update it from the Store". It keeps the version the plugin named
   (`Channel::speaks`).
2. The app calls with `Call { id, request }`. There is one `Request` per thing a
   provider does, the same set the WIT `provider` interface had, plus
   `LocaleChanged`, (1.1) `CannotAddHere`, (1.2) `AllowsScrollPrefetch` and
   (1.3) `StartExtendedSearch`, `TakeExtendedSearchItems` and
   `StopExtendedSearch`, (1.4) `Completions`, and (1.5) `DashboardMouse`, a
   click, a drag or a wheel notch on the interactive dashboard, at a cell
   (`Plugin::dashboard_mouse`, which the terminal turns into the mouse
   reporting a program asked for). The app keeps the right button for itself.
   And (1.6) `CanvasSpec` and `CanvasFrame`, a canvas in place of the cell
   grid, see [A canvas](#a-canvas-games) below, and (1.7) `DashboardRules`,
   asked right after each `DashboardRender`: thin lines the app draws along
   the grid's cell edges, 1 px like its header line, for a table's borders
   (`Plugin::dashboard_rules`). A box-drawing glyph would take a whole row of
   its own for each line. And (1.8) `FieldActions` and `ApplyFieldAction`,
   what Ctrl+: in Insert offers to do with the field being edited and its
   highlighted text, see [Ctrl+: in a field](#ctrl-in-a-field) below. And (1.9)
   `VisualHere`, `VisualBegin`, `VisualEnd`, `PasteRows`, `StartFileJob`,
   `TakeFileJob` and `StopFileJob`, one action on many rows and files moved in
   the background, see [Visual mode](#visual-mode-many-rows-at-once) below. And
   (1.10) `TrashHere` and `FileOf`, and from the plugin `TrashList` and
   `TrashForget`, for [trash mode](#trash-mode) below. And (1.11) no message but
   a mark, `<meta>`, on the row that is a list's meta, see
   [The meta of a list](#the-meta-of-a-list) below.
   The plugin answers with `Reply { id, response, moved_to }`.
   `moved_to` is where the plugin is now, when the call moved it (a command, an
   edit, a shell's `cd`), so `current_path` never needs a call.
3. The plugin asks with `HostCall { id, request }` for what only the app knows, and
   gets `HostReply { id, response }`. It may do so in the middle of answering a
   call, and from any of its threads.

FFON still travels as bytes in the SDK's binary codec, because it is a tree.

A minor bump adds requests at the end. A peer that does not know one cannot
read it: postcard fails on the unknown variant, and a plugin's runtime takes
the channel for broken and exits. So the app sends a request only to a plugin
whose hello names the minor that added it, and treats an older plugin like the
trait's default (`CannotAddHere` is `None` for a 1.0 plugin). The exception
is a default only safe for a plugin that could have said no:
`AllowsScrollPrefetch` is `true` in the trait and `false` for a plugin older
than 1.2, because scroll mode (`S`) then calls `fetch` for levels the user has
not opened, and a plugin whose fetch marks mail read must be able to refuse. It
opens with what the first few milliseconds load, and makes the other calls a few
per frame, so a slow `fetch` holds up the page the user is already reading.

### Rows that read the same

Two rows of one list may say the same (two notes with one text), so a text does not
always name a row. A plugin whose rows can do that puts an id of its own in front of
each, outside the `<input>`: `<id>5</id><input>text</input>`. The id is never drawn. The
app then

- keeps the cursor on the row with that id when a list is read again, also when its text
  has changed or it has moved, and puts it on the new row after an insert,
- opens the right one. `push_path` gets the row's text, as always. If another row on the
  level says the same, the app asks `fetch_subtree_parent_key` which row was opened, and
  if that answers with another id it takes the push back (`pop_path`) and sends the whole
  row to `push_path`, id and all. So: accept both forms in `push_path`, and answer
  `fetch_subtree_parent_key` with the row exactly as it is in the list.

A plugin without ids gets only texts, and of several equal rows the app takes the one
nearest to where the cursor was.

### Ctrl+F below what the user opened

Extended search (Ctrl+F) lists the tree the app holds, which for most plugins
is the current level and what the user opened before. A plugin reaches deeper
by implementing `Plugin::extended_search`: it returns a walk (a closure over the
path and its settings, not `self`), and the runtime runs it on a thread of its
own (`StartExtendedSearch`). The app takes what it found every 100 ms
(`TakeExtendedSearchItems`, at most 5 000 per take) and adds it to the list as
the user types, so nothing waits on the walk. The list reads depth first (a
folder, everything in it, then the next folder), whatever order the walk goes in:
the app puts each result under its folder, by `nav_path`. So a walk can go
breadth first, which spends its budget on what is nearest. Leaving the search sends
`StopExtendedSearch`, and the walk's next result is refused, which ends it. The
runtime caps a walk at 200 000 results whatever the plugin's own budget.

The walk returns whether it saw everything. The last batch says `cut_short`
when it did not (its own budget, the runtime's cap, a panic), and the app says
so: the search header's count reads `stopped at the limit`, and a walk that ran
over a second is announced when it ends.

A result's `nav_path` is in the plugin's own path form (`current_path`), and
Enter goes there level by level (`navigate_to_path`), as the user would. A walk
reads names, never contents, and writes nothing. The file browser's stops at
100 000 results or 30 seconds, and goes into no symlink, other filesystem,
`node_modules` or cache folder (`CACHEDIR.TAG`).

A plugin without a walk, or older than 1.3, gets the same as scroll mode:
the app fetches a few levels ahead first, unless `AllowsScrollPrefetch` says no.

### A line written for a prompt (the second `:`)

A plugin whose list ends in a prompt, an `<input>` the user writes a line in
(a shell, a chat with a program), lists `COMPOSE_COMMAND` (`compose`) in
`commands()` while that prompt is there. `:` then opens second command mode
instead of the command list: the user writes the line, and the app asks
`Plugin::completions` once (`Completions`) for what to offer under it. `words`
are completed at the caret (the terminal's programs, Claude's skills as
`/name`), `lines` replace the whole line (what was run or sent before). The app
filters them as the user types and shows the words first: a word when it starts
with the word at the caret (leading punctuation aside, so `rev` finds
`/review`), a line when it loosely matches the whole line. Tab takes the
highlighted row. Enter takes it too, then puts the line in the prompt through
`set_input_value` and starts editing it there, so a second Enter runs or sends
it. Only a line no row matches goes in as written. Escape leaves the prompt as
it was.

A plugin older than 1.4 is never sent `Completions`, and could not have listed
`compose`, so its `:` does what it did.

### A canvas (games)

An `Interactive` plugin can draw a canvas instead of a cell grid, for a game.
The SDK's `canvas` module has the types and its docs, and
`sicompass-plugin-sdk/examples/canvas-plugin` is a small one to start from.

- On the dashboard's first frame of a visit the app asks `Plugin::canvas_spec`
  (`CanvasSpec`) once. `None` keeps the grid. A spec gives a size (`Fit`, a
  fixed number of units the app letterboxes, or `Fill`, the window in logical
  pixels), the sprites (RGBA, or a picture in the plugin's own `assets/`), the
  sounds (16-bit PCM, or a WAV in `assets/`), whether pictures are smoothed
  when scaled, and what the screen reader finds on it.
- Every frame the app sends a `CanvasInput`: the time since the last, the key
  downs (with whether the keyboard repeats them), the key ups and the mouse in
  canvas units, the keys held now, the colours when they change, the reduce
  motion setting and the focus. The plugin answers a `CanvasFrame`: drawing
  operations (clear, rectangles with rounded corners and rotation, lines,
  sprites with a part, a tint, a rotation and a mirror, text), sound operations
  (play a clip on a voice with a gain and a pan, change or stop a voice), what
  to say now, what the screen reader finds from now on, `idle` (nothing moves
  until something happens, so the app stops asking) and `leave`.
- Every key goes to the canvas, except the app's: double Ctrl+C leaves, and
  the tab keys stay the app's. Losing the window lets go of every held key,
  with a key up each. The app says the canvas's description and how to leave it
  on entering.
- The app mixes the sounds itself, 16 voices at most, and stops them when the
  canvas is left. Without an audio device a game runs silent.
- A picture or a sound that is another plugin's asset is left out and reported.
  Limits are in `sicompass_sdk::canvas` (`MAX_SPRITES`, `MAX_SOUNDS`,
  `MAX_OPS` and so on). A spec over them is refused with an error row.

A canvas frame is **the one call the app does not wait for**. At most one
frame is asked for at a time (`CanvasPipe` in `plugin_host/provider.rs`). The
app waits 4 ms for it, so a game that answers in time is drawn at once. If the
frame is not there, the app draws the last one and keeps what happens meanwhile.
Those inputs go together as the next frame, with their time summed. A slow
frame therefore costs a frame of delay, never a frozen window. `tick` does not
poll while a frame is outstanding, because the poll would wait behind it.
Leaving waits for the frame still being drawn, at most 5 seconds after it was
asked for. A plugin that has not answered by then is stopped, so double Ctrl+C
always leaves.

A plugin older than 1.6 is never asked, and keeps its grid. A canvas plugin
draws something in `dashboard_render` too (`canvas::needs_newer_app`), which an
older app shows instead.

**Text in a font of the computer's (1.8).** `CanvasOp::StyledText` draws a line
in a family installed on the computer, bold, italic and underlined, for a page
laid out to the letter (the word processor's). Its `y` is the baseline and its
`size` the em, as in a PDF. The app finds the family with the SDK's
`fonts::face` (feature `system-fonts`, fontdb on all three platforms), and a
plugin that measures with the same function breaks its lines where the app
draws them. A family that is not installed is tried through fonts of the same
widths (`fonts::SUBSTITUTES`: Times New Roman and Liberation Serif, Calibri and
Carlito), then the app's DejaVu Sans Mono, every glyph
`fonts::APP_FONT_ADVANCE` of an em wide. The renderer keeps up to 127 such
faces, rasterised at 24 pt into the shared glyph atlas.

### Ctrl+: in a field

In Insert, Ctrl+: opens a list to search from the field being edited. A 1.8
plugin can put its own rows first: `Plugin::field_actions` gets a
`sicompass_sdk::input::FieldContext` (the field's text, its caret, the other
end of its selection, and the row it is in) and answers `ListItem`s. Enter on
one calls `Plugin::apply_field_action` with its `data` and the same context, and
the `input::Edited` it returns (text, caret, selection) replaces the field,
which stays in Insert. `None` leaves the field as it was. A plugin older than
1.8 is never asked.

`FieldContext.row` is the row as the plugin sent it when Insert began, with
its `<src=N>` and its markup, even after the user typed. So the plugin can
tell which element is edited. In a list with `"markup": true` the field holds
the row's text only (`sicompass_sdk::markup::field_text`: the tags and the
pictures left out, the escapes undone), never HTML, and the text saved is that
plain text. The plugin merges it back into its own markup. The word processor
does: an action such as bold changes the paragraph and saves it at once
(through its own undo entry), says so, and asks for a refresh, which the list
shows when Insert ends. The field keeps the same text and selection.

### Visual mode: many rows at once

`v` puts a checkbox on every row of a list, and one action works on all checked
ones. The app draws the boxes and does the checking, the search and the shared
edit. A 1.9 plugin says where it is offered and does the work row by row:

- `Plugin::visual_here`: whether the current path has it. Rows without an
  `<input>` get no box.
- `Plugin::visual_begin` and `visual_end` stand around the calls of one action
  (`commit_edit`, `delete_item`, `paste_rows`, and `undo` or `redo` of each), so a
  plugin that writes a whole file for every change writes once, in `visual_end`.
  An error there means nothing was written, and the app records no undo step.
  Rows are deleted from the last to the first, so an address by line number
  stays right.
- `Plugin::paste_rows(after, rows)`: insert whole rows with everything under them
  after the row `after`, and record the undo in `take_timeline_entries`. The rows
  may come from another program.
- `Plugin::file_desk`: for a plugin whose rows are files. With
  `desktop::Trash` in it, the runtime copies, cuts, deletes and restores files
  itself (`sicompass_sdk::file_job`) on a thread of its own, for one row as
  well as for many, and the plugin has nothing more to write. The app follows the
  job with `TakeFileJob` and shows how far it is. `delete_item` and `copy_item`
  are then only called by an older app.

What the plugin records between the two calls becomes one `TimelineEntry::Visual`
(see [undo-redo-timeline.md](undo-redo-timeline.md)). A plugin older than 1.9 is
never asked: it has no visual mode, and its files go through `delete_item` and
`copy_item`, which the window waits for.

A rename must never land on another entry. `std::fs::rename` replaces a file
without a word on Linux and macOS, so use `file_job::rename_new`.

### Trash mode

The file browser's `trash mode` shows the system trash in place of the folder it was
opened in. The renderer's half is `sicompass-ui`'s `trash.rs`, the plugin's half the file
browser's `src/trash.rs`. Since 1.10, a plugin that does the same answers:

- `Plugin::trash_here`: the rows are the trash's now. The app then calls the mode so,
  asks before it deletes, and never joins a row with `current_path`, which stays the
  folder. A command opens it. The app sends `LEAVE_TRASH_COMMAND` for Escape, from any
  depth, and `set_current_path` leaves it too.
- **Rows carry an `<id>`**, since names in the trash are not unique. A row inside a
  trashed folder has the folder's id, `/`, and its own part. `push_path` with a whole
  row goes to its id, and `fetch_subtree_parent_key` answers with the row being looked
  into. A Ctrl+F result has the id as its `nav_path`.
- `commands` lists `REVERT_COMMAND` (which gives the key `r`) and
  `EMPTY_TRASH_COMMAND`, before which the app asks. The first item of
  `command_list_items` for it says what is in the trash. No item means it is empty.
- Between `visual_begin` and `visual_end` come `handle_command(REVERT_COMMAND, row)` or
  `delete_item(row)`, which is for good here, once for each row. Start one job in
  `visual_end`, on a thread. The revert's `ProviderOp` is taken right after.
- `Plugin::file_of(row)`: the file itself, to copy it out.

The plugin lists the trash with `desktop::trashed()` and moves and deletes with a
`FileJobRun` of its own (`FileStep::Move`, `FileStep::Purge`), which tells the app with
`TrashForget` that an item is gone. A link inside the trash is never entered or followed:
it leads to files that are not in the trash. On macOS the list needs Full Disk Access
(`NO_TRASH_ACCESS` without it), and an item's old place is known only when sicompass
deleted it.

### The meta of a list

What belongs to a whole list and not to one of its rows, such as its hash, its
sync state or a document's page size, goes in a row of its own at the top of the
list, its **meta**. Mark the row with `tags::format_meta(label)`, which puts
`<meta>` in front of its text. The app keeps it off the screen until the user
presses `m`, in every program at once, and remembers that.

- The row stays in the list that `fetch` answers. It is only not drawn, so the
  indices the app counts (`SelectPath`, a dashboard's entry path) include it.
- It is one of the first eight rows, and there is at most one in a list.
- `push_path` gets its text without the mark, like that of any row. When another
  row in the list reads the same, the app sends the row whole, mark included. So
  take the exact marked row for the meta, and its bare text only when nothing of
  the user's has that text. `fetch_subtree_parent_key` answers with the marked row.
- `delete_item` and `sync_ffon_body_children` get the marked row. Refuse the
  first and skip the row in the second.
- A list that holds only its meta gets the app's `i` row below it, like an empty
  list, unless the plugin gives it a row of its own.

An app before 1.11 does not know the mark and shows it as text, so name an app that
has it in `minAppVersion`.

### What a plugin asks the app

| Request | Why it is the app's |
|---|---|
| `GetSetting` | its own `plugin.json` settings, from the user's `settings.json` section for it. They also arrive with `Init` and through `OnSettingChange` |
| `Translate` | the app's Fluent bundles, which hold the plugin's own `locales/` in the user's language. The runtime caches them until `LocaleChanged` |
| `LicenseStatus`, `LicenseStanding`, `LicenseToken` | the Store's certificates. The token only for the tier `plugin.json` names as its `service` |
| `OpenUrl`, `OpenPath`, `Applications`, `OpenWith` | the user's desktop, the same code as the built-ins |
| `Trash`, `Restore` | the OS trash, through the app, so the undo tests' stub (`TEST_NO_TRASH`) covers plugins too |
| `TrashList`, `TrashForget` | what is in the OS trash, of every disk, and taking away what the system noted about an item whose file has left it |
| `OauthRedirect` | a browser sign-in on a loopback port the app opens once, ended when the plugin goes |
| `Rendered` | a page the plugin rendered for a link (`"rendersPages"`), taken only for URLs it was asked about |

Everything else is the plugin's own business: files, programs, sockets, HTTP.

A plugin with a paid service can name the checkbox that switches it on as the
service's `switch` (`"service": { "tier": "friendlyflow/cloud", "switch":
"notesCloudBackup" }`). The app then shows that row only while the user holds
the tier, and the Store ticks it when the user pays. The plugin hears it like
any of its settings, through `OnSettingChange`.

## Starting and stopping

`Channel::spawn` starts `<plugin dir>/<entry><EXE_SUFFIX>` in its own directory,
with stdin, stdout and stderr piped (and `CREATE_NO_WINDOW` on Windows). `entry` has
no extension in `plugin.json`, so one manifest serves every platform.

- **stdout is the channel.** The plugin runtime moves the real stdin and stdout to
  private descriptors before any plugin code runs, points fd 0 at `/dev/null` and
  fd 1 at stderr. So a `println!` lands in the log, and a program the plugin starts
  with inherited stdio (git, the claude CLI) cannot read the app's messages
  (`sicompass_sdk::plugin` `stdio.rs`).
- **stderr is the log**, line by line into tracing (`target: "plugin"`), with the
  last lines kept to say why a plugin stopped.
- **ETXTBSY.** A just-written executable (the Store installing one, a test copying
  one) is briefly held open for writing by any process another thread forks in the
  meantime, and executing it fails. The spawn is retried for a few milliseconds.
- **One process per tab it is opened in.** The app builds a provider set per tab, and
  each opened plugin gets a process of its own there. A process starts in
  milliseconds, so there is no shared plugin process and no state shared between
  tabs. Only the active tab's providers are ticked.
- **Started when it is opened.** A plugin in the list of programs is asleep
  (`ProcessProvider::open_asleep`): there is no process, and its row is empty. Going
  into it fetches its rows, and that call starts it (`ProcessProvider::wake`). So does
  any other call that needs it: a path, a command, an edit, its dashboard, a link
  waiting for a page it renders. Asking what a program nobody opened cannot have
  (`tick`, a changed setting, trash or visual mode, timeline entries) does not.
  Once started it runs until the tab closes.
  - A tab restored inside a program, or opened there with Ctrl+T, starts that one
    (`AppRenderer::rebuild_and_clamp`).
  - Ctrl+F on the list of programs searches the first rows of all of them, so it
    starts the ones that were not opened in that tab (`live_search::prepare`).
  - A plugin's background work, such as a sync, begins when it is opened. `init` reads
    the settings of that moment.
- **What the list shows before that** is a snapshot of an earlier start
  (`plugin_host/snapshot.rs`): `describe`, whether scroll mode may fetch ahead, the
  dashboard image, the start path and the commands there. It is in
  `<cache>/sicompass/plugins.json`, which can be deleted at any time, and it counts
  while the program, its `plugin.json`, the language and the app's protocol are the
  same. Otherwise the plugin is started once to ask, and let go of, so `init` has to be
  harmless then. Every start renews it.
- **Letting go.** Dropping the provider closes the plugin's stdin. The runtime sees
  the end, calls `cleanup` if the app did not, and exits, so a plugin stops what it
  started (Chrome, a shell) itself. One still running three seconds later is
  killed. Waiting for it happens on a thread of its own, so closing a tab never
  waits on a plugin. If the app crashes, the pipes close the same way.

## A slow plugin

The app calls a plugin on its UI thread and waits for the answer, as it always did
for a plugin that was a library or a script. There is no deadline: while a call
runs, the app draws nothing and takes no keys, so a plugin keeps anything slower
than a moment on a thread of its own and reports it through `poll`. A canvas
frame is the exception, see [A canvas](#a-canvas-games). The startup
handshake is the one exception, 10 seconds, so a broken executable cannot hang
loading. (`ProcessProvider::set_call_deadline` sets a limit per call, which the
tests use.)

## A broken plugin

A panic arrives as `Response::Failed` with its message (the runtime catches it,
answers, and exits, because the plugin's state is whatever it was mid-call). An
exit arrives as the end of the channel. An answer of the wrong shape is a broken
plugin too.

All of them **poison** the provider: the error is queued once for `take_error`, the
process is killed, and every later call answers like an inert provider. So does a
missed deadline, when one is set. `tick` runs
every frame, so the error is shown once, never 60 times a second. A dashboard frame
whose cell count disagrees with its grid is the one exception: it is reported and
drawn blank, without stopping the plugin, because it may be an off-by-one during a
resize.

One that no longer starts when it is opened is poisoned too, and says why each time the
user goes into it. One that does not start when it is asked what the list shows is left
out of the list.

## Installing

A release of a plugin process has one archive per platform,
`plugin-<target>.tar.gz`, named in `release.json` under `targets` by SHA-256, and
still one signature. `abi` is `process/1.0`, which an app from before 0.3 (which
ran WASM components) refuses, keeping the plugin version it has. This app refuses a
WASM release the same way, with a reason.

The Store reads `release.json`, picks this platform's archive
(`plugin_abi::plugin_target`), downloads only that one, checks it against the
signed hash, unpacks it into staging, checks the manifest against `release.json`,
makes the executable runnable, and swaps the folder in. What the user approves is
that it runs at all.

The targets: `x86_64` and `aarch64-unknown-linux-musl` (static, so one build runs on
every distribution, NixOS included), `aarch64-apple-darwin` (Intel macs are not
built any more), and `x86_64-pc-windows-msvc`.

**Approval.** A plugin process always needs the user's approval
(`plugin_abi::needs_approval`). Its fingerprint starts with `process;`, so an
approval given to a WASM plugin in 0.2 does not carry over. A plugin copied into
the plugins folder by hand has no approval either: it does not start, and its
Store entry says so, lists what it declares and offers "approve", which records
the approval and starts it, as an install would. A WASM plugin left on
disk is refused when the app starts ("update it from the Store"), and the Store
offers its program as an install. The Store's page leads with "runs as a program
on this computer, with your rights", then lists what the plugin declares, and an
update that declares more asks again.

## Plugins the computer's configuration provides

`SICOMPASS_PLUGIN_PATH` lists more plugin folders, separated like `PATH`, each
laid out like `~/.config/sicompass/plugins/` (one subfolder per plugin, as the
Store unpacks it). The desicompass NixOS module sets it for its dev session,
pointing at plugins built from local checkouts (`services.desicompass.dev.plugins`),
so `nixos-rebuild switch` puts a plugin edit into that session the way it does an
app edit.

A debug build of the app (`target/debug/sicompass`) does the same for itself
when the variable is unset (`src/dev_plugins.rs`): it links every sibling
checkout `../<x>-plugin-sicompass` that has a `target/debug/<x>-plugin` into
`target/dev-plugins/` and points the variable there. A debug `cargo build` of
the app runs `cargo build` in each of those checkouts too (`src/build.rs`,
only when a checkout's sources changed), so a plugin edit needs only
`cargo build` in sicompass, and a checkout that does not build fails it. A
checkout without a debug build keeps the Store's copy, and setting the
variable, even to nothing, turns this off, at build time as at run time.

- **Precedence.** These folders are read first and one plugin is kept per name
  (`installed_plugins::discover_all` in the SDK), so a plugin here replaces the
  user's copy of the same name. The app, the Store and the tutorial all read
  through that one function.
- **No approval.** It starts without asking (`plugin_manifest::approved_grants`)
  and is on unless the user switched it off. Whoever sets the session's
  environment can already replace sicompass itself, so asking would protect
  nothing. It is not a sandbox and not a boundary: such a plugin runs with the
  user's rights like every other.
- **The Store leaves it alone.** Its entry says the configuration provides it and
  offers no install, update, approve or uninstall. Pressing one anyway is
  refused, so a hidden second copy is never written under it.

## Testing

```sh
cargo test -p sicompass --test process_plugin   # against real plugin processes
cargo test -p sicompass plugin_host             # unit
cargo test -p sicompass-store                   # installing process releases
```

The fixtures are examples of the app crate (`src/examples/process_fixture*.rs`),
built by `cargo test`. They start a real process for every behaviour: settings,
translations, the licence token's scope, storage, config, the timeline, the
dashboard, rendered pages, the tab switcher's child pid, a panic, a hang with a
deadline set, a protocol from the future, and nothing left running after a tab
closes. The canvas has its own switches: a slow frame, a hung one and another
plugin's asset.

`tests/integration.rs` runs the real plugins. `src/Cargo.toml` pins each
plugin repo by git rev as a dev-dependency, `examples/plugin_<name>.rs` makes it a
program, and `tests/fixtures/plugins/<name>` holds its `plugin.json` and
`locales/` (and `assets/`, if it has any) from the same rev. A plugin process sees the test's environment, so the
Claude plugin gets one with no `claude` to find and the web browser one whose
`PATH` is only a fake Chrome (`tests/fake_chrome`).

A real plugin, from an unpacked release or a checkout with its executable copied in:

```sh
SICOMPASS_TEST_PLUGIN=<plugin dir> cargo test -p sicompass --test process_plugin \
  -- --ignored a_real_plugin --nocapture
```

## Markup: real HTML and CSS in rows

A plugin may put HTML tags and `<style>` rows in its FFON by adding `"markup": true` to
`plugin.json`. That makes every outside string it sends its own to escape. See
[styling.md](styling.md), and `../photoalbum-plugin-sicompass` for a worked example. The field
needs a release tool that knows it: an older `SDK_TAG` drops it from `release.json`.

A plugin whose folder is read on its own thread reports the result from `poll` with **both**
`redraw` and `needs_refresh`. The app only looks at a tick that says `redraw`, so with
`needs_refresh` alone the list stays as it was.
