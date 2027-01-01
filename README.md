# Sicompass

*A keyboard-first, accessibility-first way to use your entire computer.*

Sicompass is a free, open-source way to use your computer entirely from the
keyboard, with no mouse needed. Under the hood, your computer is a hierarchy,
and every screen shows you one list, a single layer of it. Four arrow keys get
you anywhere, the same way for your files, settings, email, and any other data.
It is fast, precise, and predictable, it feels the same everywhere, and it works
with screen readers on Linux, macOS, and Windows. A mouse, a touchpad or a touch
screen works too, if you want one, and a click does what a key would.

It also holds a development environment: a git client, a text editor, a kanban
board, Claude Code, and a real terminal.

## Download

Every download is self-contained. Fonts and shaders are compiled into the
binary, so there is nothing to install alongside it.

| Platform | Download |
| --- | --- |
| Windows | [sicompass-x86_64-pc-windows-msvc.msi](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-x86_64-pc-windows-msvc.msi) |
| macOS, Apple Silicon | [sicompass-aarch64-apple-darwin.dmg](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-aarch64-apple-darwin.dmg) |
| Debian, Ubuntu, Mint | [sicompass_0.2.16_amd64.deb](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass_0.2.16_amd64.deb) |
| Fedora, RHEL, openSUSE | [sicompass-0.2.16-1.x86_64.rpm](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-0.2.16-1.x86_64.rpm) |
| Any Linux, no root | [sicompass_0.2.16_x86_64.AppImage](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass_0.2.16_x86_64.AppImage) |
| Nix, NixOS | `nix run github:friendlyflow/sicompass` |

Portable archives, if you would rather unpack a binary yourself:
[Windows .zip](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-x86_64-pc-windows-msvc.zip),
[Linux .tar.xz](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-x86_64-unknown-linux-gnu.tar.xz),
[macOS Apple Silicon .tar.xz](https://github.com/friendlyflow/sicompass/releases/latest/download/sicompass-aarch64-apple-darwin.tar.xz).
Older versions and the `SHA256SUMS` files are on the
[Releases page](https://github.com/friendlyflow/sicompass/releases).

### Windows

Double-click the `.msi`, then press the Windows key and type `sicompass` to
launch it.

### macOS

sicompass is not yet notarized by Apple, so macOS blocks the download and says
it "could not verify" the file is free of malware. Clear the quarantine flag on
the `.dmg` **before** opening it, in Terminal:

```bash
xattr -dr com.apple.quarantine ~/Downloads/sicompass-aarch64-apple-darwin.dmg
```

Then open the
`.dmg` and drag sicompass to your Applications folder. It bundles MoltenVK, so
there is nothing else to install, and it starts normally from then on.

Doing it in this order matters. The flag is what macOS copies from the disk
image onto everything you drag out of it, so clearing it first leaves you with
an app that was never quarantined and nothing further to run. If you have
already dragged the app across, clear it there instead:

```bash
xattr -dr com.apple.quarantine /Applications/sicompass.app
```

There is no way to do this from Finder on recent macOS. The right-click and
Open trick no longer works for this warning, and the "Open Anyway" button in
System Settings under Privacy and Security only appears after macOS has
refused the app once.

### Linux

Install the downloaded package with your package manager, so it pulls in what it
needs:

```bash
sudo apt install ./sicompass_0.2.16_amd64.deb      # Debian, Ubuntu, Mint
sudo dnf install ./sicompass-0.2.16-1.x86_64.rpm   # Fedora, RHEL, openSUSE
```

The AppImage needs no root. Make it executable and run it:

```bash
chmod +x sicompass_0.2.16_x86_64.AppImage
./sicompass_0.2.16_x86_64.AppImage
```

You need a working Vulkan driver, which most desktop distributions already have.
If yours does not, install your vendor's package, for example
`mesa-vulkan-drivers` on Debian and Ubuntu.

The `.deb` and `.rpm` pull in everything else, including `at-spi2-core` for
screen readers and `xvfb` for the web browser. The AppImage bundles its own
shared libraries but cannot install `xvfb`, and the plain archive handles
nothing, so with those two you may also need `libpng16`, `zlib`, OpenSSL 3 and
`xvfb`, which is the normal state of any desktop Linux.

### The web browser

The web browser, from the Store, reads pages with a real Chrome, Chromium or
Edge, which is not bundled, so install one if you want to use that program. It
also renders the web pages other programs link to. Chrome never appears on your
screen. With
`xvfb` present it runs as a normal browser on an invisible display, which is
what a website expects to see. Without it Chrome runs headless instead, which a
few sites detect and block. If a page refuses to load, install `xvfb` with
`sudo apt install xvfb` or `sudo dnf install xorg-x11-server-Xvfb`.

### The git client

The git client, from the Store, runs the `git` you already have, so install it
if you want to use that program. Most systems have it. If yours does not, `sudo apt install git` or
`sudo dnf install git` is all it needs. It uses your own git config, your own ssh
agent and your own credential helpers, exactly as your shell would, so a
repository you can push from a terminal is one you can push from here. Nothing is
fetched in the background unless you ask for it in Settings.

### Claude Code

Claude, from the Store, drives the `claude` command line tool, so install
Claude Code if you want to use it. It runs with the login that tool already
has, so there is no key to paste here. Sicompass finds `claude` on your `PATH`
or in `~/.local/bin`, where Claude Code's installer puts it.

### Updating

Sicompass checks for a new version of itself and of your programs at launch,
and says at the top which updates are ready. Press ctrl+u to install them.
Where Nix installed it, a new version is named but not installed, so update
your flake pin and rebuild. A program update that needs a newer Sicompass waits
until you have it, and the line at the top says which version it needs.

### Checking that it worked

```bash
sicompass --check
```

That reports where sicompass found its resources, whether colour emoji can
render, and which graphics devices it can see. It is the first thing to run, and
to paste into a bug report, if the app does not start. On Windows the app has no
console, so send the report to a file instead:

```powershell
$env:SICOMPASS_CHECK_FILE="check.txt"; sicompass --check; type check.txt
```

## Building from source

```bash
nix develop          # optional, brings the whole toolchain
cargo build --release
cargo run --release
```

Nix users can also build the packaged version with `nix build`. The renderer,
with its shaders and fonts, is the separate
[sicompass-ui](https://github.com/friendlyflow/sicompass-ui) repository, which
cargo fetches on the first build. Rerun `scripts/gen-icons.sh` if you change
the icon.

## Key features

- **Unambiguous focus**: you always know where the focus is, no guessing
- **Flat interface**: no popups, dialogs, or overlays, everything is navigated inline in the list you are on
- **Keyboard-first**: your hands never leave the keyboard, with tabbed workspaces and letter-driven command palettes
- **Go anywhere, keep your place**: g opens a new tab on the list of your programs, you type and walk to where you want to be, and the tab you came from stays as it was
- **Nothing you copied is lost**: ctrl+shift+v lists the last 32 things you cut or copied, text, rows and files, and you type to find the one to paste. They are still there after a restart, and passwords never go in
- **Many at once**: v puts a checkbox on every row of a folder or a text file, and you rename, edit, cut, copy or delete all checked rows in one step, with one undo. Files are copied and deleted in the background
- **Mouse and touch too**: a click uses a line at once, a click on the line above the list goes back, a right click is Escape, and a swipe goes back or in. The tutorial teaches it all
- **Native accessibility**: built-in screen reader support on Linux, macOS, and Windows
- **Help built in**: Tab opens a short beginner's manual from anywhere, Ctrl+M lists the keys that work where you are, Ctrl+Shift+M explains every mode, and the tutorial lets you try every element and key
- **Cross-platform**: packaged for Windows, macOS, and Linux, with paths, shells, and PTYs routed through platform helpers
- **High-performance rendering**: Vulkan graphics with a FreeType2 glyph atlas
- **Extensible**: plugins, installed and updated from the built-in Store without a restart
- **Pictures and video in the list**: grids of pictures, and video that plays inside the window with sound, never handed to another app
- **Your own look**: every list can be styled with real CSS and HTML names, a subset drawn by Sicompass itself, and a `user.css` styles them all ([docs/styling.md](docs/styling.md))
- **Motion**: parts of a row can move, turn and change color with CSS animations and transitions, and reduce motion holds them all still
- **Games**: a plugin can draw a game on a canvas, with pictures and sound panned left and right, so it can be played by ear as well as by sight. Ctrl+C twice in a row leaves it

## Built-in providers

Each provider turns a different data source into the same keyboard-navigable
tree. The tutorial, the Store and Settings ship with the app. The Web Browser,
the File Browser, the Text Editor, Notes, Project Management, the Git Client,
the Terminal, Claude, Chat, Email, Remote, the Photo Album, the Video Store,
the Spreadsheet, the Word Processor and the Sales demo are installed from the
Store. Saving and opening a file
(ctrl+s, ctrl+o) go through the File Browser, so install it first.

The Store lists the programs you can add. Each one says what it may reach
before you install it (a server, your files, another program) and whether it
uses a paid service. Installing and updating is free, and a program is ready
the moment it is installed. A program runs with your rights, so its entry says
what it does before you install it, and installing it is your approval. The Store also holds the paid tiers: Sicompass Cloud
(cloud backup of your notes and board), Sicompass Commercial (Cloud plus the
commercial licence), Sponsor and Support. Your own data never depends on
paying: without a subscription your notes and board stay on your computer,
fully usable.

Project Management, from the Store, holds a kanban board. The root lists the columns and each
column lists its cards, so the whole board is navigable as an ordinary tree.
Press d to see it drawn as a board instead, with the columns side by side. The
cursor sits on a card, and the one card it is on is the only thing highlighted.
The editing keys are the ones you already know, i and a to edit the card, o to
open a new one, ctrl+d to delete, ctrl+x, ctrl+c and ctrl+v to cut, copy and
paste, and ctrl+z to undo. Columns themselves are added, renamed and reordered
in the list.

The Spreadsheet and the Word Processor, from the Store, walk your folders like
the text editor. A spreadsheet is a tree of sheets, columns and cells, and d
draws it as a grid with its values. In the word processor a document is a list
of paragraphs, a list's items are their children, and d shows the page as it
prints. You type plain text, and in Insert, Ctrl+: on highlighted text makes it
bold, italic, underlined, highlighted, red, blue or green, or a link. A
document's meta, which m shows and hides, holds the page size and the fonts,
which are the computer's own, picked from a list, and a document saves as PDF
and HTML. Both programs read office files (Excel and OpenOffice spreadsheets,
Word and OpenOffice documents) without writing them.

## The IDE

Five providers add up to a development environment you can drive without a
mouse. Each is navigated like everything else, one list per layer, and each
opens in its own tab.

- **Git Client** opens a repository as changes, graph, branches, stashes and
  remotes. The changes section holds the commit message and its buttons, then
  every changed file, and Right on a file reads its diff line by line. Fetch,
  pull, push, stage, branch, merge, rebase and stash are colon commands, and
  staging and committing undo with ctrl+z.
- **Text Editor** opens a file as a list of its lines, each shown as it is in
  the file, indentation included. Tab indents a line with four spaces, as it
  does in every input, and Shift+Tab takes them off. Line numbers, absolute or
  relative, are a setting. A `.ff` file opens as its tree of nodes.
- **Project Management** is the kanban board described just above.
- **Claude** starts a Claude Code session in the folder you stand in. Answers
  arrive as a tree of messages, tool calls and results. A second colon writes
  a prompt from the project's skills and your earlier prompts, and Tab
  completes them. While you type in the prompt, ctrl+: searches the same list
  and fills in what you pick.
- **Terminal** turns that folder into a real shell. A second colon writes a
  command from the programs you have and the commands you ran before, and Tab
  completes them. While you type, ctrl+: searches the same list and fills in
  what you pick. Full screen programs like vim and htop get an interactive
  mode that hands them the raw keys.

All five come from the Store. The git client, Claude and the terminal each
drive a tool you may already have, and they use your own `git`, shell and
`claude`, with your own config and credentials. There is no shared project root, you point each one at
the folder you want, so one repository across all four is four tabs you move
between with ctrl+tab. The tab keys work from anywhere, a board or a full screen
program included, and each tab comes back the way you left it.

## Community

Join the conversation on
[Discord](https://discord.com/channels/1464152138753249313/1464152139231137894).

## License

<!-- #### Commercial license

If you want to use Sicompass to develop commercial projects and applications, the Commercial license is the appropriate license. With this option, your source code is kept proprietary.
[Read more about the commercial license](https://sicompass.org/license/) -->

#### Open source license

If you are creating an open source application under a license compatible with
the GNU GPL license v3, you may use this project under the terms of the GPLv3.

## Contributing

Contributions are welcome. Whether it is code, documentation, or feedback, your
input helps make computing more accessible for everyone.
