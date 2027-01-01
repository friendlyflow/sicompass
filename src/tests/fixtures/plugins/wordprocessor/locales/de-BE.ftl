# Texte der Textverarbeitung, Deutsch.
# Keine Gedankenstriche und keine Semikolons (ein Test achtet darauf).

wordprocessor-display-name = Textverarbeitung
wordprocessor-description = Eine Textverarbeitung: gehen Sie durch Ihre Ordner zu einem .ff-Dokument und schreiben Sie es als Absätze, mit Formatvorlagen, Listen, Bildern und einer Seite auf d. Speichert als PDF und HTML. Öffnet Word-, OpenOffice- und PDF-Dateien schreibgeschützt.
wordprocessor-setting-path = Pfad der Textverarbeitung

wordprocessor-meta = Meta
# What is at the top and at the bottom of the pages.
wordprocessor-page-header = Kopfzeile
wordprocessor-page-footer = Fußzeile
wordprocessor-first-page-header = Kopfzeile der ersten Seite
wordprocessor-first-page-footer = Fußzeile der ersten Seite
wordprocessor-sha256 = sha256: { $hash }

wordprocessor-setting-size = Seitenformat
wordprocessor-setting-orientation = Ausrichtung
wordprocessor-orientation-portrait = Hochformat
wordprocessor-orientation-landscape = Querformat
wordprocessor-setting-font = Schrift
wordprocessor-setting-heading-font = Schrift der Überschriften
wordprocessor-font-same = dieselbe wie der Text
wordprocessor-font-stand-in = { $font } ist nicht installiert, { $stand-in } steht dafür ein

wordprocessor-folder-missing = der Ordner { $path } kann nicht gelesen werden: { $err }
wordprocessor-error-open = { $file } konnte nicht geöffnet werden: { $err }
wordprocessor-error-save = { $file } konnte nicht gespeichert werden: { $err }
wordprocessor-error-export = { $file } konnte nicht geschrieben werden: { $err }
wordprocessor-error-create = { $file } konnte nicht angelegt werden: { $err }
wordprocessor-error-rename = { $old } konnte nicht in { $new } umbenannt werden: { $err }
wordprocessor-error-trash = { $file } konnte nicht gelöscht werden: { $err }
wordprocessor-error-undo = konnte nicht rückgängig gemacht werden: { $err }
wordprocessor-error-add-here = in { $path } kann nichts hinzugefügt werden: { $err }
wordprocessor-error-change-here = { $file } kann nicht geändert werden: { $err }
wordprocessor-error-read-only = { $file } ist schreibgeschützt, nutzen Sie den Befehl als .ff speichern, um eine Kopie zu bearbeiten
wordprocessor-error-not-office = als .ff speichern ist für eine PDF-, Word- oder OpenOffice-Datei
wordprocessor-error-exists = { $file } gibt es schon, nichts wurde geschrieben
wordprocessor-error-pdf-empty = in dieser PDF gibt es nichts zu zeigen
wordprocessor-error-pdf-password = sie verlangt ein Passwort
wordprocessor-pdf-page-picture = Seite { $page } als Bild
wordprocessor-pdf-page-unread = Seite { $page } konnte nicht vollständig gelesen werden
wordprocessor-error-no-document = gehen Sie zuerst auf ein Dokument
wordprocessor-error-no-paragraph = gehen Sie zuerst auf einen Absatz
wordprocessor-error-not-picture = dieser Absatz ist kein Bild
wordprocessor-error-picture-style = ein Bild hat eine Größe, keine Formatvorlage
wordprocessor-error-picture-list = ein Bild kann keine Liste enthalten
wordprocessor-error-no-text = diese Zeile hat keinen eigenen Text, gehen Sie mit Rechts hinein
wordprocessor-error-setting = schreiben Sie eine Einstellung als einen Namen, einen Doppelpunkt und einen Wert, wie margin: 20mm
wordprocessor-error-value = { $value } ist kein Wert für { $key }

wordprocessor-say-done = { $what }
wordprocessor-say-saved-as = gespeichert als { $file }
wordprocessor-say-no-document = gehen Sie zuerst auf ein Dokument
wordprocessor-say-bullets = eine Aufzählung, drücken Sie i, um den ersten Punkt zu schreiben
wordprocessor-say-numbers = eine nummerierte Liste, drücken Sie i, um den ersten Punkt zu schreiben
wordprocessor-say-page-break-on = hier beginnt eine neue Seite
wordprocessor-say-page-break-off = hier beginnt keine neue Seite mehr

wordprocessor-page-title = { $file }, die Seite, auf und ab blättern, Escape geht zurück
wordprocessor-page-of = Seite { $page } von { $pages }
wordprocessor-page-not-drawn = Seite { $page } ist weit von der geöffneten Seite entfernt. Drücken Sie Escape und dann d, um sie zu sehen
wordprocessor-needs-newer-app = Die Seite braucht ein neueres sicompass. Aktualisieren Sie es, um sie zu sehen.

wordprocessor-cmd-style-normal = normaler Text
wordprocessor-cmd-style-title = Titel
wordprocessor-cmd-style-heading1 = Überschrift 1
wordprocessor-cmd-style-heading2 = Überschrift 2
wordprocessor-cmd-style-heading3 = Überschrift 3
wordprocessor-cmd-style-small = kleiner Text
wordprocessor-cmd-style-quote = Zitat
wordprocessor-cmd-align-left = linksbündig
wordprocessor-cmd-align-center = zentriert
wordprocessor-cmd-align-right = rechtsbündig
wordprocessor-cmd-bullets = Aufzählung
wordprocessor-cmd-numbers = nummerierte Liste
wordprocessor-cmd-picture-small = kleines Bild
wordprocessor-cmd-picture-medium = mittleres Bild
wordprocessor-cmd-picture-large = großes Bild
wordprocessor-cmd-picture-full = Bild so breit wie der Text
wordprocessor-cmd-pagebreak = neue Seite davor
wordprocessor-cmd-save-pdf = als PDF speichern
wordprocessor-cmd-save-html = als HTML speichern
wordprocessor-cmd-save-ff = als .ff speichern

wordprocessor-action-bold = fett
wordprocessor-action-italic = kursiv
wordprocessor-action-underline = unterstreichen
wordprocessor-action-highlight = hervorheben
wordprocessor-action-red = rot
wordprocessor-action-blue = blau
wordprocessor-action-green = grün
wordprocessor-action-link = Link zu { $address }
wordprocessor-action-plain = Formatierung entfernen
wordprocessor-action-picture = Bild: { $file }

wordprocessor-op-insert = einfügen
wordprocessor-op-delete = löschen
wordprocessor-op-trash = { $file } löschen
wordprocessor-op-settings = die Einstellungen ändern
wordprocessor-op-style = die Formatvorlage ändern
wordprocessor-op-align = die Ausrichtung ändern
wordprocessor-op-list = eine Liste machen
wordprocessor-op-picture-size = die Bildgröße ändern
wordprocessor-op-page-break = neue Seite
wordprocessor-op-format = Text formatieren

wordprocessor-tutorial = Textverarbeitung, aus dem Store: sie geht durch Ihre Ordner wie die Tabelle, ab der Einstellung Pfad der Textverarbeitung (anfangs Ihr persönlicher Ordner), und listet nur Ordner und Dokumente. Strg+A oder Strg+I und ein Name: ein neues Dokument, name.ff. Ein Name, der mit einem Doppelpunkt endet, legt einen Ordner an. i benennt um, und Strg+D legt eine Datei in den Papierkorb. Rechts öffnet ein Dokument: eine Zeile für jeden Absatz, in seiner Formatvorlage gezeigt.
wordprocessor-tutorial-2 = i bearbeitet einen Absatz als einfachen Text, und Enter behält ihn. Strg+A schreibt einen neuen Absatz nach dem, auf dem Sie stehen, Strg+I einen davor, und Strg+D löscht ihn. Um Text zu formatieren, markieren Sie ihn im Einfügemodus mit Umschalt und den Pfeiltasten, dann listet Strg+: auf, was Sie damit tun können: fett, kursiv, unterstreichen, hervorheben, rot, blau oder grün, Formatierung entfernen, und einen Link, wenn der Text eine Web- oder E-Mail-Adresse ist. Es geschieht sofort, und der Absatz zeigt es, wenn Sie den Einfügemodus verlassen. Ohne Markierung listet Strg+: die Bilder im Ordner des Dokuments, um eines nach dem Absatz einzufügen.
wordprocessor-tutorial-3 = Die Befehlsliste, mit : geöffnet, gibt dem Absatz, auf dem Sie stehen, eine Formatvorlage: einen Titel, Überschriften, kleinen Text, ein Zitat, und seine Ausrichtung. Aufzählung und nummerierte Liste geben ihm Punkte, die seine Kinder sind: Rechts geht zu ihnen, und Strg+A fügt den nächsten hinzu. Ein Bild hat Größen, von klein bis so breit wie der Text. Neue Seite davor beginnt eine neue Seite. Strg+Z macht jedes davon rückgängig.
wordprocessor-tutorial-4 = Drücken Sie m, um das Meta eines Dokuments zu zeigen, seine erste Zeile. Es enthält die Einstellungen des ganzen Dokuments. Das Seitenformat, wie A4 oder Letter, die Ausrichtung, die Schrift und die Schrift der Überschriften sind Optionsgruppen: Rechts geht hinein, und Enter wählt. Die Schriften sind die auf diesem Computer. Der Rand, die Schriftgröße und der Zeilenabstand sind Zeilen, die Sie mit i bearbeiten, als einen Namen, einen Doppelpunkt und einen Wert, die Namen auf Englisch, wie margin. Eine Schrift, die nicht installiert ist, wird durch eine mit denselben Breiten ersetzt, und das Meta sagt es.
wordprocessor-tutorial-5 = d zeigt die Seite, wie sie gedruckt wird, auf dem Absatz, auf dem Sie stehen. Auf und Ab, oder Bild auf und Bild ab, blättern um. Escape geht zurück zur Liste, auf den ersten Absatz dieser Seite. Als PDF speichern und als HTML speichern schreiben das Dokument daneben. Word-, OpenOffice- und PDF-Dateien öffnen sich auch, schreibgeschützt, und als .ff speichern schreibt eine Kopie, die Sie bearbeiten können, ihre Bilder in einem Ordner daneben. Eine Tabelle steht dort Zeile für Zeile, mit den Zellen nebeneinander: Rechts geht in eine Zeile, in der jede Zelle eine eigene Zeile ist. Was oben und unten auf jeder Seite steht, ist auch eine Zeile, vor dem Text.
