# Text-editor provider strings — Belgian Dutch (Flemish).

texteditor-display-name = tekstverwerker

# Foutmeldingen
texteditor-error-undo-delete-line-write-failed = undo verwijder regel: bestand schrijven mislukt
texteditor-error-undo-insert-line-write-failed = undo invoeg regel: bestand schrijven mislukt
texteditor-error-redo-delete-line-write-failed = redo verwijder regel: bestand schrijven mislukt
texteditor-error-redo-insert-line-write-failed = redo invoeg regel: bestand schrijven mislukt
texteditor-error-redo-delete-trash-failed = redo verwijderen: prullenbak mislukt: { $err }
texteditor-error-create-file = kon { $name } niet aanmaken: { $err }
texteditor-error-create-directory = kon map { $name } niet aanmaken: { $err }
texteditor-error-delete = kon { $name } niet verwijderen: { $err }
texteditor-error-rename = kon { $old } niet hernoemen naar { $new }: { $err }
texteditor-error-save = kon { $name } niet opslaan: { $err }
texteditor-error-add-here = kan niets toevoegen aan { $path }: { $err }
texteditor-error-change-here = kan { $path } niet wijzigen: { $err }
texteditor-error-reason-permission-denied = geen toestemming
texteditor-error-reason-exists = er is er al een met die naam
texteditor-error-reason-unreadable = het bestand kan niet gelezen worden
texteditor-error-reason-line-gone = die regel staat niet meer in het bestand

# A .ff file: a tree of nodes, each hashed over its children and its text.
# Every level of a .ff file opens with this row. Inside it: the hash of the
# node whose children the level shows.
texteditor-ff-header = kop
texteditor-ff-sha256 = sha256: { $hash }
texteditor-ff-invalid = (geen geldig .ff-bestand: { $err })
texteditor-ff-reason-truncated = het stopt midden in een knoop
texteditor-ff-reason-trailing = er staan bytes na de wortelknoop
texteditor-ff-reason-utf8 = de tekst van een knoop is geen UTF-8
texteditor-ff-reason-too-deep = de knopen zijn meer dan 256 niveaus diep genest
texteditor-ff-reason-no-node = die knoop is er niet meer
texteditor-error-ff-hash = { $name } is buiten sicompass gewijzigd of beschadigd, de hashes kloppen niet. Opslaan schrijft nieuwe.
texteditor-ff-reason-too-large = een knoop bevat meer dan 4 GiB
texteditor-error-undo-ff-write-failed = ongedaan maken: kon het .ff-bestand niet schrijven
texteditor-error-redo-ff-write-failed = opnieuw: kon het .ff-bestand niet schrijven

texteditor-description = Bewerk elk tekstbestand als een lijst van zijn regels, met inspringing en secties als niveaus, en elke wijziging ongedaan te maken.
texteditor-setting-path = pad van de teksteditor
texteditor-radio-line-numbers = regelnummers

texteditor-tutorial = Tekstverwerker, uit de store: druk op Rechts op een bestand om de inhoud als een boom te openen en de regels ter plaatse te bewerken. In een map: Ctrl+A of Ctrl+I en een naam maakt een bestand, en een naam die op een dubbelpunt eindigt maakt een map. Elke wijziging staat op de undo-tijdlijn.
texteditor-tutorial-2 = Visuele modus, voor regels en voor bestanden: druk op v en elke rij krijgt een selectievakje. Enter vinkt een rij aan, Shift+Omhoog en Shift+Omlaag vinken aan terwijl je beweegt, Ctrl+A vinkt alles aan, en f zoekt. Ook in het zoeken vinkt Ctrl+A de rijen aan die het toont. Daarna bewerkt i of a alle aangevinkte rijen tegelijk, vanaf hun begin of vanaf hun einde. Typ na i twee schuine strepen om van elke aangevinkte regel een commentaar te maken. Delete, Ctrl+X en Ctrl+C werken op alle aangevinkte rijen, Ctrl+V plakt ze na de rij waar je op staat, en Ctrl+Z neemt de hele stap terug.
