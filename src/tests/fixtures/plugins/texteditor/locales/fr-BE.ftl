# Text-editor provider strings — Belgian French.

texteditor-display-name = éditeur de texte

# Messages d'erreur
texteditor-error-undo-delete-line-write-failed = annuler la suppression de ligne : écriture du fichier échouée
texteditor-error-undo-insert-line-write-failed = annuler l'insertion de ligne : écriture du fichier échouée
texteditor-error-redo-delete-line-write-failed = refaire la suppression de ligne : écriture du fichier échouée
texteditor-error-redo-insert-line-write-failed = refaire l'insertion de ligne : écriture du fichier échouée
texteditor-error-redo-delete-trash-failed = refaire la suppression : corbeille échouée : { $err }
texteditor-error-create-file = impossible de créer { $name } : { $err }
texteditor-error-create-directory = impossible de créer le dossier { $name } : { $err }
texteditor-error-delete = impossible de supprimer { $name } : { $err }
texteditor-error-rename = impossible de renommer { $old } en { $new } : { $err }
texteditor-error-save = impossible d'enregistrer { $name } : { $err }
texteditor-error-add-here = impossible d'ajouter dans { $path } : { $err }
texteditor-error-change-here = impossible de modifier { $path } : { $err }
texteditor-error-reason-permission-denied = permission refusée
texteditor-error-reason-exists = il y en a déjà un avec ce nom
texteditor-error-reason-unreadable = le fichier ne peut pas être lu
texteditor-error-reason-line-gone = cette ligne n'est plus dans le fichier

# A .ff file: a tree of nodes, each hashed over its children and its text.
# Every level of a .ff file opens with this row. Inside it: the hash of the
# node whose children the level shows.
texteditor-ff-header = en-tête
texteditor-ff-sha256 = sha256 : { $hash }
texteditor-ff-invalid = (fichier .ff non valide : { $err })
texteditor-ff-reason-truncated = il s'arrête au milieu d'un nœud
texteditor-ff-reason-trailing = il reste des octets après son nœud racine
texteditor-ff-reason-utf8 = le texte d'un nœud n'est pas en UTF-8
texteditor-ff-reason-too-deep = ses nœuds sont imbriqués sur plus de 256 niveaux
texteditor-ff-reason-no-node = ce nœud n'existe plus
texteditor-error-ff-hash = { $name } a été modifié hors de sicompass ou est endommagé, ses hachages ne correspondent pas. L'enregistrer en écrit de nouveaux.
texteditor-ff-reason-too-large = un nœud contient plus de 4 Gio
texteditor-error-undo-ff-write-failed = annuler : impossible d'écrire le fichier .ff
texteditor-error-redo-ff-write-failed = rétablir : impossible d'écrire le fichier .ff

texteditor-description = Modifiez tout fichier texte comme une liste de ses lignes, avec l'indentation et les sections comme niveaux, et chaque modification annulable.
texteditor-setting-path = chemin de l'éditeur de texte
texteditor-radio-line-numbers = numéros de ligne

texteditor-tutorial = Éditeur de texte, depuis le store : appuyez sur Droite sur un fichier pour ouvrir son contenu sous forme d'arbre et modifier les lignes sur place. Dans un dossier, Ctrl+A ou Ctrl+I et un nom crée un fichier, et un nom qui se termine par deux-points crée un dossier. Chaque changement est sur la chronologie d'annulation.
texteditor-tutorial-2 = Mode visuel, pour les lignes et pour les fichiers : appuyez sur v et chaque ligne reçoit une case à cocher. Entrée coche une ligne, Shift+Haut et Shift+Bas cochent en avançant, Ctrl+A coche tout, et f cherche. Dans la recherche aussi, Ctrl+A coche les lignes affichées. Ensuite i ou a modifie toutes les lignes cochées à la fois, depuis leur début ou depuis leur fin. Après i, tapez deux barres obliques pour faire un commentaire de chaque ligne cochée. Suppr, Ctrl+X et Ctrl+C agissent sur toutes les lignes cochées, Ctrl+V les colle après la ligne où vous êtes, et Ctrl+Z annule toute l'étape.
