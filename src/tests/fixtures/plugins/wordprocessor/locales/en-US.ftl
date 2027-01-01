# Word processor plugin strings, English (source and fallback).
#
# Command ids are language-neutral and never come from here: `handle_command`
# matches the raw strings in `CMD_*`. Only their labels translate.
# No em dashes and no semicolons, in every language (a test holds that).

wordprocessor-display-name = word processor
wordprocessor-description = A word processor: walk your folders to a .ff document and write it as paragraphs, with styles, lists, pictures and a page on d. Saves as PDF and HTML. Opens Word, OpenOffice and PDF files read-only.
wordprocessor-setting-path = word processor path

# The first row of a document, and of every level in it, as in the text editor.
# It must match no paragraph's text.
wordprocessor-meta = meta
# What is at the top and at the bottom of the pages.
wordprocessor-page-header = page header
wordprocessor-page-footer = page footer
wordprocessor-first-page-header = header of the first page
wordprocessor-first-page-footer = footer of the first page
wordprocessor-sha256 = sha256: { $hash }

# The meta's settings.
wordprocessor-setting-size = page size
wordprocessor-setting-orientation = orientation
wordprocessor-orientation-portrait = portrait
wordprocessor-orientation-landscape = landscape
wordprocessor-setting-font = font
wordprocessor-setting-heading-font = heading font
wordprocessor-font-same = same as the text
wordprocessor-font-stand-in = { $font } is not installed, { $stand-in } stands in for it

wordprocessor-folder-missing = the folder { $path } cannot be read: { $err }
wordprocessor-error-open = { $file } could not be opened: { $err }
wordprocessor-error-save = { $file } could not be saved: { $err }
wordprocessor-error-export = { $file } could not be written: { $err }
wordprocessor-error-create = { $file } could not be made: { $err }
wordprocessor-error-rename = could not rename { $old } to { $new }: { $err }
wordprocessor-error-trash = could not delete { $file }: { $err }
wordprocessor-error-undo = could not undo: { $err }
wordprocessor-error-add-here = cannot add to { $path }: { $err }
wordprocessor-error-change-here = cannot change { $file }: { $err }
wordprocessor-error-read-only = { $file } is read-only, use the command save as .ff to edit a copy
wordprocessor-error-not-office = save as .ff is for a PDF, Word or OpenOffice file
wordprocessor-error-exists = { $file } is there already, nothing was written
wordprocessor-error-pdf-empty = there is nothing in this PDF to show
wordprocessor-error-pdf-password = it asks for a password
wordprocessor-pdf-page-picture = page { $page } as a picture
wordprocessor-pdf-page-unread = page { $page } could not be read whole
wordprocessor-error-no-document = stand on a document first
wordprocessor-error-no-paragraph = stand on a paragraph first
wordprocessor-error-not-picture = this paragraph is not a picture
wordprocessor-error-picture-style = a picture has a size, not a style
wordprocessor-error-picture-list = a picture cannot hold a list
wordprocessor-error-no-text = this row has no text of its own, go in with Right
wordprocessor-error-setting = write a setting as a name, a colon and a value, such as margin: 20mm
wordprocessor-error-value = { $value } is not a value for { $key }

# Said after an action.
wordprocessor-say-done = { $what }
wordprocessor-say-saved-as = saved as { $file }
wordprocessor-say-no-document = stand on a document first
wordprocessor-say-bullets = a bulleted list, press i to write its first item
wordprocessor-say-numbers = a numbered list, press i to write its first item
wordprocessor-say-page-break-on = a new page starts here
wordprocessor-say-page-break-off = no new page here any more

# The page on d.
wordprocessor-page-title = { $file }, the page, up and down turn it, Escape goes back
wordprocessor-page-of = page { $page } of { $pages }
wordprocessor-page-not-drawn = page { $page } is far from where you opened. Press Escape and then d to see it
wordprocessor-needs-newer-app = The page needs a newer sicompass. Update it to see it.

wordprocessor-cmd-style-normal = normal text
wordprocessor-cmd-style-title = title
wordprocessor-cmd-style-heading1 = heading 1
wordprocessor-cmd-style-heading2 = heading 2
wordprocessor-cmd-style-heading3 = heading 3
wordprocessor-cmd-style-small = small text
wordprocessor-cmd-style-quote = quote
wordprocessor-cmd-align-left = align left
wordprocessor-cmd-align-center = center
wordprocessor-cmd-align-right = align right
wordprocessor-cmd-bullets = bulleted list
wordprocessor-cmd-numbers = numbered list
wordprocessor-cmd-picture-small = small picture
wordprocessor-cmd-picture-medium = medium picture
wordprocessor-cmd-picture-large = large picture
wordprocessor-cmd-picture-full = picture as wide as the text
wordprocessor-cmd-pagebreak = new page before this
wordprocessor-cmd-save-pdf = save as PDF
wordprocessor-cmd-save-html = save as HTML
wordprocessor-cmd-save-ff = save as .ff

# Ctrl+: in a field: what can be done with the highlighted text.
wordprocessor-action-bold = bold
wordprocessor-action-italic = italic
wordprocessor-action-underline = underline
wordprocessor-action-highlight = highlight
wordprocessor-action-red = red
wordprocessor-action-blue = blue
wordprocessor-action-green = green
wordprocessor-action-link = link to { $address }
wordprocessor-action-plain = remove formatting
wordprocessor-action-picture = picture: { $file }

# Undo and redo labels.
wordprocessor-op-insert = insert
wordprocessor-op-delete = delete
wordprocessor-op-trash = delete { $file }
wordprocessor-op-settings = change the settings
wordprocessor-op-style = change the style
wordprocessor-op-align = change the alignment
wordprocessor-op-list = make a list
wordprocessor-op-picture-size = change the picture size
wordprocessor-op-page-break = new page
wordprocessor-op-format = format the text

# The tutorial's paragraphs about this program, under its programs section:
# <name>-tutorial, then <name>-tutorial-2 and so on, read until one is missing.
wordprocessor-tutorial = Word processor, from the Store: it walks your folders the way the spreadsheet does, from the word processor path setting (your home folder at first), and lists folders and documents only. Ctrl+A or Ctrl+I and a name: a new document, name.ff. A name ending in a colon makes a folder. i renames, and Ctrl+D moves a file to the trash. Right opens a document: a row for each paragraph, shown in its style.
wordprocessor-tutorial-2 = i edits a paragraph as plain text, and Enter keeps it. Ctrl+A writes a new paragraph after the one you are on, Ctrl+I one before it, and Ctrl+D deletes it. To format text, highlight it in Insert mode with Shift and the arrows, then Ctrl+: lists what to do with it: bold, italic, underline, highlight, red, blue or green, remove formatting, and link when the text is a web or e-mail address. It is done at once, and the paragraph shows it when you leave Insert mode. With nothing highlighted, Ctrl+: lists the pictures in the document's folder, to put one in after the paragraph.
wordprocessor-tutorial-3 = The command list, opened with :, styles the paragraph you stand on: a title, headings, small text, a quote, and its alignment. Bulleted list and numbered list give it items, which are its children: Right goes to them, and Ctrl+A adds the next. A picture paragraph has sizes, from small to as wide as the text. New page before this starts a new page. Ctrl+Z undoes each of these.
wordprocessor-tutorial-4 = Press m to show the meta of a document, its first row. It holds the settings of the whole document. The page size, such as A4 or Letter, the orientation, the font and the heading font are radio groups: Right enters one, and Enter picks a choice. The fonts are those on this computer. The margin, the font size and the line height are rows you edit with i, as a name, a colon and a value. A font that is not installed is replaced by one of the same widths, and the meta says so.
wordprocessor-tutorial-5 = d shows the page as it will print, on the paragraph you stand on. Up and Down, or Page Up and Page Down, turn the pages. Escape goes back to the list, on the first paragraph of that page. Save as PDF and save as HTML write the document beside it. Word, OpenOffice and PDF files open too, read-only, and save as .ff writes a copy that you can edit, its pictures in a folder beside it. A table is there row by row, with its cells side by side: Right goes into a row, where each cell is a row of its own. What stands at the top and bottom of every page is a row too, before the text.
