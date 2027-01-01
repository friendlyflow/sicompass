# Textes du traitement de texte, français.
# Pas de tiret cadratin ni de point-virgule (un test y veille).

wordprocessor-display-name = traitement de texte
wordprocessor-description = Un traitement de texte : parcourez vos dossiers jusqu'à un document .ff et écrivez-le en paragraphes, avec des styles, des listes, des images et une page sur d. Enregistre en PDF et en HTML. Ouvre les fichiers Word, OpenOffice et PDF en lecture seule.
wordprocessor-setting-path = chemin du traitement de texte

wordprocessor-meta = méta
# What is at the top and at the bottom of the pages.
wordprocessor-page-header = en-tête de page
wordprocessor-page-footer = pied de page
wordprocessor-first-page-header = en-tête de la première page
wordprocessor-first-page-footer = pied de la première page
wordprocessor-sha256 = sha256: { $hash }

wordprocessor-setting-size = format de page
wordprocessor-setting-orientation = orientation
wordprocessor-orientation-portrait = portrait
wordprocessor-orientation-landscape = paysage
wordprocessor-setting-font = police
wordprocessor-setting-heading-font = police des titres
wordprocessor-font-same = la même que le texte
wordprocessor-font-stand-in = { $font } n'est pas installée, { $stand-in } la remplace

wordprocessor-folder-missing = le dossier { $path } ne peut pas être lu : { $err }
wordprocessor-error-open = { $file } n'a pas pu être ouvert : { $err }
wordprocessor-error-save = { $file } n'a pas pu être enregistré : { $err }
wordprocessor-error-export = { $file } n'a pas pu être écrit : { $err }
wordprocessor-error-create = { $file } n'a pas pu être créé : { $err }
wordprocessor-error-rename = impossible de renommer { $old } en { $new } : { $err }
wordprocessor-error-trash = impossible de supprimer { $file } : { $err }
wordprocessor-error-undo = impossible d'annuler : { $err }
wordprocessor-error-add-here = impossible d'ajouter dans { $path } : { $err }
wordprocessor-error-change-here = impossible de modifier { $file } : { $err }
wordprocessor-error-read-only = { $file } est en lecture seule, utilisez la commande enregistrer en .ff pour modifier une copie
wordprocessor-error-not-office = enregistrer en .ff est pour un fichier PDF, Word ou OpenOffice
wordprocessor-error-exists = { $file } existe déjà, rien n'a été écrit
wordprocessor-error-pdf-empty = il n'y a rien à montrer dans ce PDF
wordprocessor-error-pdf-password = il demande un mot de passe
wordprocessor-pdf-page-picture = la page { $page } en image
wordprocessor-pdf-page-unread = la page { $page } n'a pas pu être lue en entier
wordprocessor-error-no-document = placez-vous d'abord sur un document
wordprocessor-error-no-paragraph = placez-vous d'abord sur un paragraphe
wordprocessor-error-not-picture = ce paragraphe n'est pas une image
wordprocessor-error-picture-style = une image a une taille, pas un style
wordprocessor-error-picture-list = une image ne peut pas contenir de liste
wordprocessor-error-no-text = cette ligne n'a pas de texte à elle, entrez avec droite
wordprocessor-error-setting = écrivez un réglage sous la forme d'un nom, deux-points et une valeur, comme margin: 20mm
wordprocessor-error-value = { $value } n'est pas une valeur pour { $key }

wordprocessor-say-done = { $what }
wordprocessor-say-saved-as = enregistré sous { $file }
wordprocessor-say-no-document = placez-vous d'abord sur un document
wordprocessor-say-bullets = une liste à puces, appuyez sur i pour écrire son premier élément
wordprocessor-say-numbers = une liste numérotée, appuyez sur i pour écrire son premier élément
wordprocessor-say-page-break-on = une nouvelle page commence ici
wordprocessor-say-page-break-off = plus de nouvelle page ici

wordprocessor-page-title = { $file }, la page, haut et bas la tournent, Échap revient
wordprocessor-page-of = page { $page } sur { $pages }
wordprocessor-page-not-drawn = la page { $page } est loin de celle ouverte. Appuyez sur Échap puis sur d pour la voir
wordprocessor-needs-newer-app = La page demande un sicompass plus récent. Mettez-le à jour pour la voir.

wordprocessor-cmd-style-normal = texte normal
wordprocessor-cmd-style-title = titre
wordprocessor-cmd-style-heading1 = titre 1
wordprocessor-cmd-style-heading2 = titre 2
wordprocessor-cmd-style-heading3 = titre 3
wordprocessor-cmd-style-small = petit texte
wordprocessor-cmd-style-quote = citation
wordprocessor-cmd-align-left = aligner à gauche
wordprocessor-cmd-align-center = centrer
wordprocessor-cmd-align-right = aligner à droite
wordprocessor-cmd-bullets = liste à puces
wordprocessor-cmd-numbers = liste numérotée
wordprocessor-cmd-picture-small = petite image
wordprocessor-cmd-picture-medium = image moyenne
wordprocessor-cmd-picture-large = grande image
wordprocessor-cmd-picture-full = image aussi large que le texte
wordprocessor-cmd-pagebreak = nouvelle page avant ceci
wordprocessor-cmd-save-pdf = enregistrer en PDF
wordprocessor-cmd-save-html = enregistrer en HTML
wordprocessor-cmd-save-ff = enregistrer en .ff

wordprocessor-action-bold = gras
wordprocessor-action-italic = italique
wordprocessor-action-underline = souligner
wordprocessor-action-highlight = surligner
wordprocessor-action-red = rouge
wordprocessor-action-blue = bleu
wordprocessor-action-green = vert
wordprocessor-action-link = lien vers { $address }
wordprocessor-action-plain = enlever la mise en forme
wordprocessor-action-picture = image : { $file }

wordprocessor-op-insert = insérer
wordprocessor-op-delete = supprimer
wordprocessor-op-trash = supprimer { $file }
wordprocessor-op-settings = modifier les réglages
wordprocessor-op-style = modifier le style
wordprocessor-op-align = modifier l'alignement
wordprocessor-op-list = faire une liste
wordprocessor-op-picture-size = modifier la taille de l'image
wordprocessor-op-page-break = nouvelle page
wordprocessor-op-format = mettre en forme le texte

wordprocessor-tutorial = Traitement de texte, depuis le Store : il parcourt vos dossiers comme le tableur, à partir du réglage chemin du traitement de texte (votre dossier personnel au départ), et ne liste que les dossiers et les documents. Ctrl+A ou Ctrl+I et un nom : un nouveau document, nom.ff. Un nom qui se termine par deux-points crée un dossier. i renomme, et Ctrl+D met un fichier à la corbeille. Droite ouvre un document : une ligne par paragraphe, montrée dans son style.
wordprocessor-tutorial-2 = i modifie un paragraphe comme du texte simple, et Entrée le garde. Ctrl+A écrit un nouveau paragraphe après celui où vous êtes, Ctrl+I un avant, et Ctrl+D le supprime. Pour mettre du texte en forme, sélectionnez-le en mode Insertion avec Maj et les flèches, puis Ctrl+: liste ce que vous pouvez en faire : gras, italique, souligner, surligner, rouge, bleu ou vert, enlever la mise en forme, et un lien quand le texte est une adresse web ou e-mail. C'est fait tout de suite, et le paragraphe le montre quand vous quittez le mode Insertion. Sans sélection, Ctrl+: liste les images du dossier du document, pour en insérer une après le paragraphe.
wordprocessor-tutorial-3 = La liste des commandes, ouverte avec :, donne un style au paragraphe où vous êtes : un titre, des titres de section, du petit texte, une citation, et son alignement. Liste à puces et liste numérotée lui donnent des éléments, qui sont ses enfants : Droite y va, et Ctrl+A ajoute le suivant. Une image a des tailles, de petite à aussi large que le texte. Nouvelle page avant ceci commence une nouvelle page. Ctrl+Z annule chacune de ces actions.
wordprocessor-tutorial-4 = Appuyez sur m pour afficher le méta d'un document, sa première ligne. Il contient les réglages de tout le document. Le format de page, comme A4 ou Letter, l'orientation, la police et la police des titres sont des groupes de boutons radio : Droite entre dans l'un d'eux, et Entrée choisit. Les polices sont celles de cet ordinateur. La marge, la taille de police et l'interligne sont des lignes que vous modifiez avec i, sous la forme d'un nom, deux-points et une valeur, les noms en anglais, comme margin. Une police qui n'est pas installée est remplacée par une police aux mêmes largeurs, et le méta le dit.
wordprocessor-tutorial-5 = d montre la page telle qu'elle sera imprimée, sur le paragraphe où vous êtes. Haut et Bas, ou Page précédente et Page suivante, tournent les pages. Échap revient à la liste, sur le premier paragraphe de cette page. Enregistrer en PDF et enregistrer en HTML écrivent le document à côté de lui. Les fichiers Word, OpenOffice et PDF s'ouvrent aussi, en lecture seule, et enregistrer en .ff écrit une copie que vous pouvez modifier, ses images dans un dossier à côté. Un tableau s'y trouve ligne par ligne, avec ses cellules côte à côte : droite entre dans une ligne, où chaque cellule a sa propre ligne. Ce qui est en haut et en bas de chaque page est aussi une ligne, avant le texte.
