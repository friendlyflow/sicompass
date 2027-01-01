# Changelog

cargo-dist parses this file and uses the matching version's section as the
GitHub Release body, so entries here are what users read on the download page.

## 0.2.16

Needs sicompass-ui 0.2.14 and sicompass-sdk 0.9.22 (plugin protocol 1.11).

New modes:

- `v` is visual mode, in the file browser and the text editor: every row of a list gets a checkbox, and one action (edit, delete, cut, copy, paste) works on all checked rows, as one undo step. Ctrl+A checks all the rows shown, in the search too.
- Trash mode in the file browser: the colon command `trash mode` shows the system trash. `r` puts a file back, Ctrl+C copies one out, and Delete asks before it deletes for good.
- `g` is goto mode: a new tab on the list of programs, to search and walk to where it should be. Enter goes there, Escape closes it again.
- Ctrl+Shift+V is paste mode: the last 32 things you cut or copied, to search and paste, also while you type. They are kept for the next start. Passwords never go in.
- Insert scroll mode: a field taller than the window scrolls along with the caret, which went off the bottom of the window.
- Ctrl+Shift+M explains every mode in one line, opened on the one you are in. The list of keys moved from `m` to Ctrl+M.
- `m` shows or hides the meta of every list, the row that was called its header. It is hidden at first, and the choice is remembered.

Faster:

- A plugin starts when you open it in a tab, not in every tab at startup. Ctrl+F on the list of programs starts the rest.
- Lists of 100,000 rows are as fast as short ones, in scroll mode and its search too.
- Files are copied, cut and deleted in the background, with the progress in the header. Ctrl+Z stops a job and puts everything back.

Screen readers and braille:

- In insert mode every key says what it did, also Up, Down, Delete and the keys that select. A typed key is heard once, whatever the screen reader's echo is set to. Only with NVDA's "speak typed characters" off (NVDA+2) is typing silent.
- The field you type in is a real text field to Orca on Linux desktops that support it, and to NVDA, so their own echo by character, word and sentence works.
- VoiceOver speaks again what the app says, and says the row sicompass opens on.
- The mark before a row is said by its letters: `ra` for the arrow right, nothing for the dash, and `la` before the parent's name. An empty row says "blank".

Also:

- There can be 128 tabs, and a tab keeps its last 128 steps to undo. At either limit the oldest goes to make room.
- Colours show as they are written. They were too light. Inputs, links and buttons are one blue, and the field you type in has a border instead of a filled block.
- The screensaver and the screen lock work while sicompass is open. The screen stays on only while a video plays.
- Home and End in a field go to the sides of the line on screen, and the text around a field wraps while you type.
- Ctrl+F lists what it finds under the folder it is in, and every search says `search:`.
- A leading `-` or `+` is part of the name you type. Only a colon at the end makes a folder, or a row that can hold others.
- The Store shows what is installed at every level right after an install or uninstall.
- The window title is `sicompass - <program>`, and the icons have a light green background.
- Every program in the Store has an update. Notes, project management, the file browser, the text editor, the spreadsheet and the word processor need this version. If you use notes or project management, read their release notes before you update them: the file each list keeps its settings in has a new name.

## 0.2.15

Needs sicompass-ui 0.2.13 and sicompass-sdk 0.9.21 (plugin protocol 1.8).

- Enter on a Ctrl+F result in the file browser takes you to the file on Windows. It went nowhere, because the path was split only at `/`.
- A plugin can be uninstalled on Windows while it is open in a tab. Its folder could not be renamed there, so the Store reported a failure.
- Twelve plugins are released again without the need for the Visual C++ Redistributable on Windows: chat client 0.3.3, Claude 0.3.5, email client 0.3.3, file browser 0.3.6, git client 0.3.3, notes 0.4.6, project management 0.4.8, remote 0.3.3, sales demo 0.3.3, terminal 0.3.6, text editor 0.3.4 and web browser 0.3.4. The Store offers them as updates.

## 0.2.14

Needs sicompass-ui 0.2.12 and sicompass-sdk 0.9.21 (plugin protocol 1.8).

- On a computer with an update waiting, Enter leaves insert mode again, and the colon commands of a program (the file browser's show/hide properties, hidden files and sort order, and open file with) take effect at once. The "update available" banner was kept as an error, which every key reads as a program refusing. A command a program refuses, and an application that cannot open a file, now say why in the header.
- Ctrl+R refreshes like F5. A Mac keyboard's F5 is a system key that never reaches the window.
- Open file with works on Windows: the list is read from App Paths (the user's and the computer's) and each program is started by its full path, which Windows does not look up by name. On a Mac it also lists the system's own applications, TextEdit and Preview, and says when an application could not be opened.
- File browser 0.3.5: show/hide hidden files also covers what Windows marks hidden, such as AppData.

## 0.2.13

Needs sicompass-ui 0.2.11 and sicompass-sdk 0.9.20 (plugin protocol 1.8).

- Tab in an input puts in four spaces, in every program, and indents every line of a selection. Shift+Tab takes the indent off, and Backspace in the spaces that start a line takes four at once. Tab used to open a search of the list there.
- Ctrl+: while you type opens one list to search from the input: what the program completes a line with (Claude's skills and earlier prompts, the terminal's programs and earlier commands), its commands, and the other lines around the input. Enter fills the input or runs the command, and Escape gives the input back as it was.
- A card on the project management board indents with Tab and Shift+Tab the same way.
- A new program in the Store, the word processor: documents as paragraphs, with styles, lists, pictures, the page on d, PDF and HTML, and Word and OpenOffice files read.
- Ctrl+: in Insert lists first what the program can do with the text you highlighted, such as make it bold. Enter on one changes the text and you keep typing. Plugin protocol 1.8.
- A row can underline its text with `u` or CSS `text-decoration`, and slant it with `i` or CSS `font-style`, in a list too.
- In a program whose rows are formatted, such as the word processor, Insert shows the text only, never the tags. Formatting is changed with Ctrl+:.
- A highlighted or coloured word inside an input shows its background and colour in the list.
- Enter picks a radio choice or ticks a checkbox in an editor again, such as the word processor's page size and fonts. Since 0.2.12 Enter did nothing anywhere in an editor.
- The rows Ctrl+: lists while you type show their whole text. A line of several words lost its first word to the row's marks.
- A plugin's canvas can draw text in the computer's own fonts, bold, italic and underlined, for a page laid out to the letter.

## 0.2.12

Needs sicompass-ui 0.2.10 and sicompass-sdk 0.9.19 (plugin protocol 1.7).

- Enter does nothing in the general mode of the text editor and of other editors. It used to add a line, which people took for a slip of the key. Ctrl+A adds one.
- A plugin's grid can have thin lines along its cells, drawn 1 px thick over the cell fills. The spreadsheet plugin uses them for its table.
- The text editor's line numbers setting numbers only the text editor's lines, not the rows of other editors such as the spreadsheet.
- The text editor keeps `.ff` files with the SDK's own code now, the same as the new spreadsheet plugin, with no change to the files.

## 0.2.11

0.2.10 was tagged but never published, because its AppImage could not be built. 0.2.11 has everything it had, and draws less.

### Less work while nothing happens

- The window draws only when something changed: a key, the mouse, a program's news, something moving, the caret blinking, and at least once a second. In between it sleeps until input comes, so an idle window uses next to no processor time. While anything happens it keeps 60 frames a second, and a dashboard or a game draws every frame as before.

### Motion

- A styled list can move: parts of a row can slide, grow, turn, fade and change colour with CSS `@keyframes`, `animation` and `transition`. Only how they look changes, so the layout and what a screen reader reads stay where they are. See docs/styling.md.
- A new setting, reduce motion, holds every animation still. In a Desicompass session it is in the superkey's settings and on the login screen, shared like the other accessibility settings.
- The tutorial's interactive playground has a section Animation, with CSS, to see it and read how it is made.

### Games

- A plugin can draw a game on a canvas in place of its dashboard, with pictures, shapes and text, and sound panned left and right, so a game can be played by ear as well as by sight. Ctrl+C twice in a row leaves it, and a screen reader reads what the game says it shows.
- A game that is slow to draw never holds up the window: the last picture stays until the next one comes.
- The first one is Arcade, meteor lanes, coming to the Store.

## 0.2.9

- On Windows, updating a plugin works while it runs. Ctrl+U and the Store's Update used to fail without installing anything, because Windows does not let a running program's folder be renamed.
- On Windows, the Store's signed list of plugins is checked correctly again. Windows line endings broke its signature check.
- The window controls (minimize, maximize and close) are as tall as the line at the top and follow the font scale. They used to be a fixed size, so at a small scale they hung below it, most visibly at the top left on macOS.

## 0.2.8

### The mouse, the touchpad and the touch screen

- Sicompass stays made for the keyboard, and now a mouse works too. A click uses a line at once, as Enter or Right would: it ticks a checkbox, presses a button, follows a link, opens a folder, or starts editing a field with the caret where you clicked. On a line with several links or buttons, a click uses the one under it.
- A click on the line above the list goes back. A right click, or a click beside the list, is Escape.
- Hold the right mouse button and swipe left to go back, or right to go inside the line where you started. The side buttons of a mouse do the same, and so do two fingers sideways on a touchpad.
- The wheel moves the selection one line a notch, and scrolls the page in scroll mode.
- In a text field, drag to select and double click to keep what you typed. A click on another line keeps it too and goes on from there, and a click beside the list throws it away.
- On a touch screen a tap is a click, a finger moves through the list, and a swipe goes back or inside.
- The terminal's full-screen programs, such as htop, vim and mc, get the mouse (terminal plugin 0.3.5). A click on the line at the top leaves them.
- The tutorial has a Mouse and touch section to try it all, and the beginner's manual a line about it.

### Accessibility

- A screen magnifier follows the selection and the caret, on Windows, macOS and X11.
- A screen reader's activate command does what a click does.

## 0.2.7

### Editing text

- Ctrl+Left and Ctrl+Right move by word in every text: a field, a search, a command. Ctrl+Backspace and Ctrl+Delete delete a word, Ctrl+Shift with Left or Right selects by word, and each says the word. A password field jumps to its start or end instead, so no word is given away.
- Ctrl+Home and Ctrl+End go to the start and end of a field's whole text, and with Shift they select to there. In a search or a command they go to the list's first and last item.
- The project board's cards and the terminal take the same keys (plugin updates 0.4.6 and 0.3.4).

### Moving around

- Home and End go to the start and end of a row in any grid, the photo album's included, on links, buttons, pictures and videos alike. Ctrl+Home and Ctrl+End go to the first and last of them, and in the big picture view to the first and last picture.
- Meta, the timeline and the tab switcher have Home and End, and the list has Ctrl+Home and Ctrl+End.
- Typing in meta mode narrows its keys down, as in the tab switcher.
- The settings page has its onboarding line again, focused at the first launch: for help press Tab, for the list of programs press Left twice.

### Fixes

- The search inside a field moves through what you typed with Left and Right, and Backspace in a search deletes a selection whole.
- The app maps far less memory for the GPU (27 MB instead of 87 MB at 1080p), and the dash drawn on the right arrow at font scale 1.25 is gone.

## 0.2.6

### Writing a command or a prompt

- In the terminal and in Claude, a second colon writes a line for the input: the programs you have, or the project's skills, first, then what you ran or sent before. Tab completes the word you are typing, and Enter puts the line in the input, where Enter runs or sends it. It replaces Ctrl+: and the history under the terminal's input.
- Every colon counts: the shell, Claude's session list and a session are first command mode, and what the second colon opens is second command mode. A new Claude session opens on its prompt without typing yet.

### Finding your way

- Ctrl+F searches below what you opened. The file browser walks the whole folder tree on its own thread, and the results join the list as they arrive. A long search says when it ends, and when it stopped at its limit.
- PgUp and PgDn move one screen in every mode, with the cursor at the same height, and they and Home and End are spoken.
- A row with several links, buttons, pictures or videos starts with an arrow right, and Right goes into it.
- The first launch opens the beginner's manual. The manual says Tab opens it again, and the order of the `t` list survives a restart.

### Fixes

- Enter on the git client's confirmation (yes or no) runs the command again.
- A refresh no longer moves the reader in the beginner's manual.

## 0.2.5

### Store and updates

- The photo album and the video store are in the Store, in a new media category. The tutorial's grid section points at the album.
- The update banner says what Ctrl+U cannot do. Where Nix installed the app, a newer release is named with "update your flake pin and rebuild" and not offered. Plugin updates that need a newer Sicompass than yours are counted and name the version, where they used to vanish without a word. In four languages.

### Speed

- Pages from plugins arrive much faster. A folder of 50,000 entries is read in about 1.5 milliseconds, where it took more than 800.

### Fixes

- An edit made in a text editor tab that was restored inside a file is written.

## 0.2.4

### Pictures and video in your lists

- A video plays right in the window, like a picture. Enter pauses and resumes it, and plays it again when it has ended. Every build plays video.
- A row can hold several pictures or a video. Rows can be laid out as a grid, and your own `user.css` next to `settings.json` styles every list. Plugins can ask for the same (`docs/styling.md`).
- Press `i` or `a` on a row with links, pictures, buttons or videos to move between them, and Enter uses the one you are on. Enter or `d` shows a picture big.

### Finding your way

- Links are a dash `l`, and Enter follows them. The list that opens shows the followed link on its parent line, and Sicompass says which link or button you used.
- Links and buttons stand out in every row, and the row you are on has a rounded border.
- List prefixes are icons: an arrow right means there is more inside, and a dash means there is not. A back arrow leads the parent line.
- `f` searches, and Tab opens a beginner's manual, in four languages.
- Scroll mode shows only the content, with deeper levels indented.

### Checkboxes, radio choices and the text editor

- Enter changes a checkbox or a radio choice whatever it holds, and `i` or `a` reach a link or button inside it. Its prefix says what it holds, such as `cl` for a checkbox with a link.
- The text editor has a line numbers setting: none, absolute or relative. It opens a file as its lines, indentation included, and it opens and saves `.ff` files.

### Fixes

- Picking a language keeps you in the language list, where it used to drop you into the section above it.
- Ctrl+F results no longer run over the last letter of a row's prefix.
- Orca speaks a move between rows with similar names, says a typed key once, says a search key in front of its row, and says a paste.
- A plugin reload or a changed folder keeps your place, and tabs reopen by folder name.
- Text from a file, a web page, an email or a chat room is shown exactly as written, and can never become markup. Plugins need this version for that, so update them after updating Sicompass.
- The Windows installer includes the licence texts of everything inside the program.

### Store

- A third party's plugin is listed only while its developer holds Sicompass Cloud or Sicompass Commercial, and a lapsed developer's entry stays at its last release.

### No more Intel Mac builds

Intel Macs are not built any more, for Sicompass or its plugins. Macs with Apple Silicon are.

Built against Sicompass SDK 0.9.13.

## 0.2.3

- The "enable cloud sync" checkbox of a plugin shows only while you hold the plugin's service, such as Sicompass Cloud. Paying turns it on for every installed plugin the service covers, and for the ones you install later while you still pay. You can turn it off again per plugin. When the subscription ends the checkbox disappears and your data stays where it is. The Sicompass Cloud and Commercial pages in Store, tiers say which plugins paying turns on.
- A renewed subscription now reaches the app by itself. It asks the server for the renewed certificate when yours is about to expire, at most once an hour, so a monthly subscription no longer looks expired after a month.
- Built against Sicompass SDK 0.9.8.

## 0.2.2

- File Browser and Web Browser are updated (0.3.2). On Windows, a path you open or delete keeps its drive letter, and a Chrome left running on the Web Browser's profile is ended, so the browser starts again.
- Built against Sicompass SDK 0.9.7.

## 0.2.1

### Programs are programs of their own

The programs you install from the Store used to be sandboxed WebAssembly
components. They are now programs of their own, built for your computer:
Sicompass starts one for each tab and talks to it. They start faster and can do
more, and they run with your rights, like any program you install. That replaces
the sandbox described under 0.2.0. The Store still says what each program does
before you install it (which folders, which programs it starts, which servers it
talks to), and installing it is your approval.

Update your programs from the Store. A program from 0.2.0 does not start, and
says so.

- One message says when updates are ready, for Sicompass and for its programs.
  Ctrl+U installs the program updates that ask for nothing new, and the Store
  has the rest.
- The Store shows the list it downloaded last at once and checks for updates
  behind it, and fetches every program's release side by side.
- A program copied into the programs folder by hand does not run until you
  approve it in the Store.
- Installed programs are always in the root list. Settings no longer has
  "Available programs".
- The tutorial's programs section lets each installed program describe itself,
  and follows what you install while it is open.
- When the file browser or the text editor refuses a change, you hear why, and
  the edit stays open. A folder you cannot write to says so before you type a
  name.
- Claude's new session button opens an empty session, and you type the first
  prompt on its own row, where Ctrl+: lists the skills.
- Scroll mode also fetches the levels you have not opened yet, up to a limit. A
  program can opt out where fetching has a cost, and the Store, email and remote
  do.
- The screen reader follows cursor moves, starts reading the focused row as soon
  as it is ready, and hears password rows as password fields while you type.

### In a desicompass session

- Accessibility settings (screen reader, font size, colours, language) are
  shared with the login screen and the superkey, and are changed there.
- The tutorial and the Store are the superkey's. A program installed from there
  starts in Sicompass too.
- Sicompass does not check for its own updates in a session, or when it was
  installed with Nix.

## 0.2.0

### Programs come from the Store

Sicompass itself is now small: the Store, Settings and the tutorial. Every other
program is installed from the Store, when you want it: the file browser, the
text editor, notes, project management, the git client, the terminal, Claude,
chat, email, the web browser, remote, and the sales demo.

Each one runs in a sandbox and can reach only what it asks for. The Store says
what that is before you install, in plain words: which folders, which programs
it starts, which servers it talks to. Installing is your approval, and a program
cannot reach anything it did not ask for. Updates come through the Store too,
checked against the program's signature.

If you used a program before, your data is where it was. The Store lists the
programs you had first, says when your data for one is on this computer, and
installing it opens that data again: your notes, your boards, your browser
history and bookmarks, the browser's logins, and your terminal history.

A few things work differently:

- The web browser also renders the web pages other programs link to, as before,
  and shows "Loading…" under the link while it does. Without it installed, a
  linked page is shown as plain text.
- The web browser does not run on Windows yet.
- The email client sends through port 587 (STARTTLS) as well as 465, and Ctrl+D
  on the message list deletes the message under the cursor again.
- Cloud backup and the other paid services are in the Store, under tiers.

## 0.1.21

### Claude keeps your sessions

Pressing `:` in Claude used to start a conversation immediately, and that
conversation existed only while you were looking at it. There was no way to see
what you ran in a folder yesterday, no way to pick one back up, and no way to
throw one away. Claude Code has been keeping a transcript of every session on
disk the whole time, and Sicompass was ignoring all of it.

`:` now opens a list instead. At the top is a `new session` button, and under it
are the sessions you have already had in that folder, newest first, each named
by the title Claude gave it. Sessions from folders below the one you are
standing in are listed too, so a project root shows the work you did in its
subdirectories.

Press Enter on `new session` and a line opens underneath it to type your first
question into. Enter sends it, starts Claude and drops you straight into the
conversation, the way `:` used to. Right on any older session opens that one
instead, with its transcript there to read and `--resume` armed, so the next
thing you send continues it rather than starting over.

Left steps back from a conversation to the list, landing on the session you were
just in, and from the list out to the folders. Escape still leaves the whole
thing in one press from wherever you are.
The line above the list names the session you are inside, so you can always tell
which conversation you are reading.

Ctrl+D on a session asks whether to delete it, with `no, keep it` already under
the cursor. Saying yes removes that transcript for good and nothing else.

Two things follow from the list. Opening it starts no Claude process at all, so
`:` is now free, and reading an old conversation costs nothing until you send
something. And a session that fails to start leaves you in the conversation with
the reason on screen and your prompt still in the box, rather than refusing with
no explanation.

## 0.1.20

### No user-visible change

This release exists to move the SDK pin to 0.7.0. Everything in it is internal:
tests no longer leave fixtures in the OS trash, and a debug build now keeps its
own settings, log and cache separate from an installed release build's, so a
developer can run one beside the other. Neither affects the app you download
from this page.

## 0.1.19

### A kanban board (project management)

Sicompass has a project-management provider now, and its first feature is a
kanban board. Add it from Settings, and it turns into a two-level tree the same
way every other provider does: a list of columns, each holding its cards. Add,
rename, reorder and delete columns and cards from the list exactly as you
already do with notes or files, with the same undo history.

Press `d` on a card to see the same board drawn as a board instead, columns side
by side. The cursor sits on one card at a time, the same rounded highlight the
list uses for its selected row, drawn in whichever colour theme you already
have. Left and Right move between columns, Up and Down move through a column's
cards, `i` and `a` edit the card the cursor is on, `o` and shift+`o` open a new
one below or above, and `ctrl+d`, `ctrl+x`, `ctrl+c` and `ctrl+v` delete, cut,
copy and paste. `ctrl+z` undoes a board edit the same way it undoes everything
else. Escape returns to the list, on the exact card the board was just showing,
and pressing `d` again opens the board back on the exact card the list cursor
was on: the two views stay in step in both directions.

Only cards are focusable on the board. A column with nothing in it yet still
shows one place to stand, so pressing `ctrl+a` there starts its first card.
Columns themselves, being fewer and less frequently touched, are still managed
from the list.

## 0.1.18

### Claude starts in the folder you are standing in

The Claude program used to open straight into a conversation, and that
conversation ran wherever Sicompass itself had been started from. Which folder
that was depended on how you launched the app, and from a desktop icon it was
usually somewhere useless. It mattered more than it sounds, because Claude works
out what it knows about your project from the folder it runs in: the project's
CLAUDE.md, its skills, its settings and hooks all come from there. Started in the
wrong place, it had none of them, and there was no way to tell it otherwise.

Claude now opens on a list of folders instead, rooted at the top of the
filesystem, the same as the terminal. Walk to a project with the arrow keys, and
press `:` to start a session in the folder you are standing in, whose contents
the list is showing. Wanting Claude a level deeper is a Right away. Escape
returns to the folders with the conversation still running, so you can look
something up and come straight back to it.

Pressing `:` in a different folder starts a fresh session there. Claude fixes its
working directory when it starts and cannot be moved afterwards the way a shell
can be walked around with `cd`, so continuing the old conversation in a new
project would mean answering questions about a tree it cannot see. The prompts
you have typed are kept for recall either way.

Two smaller consequences. Opening the program no longer starts Claude at all, so
enabling it costs nothing until you press `:`. And closing a tab while Claude is
still working now asks first, the way it already did for a terminal running a
command, since closing takes the conversation with it.

### Multilingual sites list their languages instead of asking first

0.1.17 could interrupt a page with a list of languages to choose from before it
would show anything. It was meant for a site that genuinely will not continue
until you have chosen, but the test for that was only "this page mentions more
than one language", which is true of almost every Belgian site. So elevenways.be
and anysurfer.be, among many others, replaced their own content with a question
nobody had asked.

The lists it offered were wrong as often as not. A site usually marks the
language you are already reading differently from the ones you could switch to,
so anysurfer.be, in Dutch, offered only English and French, with no way to stay
where you were. On elevenways.be the language markers scattered over ordinary
content links leaked into the list, so the Dutch entry led to the contact page.

The question is gone. The address you asked for is the address that loads. The
`choose language` command went with it, and if you had already answered the
question once, `clear cookies` now clears that too. Cookie banners are
unchanged: those really do sit between you and the page, so they are still
answered as a step of their own, and nothing is accepted on your behalf.

A site's own language links are read as part of the page, which is where you
would look for them. That turned out not to be enough on its own. On bpost.be
the only language switcher is a pop-up the site keeps hidden until it decides to
show it, marked in a way that tells a screen reader to ignore it, and built from
links that do not actually go anywhere. So it was read as nothing at all, and
bpost, which offers four languages, ended up offering none.

Every page now ends with a `languages` section listing the versions the site
declares it has, each one a link you can follow. It is the last thing on the
page rather than the first, so you meet the page before its language list, and
it is always in the same place instead of wherever the site chose to put its
switcher. The language you are reading is listed too, marked as the current one,
which is what anysurfer.be leaves out. A site that says nothing about other
languages grows nothing.

### The address bar remembers where you have been

Every address you load is kept, newest first, as rows under the web browser's
address bar. Press Enter on one to go back to that page, and it returns to the
top of the list, so the handful of sites you actually use stay within a keypress
or two. The list is written to disk, so it survives a restart, and tabs that
were open at the same time merge their additions rather than overwriting each
other.

Not everything worth keeping is somewhere you go often, so `b` marks the row
under the cursor as a bookmark. It also works on the page you are reading, which
matters most for a page you arrived at by following a link, since that address
was never typed and would otherwise be hard to name. Bookmarked rows are
announced with `[bookmark]` in front of them, and `b` again removes the mark.

The history has a size limit, `URL history` under web browser in Settings,
default 50000 addresses. Bookmarks are exempt from it. Trimming the list to fit
drops old addresses, never a bookmarked one, so a bookmark is the way to say
that an address should outlive your ordinary browsing.

### The colon commands now say which one you are in

Pressing `:` opens a command mode, and until now only the file browser said so.
In the terminal and in Claude, `:` turns the folder list into a live shell or
session, and the header went on reading "general mode" the whole time you were in
there. Claude's second `:`, the one that lists the project's skills, called itself
"insert mode", which is the name of a completely different mode and sounded
identical to it in every language.

Each colon layer now has its own name, in the header and in the `w` "where am I"
announcement, which always agree. The file browser's palette is `command mode`, as
before. The terminal's shell is `command mode` too, because that is the only layer
it has. Claude's session is `first command mode`, which is how you know a second
`:` is waiting, and the skills list it opens is `second command mode`. Entering and
leaving a shell or a session now speaks the new mode name as well, instead of only
reading out the row you landed on.

One thing this uncovered: in the file browser, `:` had been opening Claude's
insert palette rather than the command palette whenever the last row of a folder
was a subfolder. The commands still ran, so it went unnoticed, but the palette
announced the wrong name and showed the wrong prompt. It opens the command palette
now, always.

### The tutorial caught up with the app

The in-app tutorial had drifted since the browser, the file browser and the
plugin system all changed under it. It now covers the browser's recall history,
bookmarks and its `clear cookies` and `show hidden content` commands, and the
keys that had never been listed at all: cut, copy-value,
forward delete, structural insert, and text selection. Two sections were also
simply wrong. Plugins are WASM components, not TypeScript scripts or compiled C
libraries, and the terminal's `:` opens a shell in the folder you are reading
rather than the one under the cursor.

### A notes provider, and the editing keys it needed to exist

Sicompass gains a place for your own writing: press ctrl+a on the notes
provider to write a note, Right to open it, and ctrl+a again inside to add a
line, nested as deep as you like. Every list opens with a line reading
`list meta:`, and inside it a hash of everything the list holds — the root
one covers the whole tree, so a glance at the first line of the provider says
whether anything anywhere below has changed. A note is private by default,
and each one can be switched to public from its own `list meta:`.

That took finishing something the app only half had. The editing keys
(ctrl+i, ctrl+a, ctrl+d, Delete, ctrl+x, ctrl+c, ctrl+v) used to work in the
file browser and nowhere a plugin could ask for, because the app recognized
them by name rather than by anything a provider could declare. Along the way:
Delete had no row of its own, only ctrl+d did; pasting a copied line onto
another one used to destroy it, rather than inserting; and deleting a line in
the middle of a list moved the cursor backwards past lines that were still
there, instead of landing on the one that took its place — both now match
what the file browser already did. A `list meta:` line refuses to be deleted
or typed over, and says why when you try.

## 0.1.17

### Web pages read in the order you see them, grouped into regions

The browser used to read a page in the order the site's templating engine wrote
the markup, which is often nothing like the order the page appears on screen.
A footer written first and shown last was read first, and a page with no
landmarks arrived as one long flat run of everything on it.

Chrome has already worked out where every element sits, so the browser now asks
it, and uses the answer twice. Regions that read as navigation, main content,
complementary and footer are grouped under those names, so you can move between
them instead of scrolling past them. Within a region, anything laid out in a
different order from the markup is now read in the order it is laid out.

On bpost.be the front page went from nineteen top level entries, with the
article stranded eighth among them, to three: the skip link, the content, and
the navigation.

Nothing here guesses when it is unsure. If a site already marks up its own
landmarks, those are used untouched. If the page is too small, too large, or
too short of layout information to be confident about, it is read exactly as
before. `show hidden content` still turns the whole pass off and reloads, so
the original order is always one command away.

### A hidden menu could send what you typed to the wrong form

A menu the site keeps hidden until you open it, a login dropdown for example, is
kept and moved after the content so its heading does not swallow the page. When
such a menu contained a form, moving it renumbered every form after it, so text
typed into the first visible field could be filled into the hidden form instead.
Search boxes on pages with a hidden login panel were the common case. The
numbering now stays fixed wherever the menu is moved to.

### macOS: 0.1.14 could not draw anything, and this fixes it

0.1.14 started and then failed to find any graphics device, so nothing rendered.
Signing the app for the first time also switched on a stricter macOS mode that
only lets a program load libraries carrying the same signature as itself. The
graphics library bundled inside the app is signed separately, so the app was
refused its own copy of it, and on macOS that library is the entire graphics
stack.

The app now carries the permission that says it is allowed to load a library it
ships itself, which is the normal arrangement for an app that bundles one.

**If you are on 0.1.14, update.** Nothing else in it worked around this.

The release now refuses to publish a macOS build whose graphics library does not
load, rather than only checking a narrower failure as it did before. That check
is what should have caught this.

## 0.1.14

### The macOS download installs and opens

The `.dmg` shipped a copy of the app that was never signed. The signing step ran
after the disk image had already been sealed around the unsealed copy, so the
loose bundle on the build machine was correct and the one people downloaded was
not. It was checked in the same place it was correct, which is why it survived
several releases.

Clearing the quarantine flag failed too. The bundled MoltenVK library arrived
read-only, and `xattr` cannot clear the flag on a file it is not allowed to
write, so the one command in the README stopped with "Permission denied" on it.
That was the one step nobody could skip, because the app does not open until the
flag is gone.

Both are now checked by opening the finished `.dmg` and inspecting the app
inside it, rather than the copy left behind on the build machine.

### `--check` no longer reports a working Mac as broken

`sicompass --check` asked the graphics driver for a feature that only the Vulkan
loader provides. The installed app talks to MoltenVK directly and has no loader,
so the request was refused and the report claimed no graphics device could be
found, on installations that were rendering perfectly well. Rendering itself was
never affected.

### Every installer is listed on the download page

The `.dmg`, `.deb`, `.rpm` and AppImage were attached to each release but named
nowhere in its text, which listed only the portable archives. Since the app's
update prompt opens that page, anyone following a notification on macOS was
offered a `.tar.xz` while the `.dmg` sat out of sight further down. The page now
leads with the right download for each platform, and repeats the macOS
quarantine command next to it.

## 0.1.12

### Every program's files now travel inside the binary

The tutorial's image and its example document, and the sales demo's diagram,
used to be loose files shipped alongside the executable. Whether they arrived
depended on four separate packaging lists agreeing with each other, and nothing
checked that they did. When they disagreed nothing failed at build time, it just
meant a tutorial with a missing picture, and that is exactly what happened for
several releases in a row.

They are now compiled into the executable, like the fonts and the shaders
already were. There is nothing left to install beside the binary and nothing
left to go missing, on any platform.

`sicompass --check` reports this directly: it lists each program's files with
the number of bytes it actually found, rather than reporting which directory it
guessed at.

### Plugins can ship their own files

A plugin can now put files in an `assets` folder next to itself and either read
them itself or hand them to sicompass to display. It reaches nothing else: a
plugin cannot read a file outside its own folder, cannot follow a shortcut that
leads out of it, and cannot see whether some other file on your computer exists.

This also closes a hole. A plugin used to be able to name any picture on your
computer and have sicompass open it. It can only name its own now.

Plugin authors need `sicompass-pdk` 0.2.0 for the new call. Existing plugins keep
working unchanged.

## 0.1.11

### Linux: the arrow keys keep working after a web page loads

With a screen reader running, opening a page in the web browser left the arrow
keys dead. Navigation only came back after switching away from sicompass and
back again.

sicompass loads pages in a Chrome that it starts on an invisible display, so
that no browser window ever appears on screen and takes the focus. That hides
Chrome from the screen, but not from the screen reader, because the
accessibility bus belongs to the whole login session rather than to one
display. Orca was therefore offered a second application called "Google
Chrome", carrying a window named after the page that had just been opened, and
it had somewhere else to go. Chrome only announces itself this way while an
assistive technology is running, which is why the browser behaved perfectly
until a screen reader was switched on.

That Chrome is now kept off the accessibility bus entirely, so the screen
reader sees only sicompass and the arrow keys keep going where they are aimed.

### macOS: the app starts on a Mac that does not have Homebrew

0.1.10 could not launch on most Macs. It quit immediately, and Console showed
a crash report ending in "Library not loaded:
/opt/homebrew/opt/freetype/lib/libfreetype.6.dylib".

The build machine has Homebrew and its FreeType package installed, and the
released binary ended up pointing at that copy by its full path on the build
machine. On any Mac without that exact package the path does not exist, so
macOS stopped the app before it ran a single line. Installing FreeType by hand
was the only workaround.

FreeType is now built into the binary on macOS, as it already was on Linux and
Windows, so there is nothing left to install. The release now also refuses to
publish a macOS build that points at anything outside the app bundle and macOS
itself, which is the check that was missing.

If you worked around this with `brew install freetype`, you no longer need it
for sicompass.

## 0.1.10

### Ctrl+O: arrow keys work again, and Enter opens the file you selected

In the open dialog the arrow keys appeared dead for the first few presses
before suddenly jumping, and pressing Enter on the first file reported
"Please select a .json file".

The dialog lists only `.json` files and folders, but the cursor still counted
every entry in the folder, including the ones it was hiding. So the cursor and
the highlight drifted apart: arrows moved the cursor onto hidden files while
the highlight stayed put, and Enter acted on whatever hidden file the cursor
had landed on rather than on the highlighted one.

The highlighted row is now what the cursor and Enter follow. Arrow keys, Home,
End, Page Up, Page Down, Right into a folder and search inside the dialog all
move one visible entry at a time.

This was most visible on macOS, where `.DS_Store` sorts to the top of nearly
every folder and so was always the entry the cursor started on, but any
non-JSON file ahead of a JSON one triggered it on every platform.

A folder with no `.json` files now says so instead of reporting the file the
cursor happened to be parked on.

### Symlinked folders can be opened again

A folder reached through a symlink was listed as a file, so the right arrow
would not enter it and Ctrl+O could not save into it or open from it. On macOS
that covered `/tmp` and `/var`, and on Linux distributions that merge `/usr` it
covered `/bin`, `/lib` and `/sbin`.

Symlinks are now followed when deciding whether an entry is a folder, which is
what deleting and copying already did. The properties view still describes the
link itself, so it keeps its leading `l`.

### The file browser hides dotfiles

Entries starting with a dot are no longer listed by default, so folders are no
longer led by `.DS_Store` and friends. Extended search skips them too, so it no
longer walks the whole of `.git`.

Run `show/hide hidden files` from the `:` command list to show them again, and
run it a second time to hide them.

### A page that fails to load no longer sticks on "Loading…"

When the browser could not start, the error was recorded but the page content
never was, so the view had nothing to redraw and sat on "Loading…" forever with
the reason never shown. Both failure paths now publish the error along with the
content, so the page reports what went wrong.

If Chrome is found on a mounted disk image rather than installed, the "not
found" message now names that copy, which is the usual reason a freshly
downloaded Chrome is not picked up.

### Navigating while a page is still loading no longer drops the load

Committing a URL while another page was loading updated the address bar and
then discarded the request, so the browser kept showing the old page. Requests
are now queued while a load is running, the newest one wins, and the running
load picks up the queue when it finishes. No navigation is silently lost.

### macOS no longer shows Chrome windows on screen

The web browser provider launched Chrome headed on macOS, the only platform
that did, so its windows appeared on the desktop and in the window switcher.
It now runs headless there like everywhere else. Linux uses Xvfb and falls back
to headless, and Windows parks the window off-screen.

### VoiceOver now works on macOS

sicompass was silent under VoiceOver. Orca and NVDA were unaffected.

The accessibility tree was built once for all three platforms, using the two
mechanisms Orca and NVDA listen to: mutating one node's label, and a label-only
live region. NSAccessibility honours neither. It announces on a live region's
*value*, which was never set, and it re-reads the focused element only when the
focused node id changes, which it never did.

macOS now gets its own tree. Everything spoken goes through a single live
region, so the list, mode and error announcements, the typed-character echo,
and the `w` position report are all read out.

Set `SICOMPASS_A11Y_DEBUG=1` to trace the adapter if speech ever goes missing.

### The `curl | sh` and `irm | iex` installers are gone

`sicompass-installer.sh` and `sicompass-installer.ps1` are no longer built. Both
came from cargo-dist templates aimed at command-line tools: they copied a binary
and edited PATH, with no way to install anything the app depends on. That is
fine for a CLI and not enough for a windowed app, which needs a Vulkan loader,
`at-spi2-core` for screen readers, and `xvfb` for the web browser on Linux, and
MoltenVK on macOS.

Use the package for your system instead. Every platform has one that declares
its own dependencies:

- **Windows**: the `.msi`, which also adds the Start Menu entry the PowerShell
  installer never could.
- **macOS**: the `.dmg`, which bundles MoltenVK.
- **Linux**: the `.deb`, `.rpm`, AppImage, or `nix run
  github:friendlyflow/sicompass`.

The portable `.tar.xz` and `.zip` archives are unchanged, for anyone who would
rather unpack a binary by hand.

## 0.1.9

### Downloads for Windows, macOS and Linux

Every platform now has a real installer. Previously only Windows had a package,
and it could not actually start.

- **Windows**: a PowerShell one-liner, or an `.msi` that adds a Start Menu
  entry and an application icon.
- **macOS**: a `.dmg` for Apple Silicon and one for Intel, each bundling
  MoltenVK so there is nothing else to install. Also reachable with
  `curl ... | sh`.
- **Linux**: `.deb`, `.rpm`, AppImage, a `curl ... | sh` installer, and
  `nix run github:friendlyflow/sicompass`.

### The published binary now starts

Releases up to and including 0.1.8 shipped an executable that read its shaders
and fonts from the working directory and shipped neither, so it exited at
startup unless launched from a source checkout.

- Shaders are compiled to SPIR-V and embedded in the binary.
- Fonts are embedded in the binary.
- The `assets/` tree is now found relative to the executable, so it works from
  an archive, an `.app` bundle, a `.deb`, an AppImage, the `.msi` and Nix
  without any wrapper script.

### macOS support

macOS was previously unreleasable. `ash::Entry::load()` looks for
`libvulkan.dylib`, which no Mac has, and the Vulkan instance was created
without the portability flags MoltenVK needs, so it would have found no GPU
even after loading.

- Vulkan is now loaded from the bundled MoltenVK, the LunarG SDK, or Homebrew,
  in that order.
- `VK_KHR_portability_enumeration` and `VK_KHR_portability_subset` are enabled
  where required.
- The app is ad-hoc signed. It is not yet notarized, so clear the quarantine
  flag once after downloading: `xattr -dr com.apple.quarantine
  /Applications/sicompass.app`

### Colour emoji now render

Emoji in chat and email content were silently invisible on every shipped
build. FreeType only decodes Noto Color Emoji's PNG bitmap strikes when it is
compiled with PNG support, and the release builds were falling back to a
vendored FreeType that is not, so glyphs came back zero-sized rather than as
an error. All three platforms now build against a PNG-capable FreeType, and
`sicompass --check` reports whether yours does.

### Changed

- The default monospace face is now DejaVu Sans Mono. The previous face was
  Microsoft Consolas, which cannot be redistributed, and which in practice
  covered only 600 codepoints with no box-drawing glyphs, so most of the
  interface was already being drawn from the DejaVu fallback.
- The application has an icon, on every platform.
- Windows release builds no longer open a console window behind the app.
- `sicompass --check` now reports where resources resolved to, whether colour
  emoji can render, and which Vulkan devices are visible, instead of checking
  for files that no longer exist on disk. It is the first thing to run when
  the app will not start. Set `SICOMPASS_CHECK_FILE` to also write the report
  to a file, which is the only way to read it on Windows, where the app has no
  console.
- `No suitable Vulkan GPU found` now says how many devices were enumerated,
  which distinguishes a driver problem from a capability problem.

### Fixed

- `bundled-sdl3` builds on Linux. The feature enabled `sdl3-sys/no-sdl-libc`
  on every platform, which un-defined `HAVE_STDIO_H` in SDL's build and broke
  the `<errno.h>` include in `SDL_iostream.c` under GCC. It is now applied only
  on Windows, where it is genuinely needed. CI builds the same way the release
  does as a result.
