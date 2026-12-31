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
# The { $err } of the messages above when the system refused for lack of rights.
filebrowser-error-reason-permission-denied = permission denied
filebrowser-error-reason-exists = there is one with that name already

filebrowser-description = Your files and folders as a list of lists: browse, rename, create, copy, move and delete, all undoable.
filebrowser-radio-sort-order = sort order

# The tutorial's paragraphs about this program, under its programs section:
# <name>-tutorial, then <name>-tutorial-2 and so on, read until one is missing.
filebrowser-tutorial = File browser, from the Store: your filesystem as a tree. Enter directories with Right, rename with i, and create, copy, paste, or delete items inline. Ctrl+A or Ctrl+I and a name makes a file, and a name ending in a colon makes a folder. Files whose names start with a dot, and on Windows the files Windows hides, are hidden. Run the colon command show/hide hidden files to see them.
filebrowser-tutorial-2 = Visual mode, in every folder: press v and each row gets a checkbox. Enter checks a row, Shift+Up and Shift+Down check as you move, Ctrl+A checks all, and f searches. In the search too, Ctrl+A checks the rows it shows. Then i or a edits all checked names at once, from their start or from their end. With a, press Left four times to be just before .jpg in every name, and type. Delete, Ctrl+X and Ctrl+C work on all checked rows, and Ctrl+Z takes back the whole step. Copying and deleting go on in the background, and Ctrl+Z stops them.
