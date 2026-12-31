# File-browser provider strings — Belgian French.

filebrowser-display-name = navigateur de fichiers

# Messages d'erreur
filebrowser-error-redo-delete-trash-failed = refaire la suppression : corbeille échouée : { $err }
filebrowser-error-open-with-not-file = ouvrir avec : sélectionnez un fichier, pas un dossier
filebrowser-error-open-with-no-filename = ouvrir avec : impossible d'extraire le nom du fichier
filebrowser-error-open-with = impossible d'ouvrir { $name } : { $err }
filebrowser-error-create-file = impossible de créer { $name } : { $err }
filebrowser-error-create-directory = impossible de créer le dossier { $name } : { $err }
filebrowser-error-delete = impossible de supprimer { $name } : { $err }
filebrowser-error-rename = impossible de renommer { $old } en { $new } : { $err }
filebrowser-error-copy = impossible de coller { $name } : { $err }
filebrowser-error-add-here = impossible d'ajouter dans { $dir } : { $err }
filebrowser-error-revert = impossible de rétablir { $name } : { $err }
filebrowser-error-revert-many = impossible de rétablir { $count } fichiers, le premier est { $name } : { $err }
filebrowser-error-delete-many = impossible de supprimer { $count } fichiers, le premier est { $name } : { $err }
filebrowser-error-revert-unknown = on ne sait pas où il était. Copiez-le avec Ctrl+C
filebrowser-error-revert-forgotten = le navigateur de fichiers a redémarré depuis, et ne connaît plus ce rétablissement
filebrowser-error-delete-inside = supprimez le dossier entier depuis la liste de la corbeille
filebrowser-error-in-trash = cela ne marche pas en mode corbeille
filebrowser-error-trash-list = impossible de lire la corbeille : { $err }
filebrowser-error-trash-no-access = macOS ne laisse pas Sicompass lire la corbeille. Donnez-lui l'accès complet au disque dans Réglages Système, Confidentialité et sécurité
filebrowser-error-reason-permission-denied = permission refusée
filebrowser-error-reason-exists = il y en a déjà un avec ce nom
filebrowser-error-reason-missing = il n'est plus là
filebrowser-error-reason-no-space = le disque est plein
filebrowser-error-reason-into-itself = un dossier ne peut pas aller dans lui-même

filebrowser-description = Vos fichiers et dossiers comme une liste de listes : parcourir, renommer, créer, copier, déplacer et supprimer, le tout annulable.
filebrowser-radio-sort-order = ordre de tri
filebrowser-checkbox-clean-trash = supprimer définitivement ce qui est dans la corbeille depuis plus de 30 jours, au démarrage du navigateur de fichiers

filebrowser-trash-empty = la corbeille est vide
filebrowser-trash-total-one = 1 fichier
filebrowser-trash-total-many = { $count } fichiers
filebrowser-trash-total-size = { $files }, { $size }
filebrowser-trash-total-more = { $files }, plus de { $size }
filebrowser-trash-more-than = plus de { $size }
filebrowser-trash-from = de { $folder }
filebrowser-trash-deleted = supprimé le { $date }
filebrowser-trash-deleting = suppression, { $done } sur { $count }
filebrowser-trash-reverting = rétablissement, { $done } sur { $count }
filebrowser-trash-undoing = de nouveau vers la corbeille, { $done } sur { $count }
filebrowser-trash-renamed = { $name } est revenu sous le nom { $new }, car son nom était pris
filebrowser-trash-renamed-many = { $count } fichiers sont revenus sous un autre nom, car le leur était pris. Le premier est { $new }
filebrowser-trash-no-file = cette ligne n'est pas un fichier
filebrowser-months = janv. févr. mars avr. mai juin juil. août sept. oct. nov. déc.
filebrowser-size-units = o ko Mo Go To
filebrowser-size-point = ,

filebrowser-tutorial = Navigateur de fichiers, depuis le store : votre système de fichiers sous forme d'arbre. Entrez dans les dossiers avec Droite, renommez avec i, et créez, copiez, collez ou supprimez des éléments sur place. Ctrl+A ou Ctrl+I et un nom crée un fichier, et un nom qui se termine par deux-points crée un dossier. Les fichiers commençant par un point, et sous Windows ceux que Windows masque, sont masqués. Lancez la commande deux-points show/hide hidden files pour les voir.
filebrowser-tutorial-2 = Mode visuel, dans chaque dossier : appuyez sur v et chaque ligne reçoit une case à cocher. Entrée coche une ligne, Shift+Haut et Shift+Bas cochent en avançant, Ctrl+A coche tout, et f cherche. Dans la recherche aussi, Ctrl+A coche les lignes affichées. Ensuite i ou a modifie tous les noms cochés à la fois, depuis leur début ou depuis leur fin. Après a, appuyez quatre fois sur Gauche pour être juste avant .jpg dans chaque nom, et tapez. Suppr, Ctrl+X et Ctrl+C agissent sur toutes les lignes cochées, et Ctrl+Z annule toute l'étape. La copie et la suppression continuent en arrière-plan, et Ctrl+Z les arrête.
filebrowser-tutorial-3 = Mode corbeille : lancez la commande deux-points trash mode pour voir ce qu'il y a dans la corbeille, le plus récent d'abord. Chaque ligne dit où était le fichier, quand il a été supprimé et sa taille, et f cherche dans tout cela. Appuyez sur r pour rétablir un fichier là où il était. S'il y a entre-temps un autre fichier de ce nom, il revient comme une copie à côté. Ctrl+Z annule un rétablissement. Droite regarde dans un dossier supprimé, où r rétablit un seul fichier. Ctrl+C copie un fichier, à coller dans n'importe quel dossier. Suppr supprime définitivement, et demande d'abord. Avec v vous cochez des lignes, et r, Suppr et Ctrl+C agissent sur toutes. La commande deux-points empty trash supprime tout. Échap revient à votre dossier. Dans les paramètres, sous navigateur de fichiers, vous pouvez laisser la corbeille se vider d'elle-même après 30 jours.
