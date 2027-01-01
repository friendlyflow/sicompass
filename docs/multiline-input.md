# Multiline text fields

How to give a provider or plugin a text field that edits well: long text that
wraps, `Ctrl+Enter` for a new line, Up/Down that follow the lines on screen, a
selection that follows them too, and one shape round the whole field (a blue
border in the app's own Insert mode, one background block in a dashboard).

There is one implementation of all of that, and this page is about using it
rather than writing another one. It comes in two forms:

- **`<input>`**, which the app edits for you. Almost every provider uses this.
- **`sicompass_sdk::input`**, the same model as plain data, for a surface the app
  does not draw (a dashboard, built in or in a plugin).

## 1. The default: emit `<input>`

Put the editable part of a row in an `<input>` tag:

```rust
use sicompass_sdk::tags;

FfonElement::new_str(format!("<id>{id}</id>{}", tags::format_input(&text)))
```

Text before and after the tag is drawn as a non-editable prefix and suffix. When
the user presses `i` or `a` on the row, the app's Insert mode takes over, and you
get all of the following without writing any editing code:

| Key | Does |
|---|---|
| typing, Backspace, Delete, Left/Right | edit at the caret |
| `Ctrl+Enter` | insert a new line (`\n`) |
| Up / Down | same column on the previous or next **visual** line (a soft wrap counts as a line). Up on the first line goes to the start, Down on the last goes to the end |
| Shift + arrows, Shift+Home/End | extend the selection (with Ctrl as well, by word or to the ends of the whole text) |
| Home / End | start or end of the current **visual** line, as Up and Down count them |
| `Ctrl+Home` / `Ctrl+End` | start or end of the whole text |
| `Ctrl+Left` / `Ctrl+Right` | start of the word before, end of the word after (`input::word_left`/`word_right`). In a `<password>` field, the start or end of the field |
| `Ctrl+Backspace` / `Ctrl+Delete` | delete the selection, or back to the start or on to the end of the word, in one undo step |
| `Enter` | confirm: the app calls your `commit_edit(old, new)` |
| Escape | leave Insert mode |
| `Ctrl+Z` / `Ctrl+Y` | undo and redo each typed chunk (see [undo-redo-timeline.md](undo-redo-timeline.md)) |

The field wraps at the content width, draws one rounded `selected` block behind
the whole buffer, and announces itself to the screen reader like any other row.

The label before the field wraps too, and the field goes on after its last line. Where
the field's first word does not fit there it starts below the label. Text after the field
follows its last line the same way. The lines break where they do outside insert mode (`view::field_flow` in sicompass-ui).

A field taller than the window scrolls inside its row: the line of the caret is always on
screen after a move or an edit, and the wheel scrolls without moving the caret. The header
then says insert scroll mode. It is a name only, the keys are the ones above, and a
provider does nothing for it (`layout::FieldView` in sicompass-ui). A dashboard scrolls its
own field.

While you edit, a move says the character, word or line
it went to or over, and a delete says what it took out (`*` for each character in a
`<password>`).

Some screen readers are given the field as a real text field instead: its text, the
lines on screen, the caret and the selection, without the rest of the row. They are Orca
on a Linux desktop that lets it hear the keyboard (the session bus has
`org.freedesktop.a11y.Manager`), and NVDA. The screen reader then says moving
and deleting by its own settings, and the app says neither. The app still says a paste
and an indent. VoiceOver is not: it says nothing of the caret in a text field of ours, so
on macOS the field stays the row and the app says the keys and the moves.

A typed key is heard once. Where the screen reader's settings leave it out (key echo
off), the app says it, see `typing_echo` in sicompass-ui. It asks Orca on the session bus
and reads NVDA's `nvda.ini`. VoiceOver does not echo keys typed in it, so there the app
says every character. NVDA with "speak typed characters" off is the exception: the user
asked for silence, so the app says no typed key either (`TypingEcho::quiet`).

A `<password>` keeps its `*`, and its text is never handed to the screen reader. This
is `AppRenderer::screen_reader_reads_field` and `accesskit_sdl::push_field` in
sicompass-ui. A dashboard is not covered, since the app does not know its field.

Use `<password>` instead of `<input>` for a secret. It edits identically and is
drawn masked.

### Committing

`commit_edit(old, new)` receives the text with the tag stripped. It can contain
`\n`, so store it in a format that keeps newlines (JSON does, a one-line-per-record
file does not) and put it back into the tag unchanged on the next `fetch`.

The FFON label is markup, so text that could look like a tag must be escaped.
The git client, notes and project management plugins
(`../gitclient-plugin-sicompass`, `../notes-plugin-sicompass`,
`../projectmanagement-plugin-sicompass`) each carry a small
`escape.rs` that escapes `<` and `>` on the way out and undoes it in
`commit_edit`. Copy that pattern.

Two capability flags change what happens around an edit:

- `supports_structural_edit() -> true` lets the app add, delete and reorder your
  rows with its generic keys, and hands you the result in
  `sync_ffon_body_children`. Notes and project management use it.
- `has_editor_semantics() -> true` means "each row is one line of a document":
  Enter adds a row and leaving Insert commits. The text editor and the email body
  use it. Pick it when a line is the natural unit of your data (source code,
  mail). Pick a plain multiline `<input>` when a whole paragraph is one value
  (a note, a commit message, a card).

## 2. A surface the app does not draw: `sicompass_sdk::input`

A dashboard receives raw keys in `dashboard_key` and text in `dashboard_text`, and
draws its own cell grid. It has no `<input>` to lean on, so it edits text itself.
Build that on the SDK model, not on a fresh `String` and caret. The project
management board (`../projectmanagement-plugin-sicompass`) is the worked example. A
plugin process has the same module, since `sicompass_sdk::input` is there with
`default-features = false` too.

The model has two parts:

- `InputLine { start, end, indent_cols }`: one visual line, as a byte range into
  the text and the columns it is indented by on screen.
- `InputState { text, caret, anchor, goal_col }`: the field. Positions are **byte
  offsets**, columns are **characters**. That is exact for the app's monospace
  font and for a cell grid.

### The recipe

1. **Lay out once.** Turn the text into lines with
   `input::wrap_cells(text, first_cols, rest_cols, rest_indent)`. It honours `\n`,
   keeps repeated spaces, and splits words longer than the line. The board wraps a
   card with a two-cell hanging indent (`render::card_lines`).
2. **Draw from those lines.** One row of cells per `InputLine`, indented by
   `indent_cols`.
3. **Draw one background block.** Set `DashboardFrame::selection` to a single
   `DashboardSelection` covering every line of the field. The app paints it as one
   rounded shape. Do not fill each line separately.
4. **Place the caret from the same lines.** `input::line_of(text, &lines, caret)`
   gives `(line, column)`, indent included. Set `DashboardFrame::cursor` and
   `cursor_style: DashboardCursor::Bar` (in a plugin, `Frame::cursor` and
   `cursor_style: CursorStyle::Bar`, which the app passes through).
5. **Route keys to `InputState`.** `insert_str`, `backspace`, `delete_forward`,
   `left`, `right`, `home`, `end`, and `up`/`down(&lines, extend)`. With Ctrl:
   `word_left`/`word_right(extend)` for the arrows, `delete_word_back` and
   `delete_word_forward` for Backspace and Delete, `text_home`/`text_end(extend)`
   for Home and End. Pass the lines
   from step 1 **for the width you last drew at** (remember it in
   `dashboard_render`), so Up/Down move through what the user saw.
6. **Keep the keys the app uses.** Enter confirms, `Ctrl+Enter` inserts `"\n"`,
   Tab calls `indent` (four spaces, or every selected line indented), Shift+Tab
   `unindent` (up to four spaces or one `\t` off each line), and Escape leaves.
   `backspace` already takes a Tab back in the spaces that start a line. A field
   that answers to different keys than every other field is a field users get
   wrong.

The app's own Insert mode calls the same free functions (`input::indent`,
`input::unindent`, `input::backspace_from`) on its buffer, so a Tab in a
dashboard and a Tab in an `<input>` cannot drift apart. In Insert, Ctrl+: opens
a list to search from the field: first what the provider can do with the field
and its selection (`field_actions`, such as the word processor's bold on the
highlighted text), then its `completions()`, its commands where `:` has a
palette, and the other rows of the level. Enter on an action changes the field
and stays in Insert (`apply_field_action`). In a list with `"markup": true` the
field never shows tags: Insert fills it with `markup::field_text` of the row,
the text a reader sees, and the provider merges the plain text it is given back
into its markup, so formatting is only ever changed through such an action. Enter on another row fills the
field (a word at the caret, a whole line, or a row's text) or saves it and runs
the command.

```rust
fn insert_key(&mut self, key: DashboardKey) -> bool {
    use DashboardKeysym as K;
    let lines = self.edit_lines(); // wrap_cells at the last drawn width
    let Some(field) = self.field.as_mut() else { return false };
    match key.keysym {
        K::Enter if key.ctrl => field.insert_str("\n"),
        K::Enter | K::Escape => { self.commit(); return true }
        K::Backspace => field.backspace(),
        K::Tab if key.shift => { field.unindent(); }
        K::Tab => field.indent(),
        K::Up => field.up(&lines, key.shift),
        K::Down => field.down(&lines, key.shift),
        // ...
        _ => return false,
    }
    true
}
```

## 3. Customisation points

| You want | Do |
|---|---|
| a label before the value | put it before the `<input>` tag. It is the prefix, and the first line's `indent_cols` |
| a unit or hint after the value | put it after the tag (the suffix) |
| a hanging indent on wrapped lines | `rest_indent` in `wrap_cells` |
| a narrower first line | `first_cols` smaller than `rest_cols` |
| one row per line of a document | `has_editor_semantics() -> true` instead of a multiline value |
| a secret | `<password>` |

## 4. Checklist

- One layout (a single `Vec<InputLine>`) feeds drawing, caret, selection and
  Up/Down. If you compute wrapping twice, they will disagree on some input.
- In a dashboard, one background block for the field, not one per line.
- Up on the first line goes to the start, Down on the last goes to the end.
- A run of Up/Down keeps its column across short lines (`goal_col`).
- Byte offsets for positions, characters for columns. Test with `é` and an
  emoji.
- `\n` survives `commit_edit`, storage and the next `fetch`.
- Tests: a wrapped single line walked with Up/Down, a `Ctrl+Enter` line crossed with
  Up/Down, both edges, and a render of text containing `\n`.
