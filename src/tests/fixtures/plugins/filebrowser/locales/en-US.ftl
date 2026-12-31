# File-browser provider strings — English (source/fallback).

filebrowser-display-name = file browser

# Error messages. Dynamic substitutions use named Fluent parameters so
# translators can rearrange them in their own grammar.
filebrowser-error-redo-delete-trash-failed = redo delete: trash failed: { $err }
filebrowser-error-open-with-not-file = open with: select a file, not a directory
filebrowser-error-open-with-no-filename = open with: could not extract filename
filebrowser-error-open-with = could not open { $name }: { $err }
filebrowser-error-create-file = could not create { $name }: { $err }
filebrowser-error-create-directory = could not create folder { $name }: { $err }
filebrowser-error-delete = could not delete { $name }: { $err }
filebrowser-error-rename = could not rename { $old } to { $new }: { $err }
filebrowser-error-copy = could not paste { $name }: { $err }
filebrowser-error-add-here = cannot add to { $dir }: { $err }
filebrowser-error-revert = could not revert { $name }: { $err }
filebrowser-error-revert-many = could not revert { $count } files, the first is { $name }: { $err }
filebrowser-error-delete-many = could not delete { $count } files, the first is { $name }: { $err }
filebrowser-error-revert-unknown = it is not known where it was. Copy it out with Ctrl+C
filebrowser-error-revert-forgotten = the file browser was started again since, and no longer knows this revert
filebrowser-error-delete-inside = delete the whole folder from the trash list
filebrowser-error-in-trash = that does not work in trash mode
filebrowser-error-trash-list = could not read the trash: { $err }
filebrowser-error-trash-no-access = macOS does not let Sicompass read the trash. Give it Full Disk Access in System Settings, Privacy & Security
# The { $err } of the messages above when the system refused for lack of rights.
filebrowser-error-reason-permission-denied = permission denied
filebrowser-error-reason-exists = there is one with that name already
filebrowser-error-reason-missing = it is not there any more
filebrowser-error-reason-no-space = the disk is full
filebrowser-error-reason-into-itself = a folder cannot go into itself

filebrowser-description = Your files and folders as a list of lists: browse, rename, create, copy, move and delete, all undoable.
filebrowser-radio-sort-order = sort order
filebrowser-checkbox-clean-trash = delete what is in the trash for more than 30 days, for good, when the file browser starts

# Trash mode. The first row is the total, then what is being done. The rest of a row
# stands behind the file's name: report.txt, from ~/Documents, deleted 30 Dec 2026 14:02, 1.2 MB
filebrowser-trash-empty = the trash is empty
filebrowser-trash-total-one = 1 file
filebrowser-trash-total-many = { $count } files
filebrowser-trash-total-size = { $files }, { $size }
filebrowser-trash-total-more = { $files }, more than { $size }
filebrowser-trash-more-than = more than { $size }
filebrowser-trash-from = from { $folder }
filebrowser-trash-deleted = deleted { $date }
filebrowser-trash-deleting = deleting, { $done } of { $count } done
filebrowser-trash-reverting = reverting, { $done } of { $count } done
filebrowser-trash-undoing = moving to the trash again, { $done } of { $count } done
filebrowser-trash-renamed = { $name } is back as { $new }, because its name was taken
filebrowser-trash-renamed-many = { $count } files are back under another name, because theirs was taken. The first is { $new }
filebrowser-trash-no-file = this row is not a file
# The months, and the units of 1000, each separated by a space. Then the decimal point.
filebrowser-months = Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec
filebrowser-size-units = B kB MB GB TB
filebrowser-size-point = .

# The tutorial's paragraphs about this program, under its programs section:
# <name>-tutorial, then <name>-tutorial-2 and so on, read until one is missing.
filebrowser-tutorial = File browser, from the Store: your filesystem as a tree. Enter directories with Right, rename with i, and create, copy, paste, or delete items inline. Ctrl+A or Ctrl+I and a name makes a file, and a name ending in a colon makes a folder. Files whose names start with a dot, and on Windows the files Windows hides, are hidden. Run the colon command show/hide hidden files to see them.
filebrowser-tutorial-2 = Visual mode, in every folder: press v and each row gets a checkbox. Enter checks a row, Shift+Up and Shift+Down check as you move, Ctrl+A checks all, and f searches. In the search too, Ctrl+A checks the rows it shows. Then i or a edits all checked names at once, from their start or from their end. With a, press Left four times to be just before .jpg in every name, and type. Delete, Ctrl+X and Ctrl+C work on all checked rows, and Ctrl+Z takes back the whole step. Copying and deleting go on in the background, and Ctrl+Z stops them.
filebrowser-tutorial-3 = Trash mode: run the colon command trash mode to see what is in the trash, the newest first. Each row says where the file was, when it was deleted and how big it is, and f searches all of that. Press r to revert a file, which puts it back where it was. When there is another file with its name by now, it comes back as a copy next to it. Ctrl+Z takes a revert back. Right looks inside a deleted folder, where r reverts a single file. Ctrl+C copies a file out, to paste in any folder. Delete deletes for good, and asks first. With v you check rows, and r, Delete and Ctrl+C work on all of them. The colon command empty trash deletes everything. Escape goes back to your folder. In Settings, under file browser, you can let the trash clean itself up after 30 days.
