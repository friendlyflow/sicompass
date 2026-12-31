# Text-editor provider strings — English (source/fallback).

texteditor-display-name = text editor

# Error messages
texteditor-error-undo-delete-line-write-failed = undo delete line: failed to write file
texteditor-error-undo-insert-line-write-failed = undo insert line: failed to write file
texteditor-error-redo-delete-line-write-failed = redo delete line: failed to write file
texteditor-error-redo-insert-line-write-failed = redo insert line: failed to write file
texteditor-error-redo-delete-trash-failed = redo delete: trash failed: { $err }
texteditor-error-create-file = could not create { $name }: { $err }
texteditor-error-create-directory = could not create folder { $name }: { $err }
texteditor-error-delete = could not delete { $name }: { $err }
texteditor-error-rename = could not rename { $old } to { $new }: { $err }
texteditor-error-save = could not save { $name }: { $err }
texteditor-error-add-here = cannot add to { $path }: { $err }
texteditor-error-change-here = cannot change { $path }: { $err }
# The { $err } of the messages above when the system refused for lack of rights.
texteditor-error-reason-permission-denied = permission denied
texteditor-error-reason-exists = there is one with that name already
texteditor-error-reason-unreadable = the file cannot be read
texteditor-error-reason-line-gone = that line is no longer in the file

# A .ff file: a tree of nodes, each hashed over its children and its text.
# Every level of a .ff file opens with this row. Inside it: the hash of the
# node whose children the level shows.
texteditor-ff-header = header
texteditor-ff-sha256 = sha256: { $hash }
texteditor-ff-invalid = (not a valid .ff file: { $err })
texteditor-ff-reason-truncated = it ends in the middle of a node
texteditor-ff-reason-trailing = there are bytes after its root node
texteditor-ff-reason-utf8 = a node's text is not UTF-8
texteditor-ff-reason-too-deep = its nodes nest more than 256 levels deep
texteditor-ff-reason-no-node = that node is no longer there
texteditor-error-ff-hash = { $name } was changed outside sicompass or is damaged, its hashes do not match. Saving it writes new ones.
texteditor-ff-reason-too-large = a node holds more than 4 GiB
texteditor-error-undo-ff-write-failed = undo: failed to write the .ff file
texteditor-error-redo-ff-write-failed = redo: failed to write the .ff file

texteditor-description = Edit any text file as a list of its lines, with indentation and sections as levels, and every change undoable.
texteditor-setting-path = text editor path
texteditor-radio-line-numbers = line numbers

# The tutorial's paragraphs about this program, under its programs section:
# <name>-tutorial, then <name>-tutorial-2 and so on, read until one is missing.
texteditor-tutorial = Text editor, from the Store: press Right on a file to open its contents as a tree and edit the lines inline. In a folder, Ctrl+A or Ctrl+I and a name makes a file, and a name ending in a colon makes a folder. Every change is on the undo timeline.
texteditor-tutorial-2 = Visual mode, for lines and for files: press v and each row gets a checkbox. Enter checks a row, Shift+Up and Shift+Down check as you move, Ctrl+A checks all, and f searches. In the search too, Ctrl+A checks the rows it shows. Then i or a edits all checked rows at once, from their start or from their end. With i, type two slashes to turn every checked line into a comment. Delete, Ctrl+X and Ctrl+C work on all checked rows, Ctrl+V pastes them after the row you are on, and Ctrl+Z takes back the whole step.
