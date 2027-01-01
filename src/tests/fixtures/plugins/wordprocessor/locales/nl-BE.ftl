# Teksten van de tekstverwerker, Nederlands.
# Geen gedachtestreepjes en geen puntkomma's (een test houdt dat bij).

wordprocessor-display-name = tekstverwerker
wordprocessor-description = Een tekstverwerker: loop door je mappen naar een .ff-document en schrijf het als alinea's, met stijlen, lijsten, afbeeldingen en een pagina op d. Bewaart als PDF en HTML. Opent Word-, OpenOffice- en PDF-bestanden als alleen-lezen.
wordprocessor-setting-path = pad van de tekstverwerker

wordprocessor-meta = meta
# What is at the top and at the bottom of the pages.
wordprocessor-page-header = koptekst
wordprocessor-page-footer = voettekst
wordprocessor-first-page-header = koptekst van de eerste pagina
wordprocessor-first-page-footer = voettekst van de eerste pagina
wordprocessor-sha256 = sha256: { $hash }

wordprocessor-setting-size = paginaformaat
wordprocessor-setting-orientation = richting
wordprocessor-orientation-portrait = staand
wordprocessor-orientation-landscape = liggend
wordprocessor-setting-font = lettertype
wordprocessor-setting-heading-font = lettertype van de koppen
wordprocessor-font-same = hetzelfde als de tekst
wordprocessor-font-stand-in = { $font } is niet geïnstalleerd, { $stand-in } komt in de plaats

wordprocessor-folder-missing = de map { $path } kan niet gelezen worden: { $err }
wordprocessor-error-open = { $file } kon niet geopend worden: { $err }
wordprocessor-error-save = { $file } kon niet bewaard worden: { $err }
wordprocessor-error-export = { $file } kon niet geschreven worden: { $err }
wordprocessor-error-create = { $file } kon niet gemaakt worden: { $err }
wordprocessor-error-rename = kon { $old } niet hernoemen naar { $new }: { $err }
wordprocessor-error-trash = kon { $file } niet verwijderen: { $err }
wordprocessor-error-undo = kon niet ongedaan maken: { $err }
wordprocessor-error-add-here = kan niets toevoegen aan { $path }: { $err }
wordprocessor-error-change-here = kan { $file } niet wijzigen: { $err }
wordprocessor-error-read-only = { $file } is alleen-lezen, gebruik het commando bewaar als .ff om een kopie te bewerken
wordprocessor-error-not-office = bewaar als .ff is voor een PDF-, Word- of OpenOffice-bestand
wordprocessor-error-exists = { $file } bestaat al, er is niets geschreven
wordprocessor-error-pdf-empty = er staat niets in deze PDF om te tonen
wordprocessor-error-pdf-password = het vraagt een wachtwoord
wordprocessor-pdf-page-picture = pagina { $page } als afbeelding
wordprocessor-pdf-page-unread = pagina { $page } kon niet volledig gelezen worden
wordprocessor-error-no-document = ga eerst op een document staan
wordprocessor-error-no-paragraph = ga eerst op een alinea staan
wordprocessor-error-not-picture = deze alinea is geen afbeelding
wordprocessor-error-picture-style = een afbeelding heeft een grootte, geen stijl
wordprocessor-error-picture-list = een afbeelding kan geen lijst bevatten
wordprocessor-error-no-text = deze rij heeft zelf geen tekst, ga erin met rechts
wordprocessor-error-setting = schrijf een instelling als een naam, een dubbelpunt en een waarde, zoals margin: 20mm
wordprocessor-error-value = { $value } is geen waarde voor { $key }

wordprocessor-say-done = { $what }
wordprocessor-say-saved-as = bewaard als { $file }
wordprocessor-say-no-document = ga eerst op een document staan
wordprocessor-say-bullets = een lijst met opsommingstekens, druk op i om het eerste punt te schrijven
wordprocessor-say-numbers = een genummerde lijst, druk op i om het eerste punt te schrijven
wordprocessor-say-page-break-on = hier begint een nieuwe pagina
wordprocessor-say-page-break-off = hier begint geen nieuwe pagina meer

wordprocessor-page-title = { $file }, de pagina, omhoog en omlaag bladeren, Escape gaat terug
wordprocessor-page-of = pagina { $page } van { $pages }
wordprocessor-page-not-drawn = pagina { $page } ligt ver van waar je opende. Druk op Escape en dan op d om ze te zien
wordprocessor-needs-newer-app = De pagina heeft een nieuwere sicompass nodig. Werk hem bij om ze te zien.

wordprocessor-cmd-style-normal = gewone tekst
wordprocessor-cmd-style-title = titel
wordprocessor-cmd-style-heading1 = kop 1
wordprocessor-cmd-style-heading2 = kop 2
wordprocessor-cmd-style-heading3 = kop 3
wordprocessor-cmd-style-small = kleine tekst
wordprocessor-cmd-style-quote = citaat
wordprocessor-cmd-align-left = links uitlijnen
wordprocessor-cmd-align-center = centreren
wordprocessor-cmd-align-right = rechts uitlijnen
wordprocessor-cmd-bullets = lijst met opsommingstekens
wordprocessor-cmd-numbers = genummerde lijst
wordprocessor-cmd-picture-small = kleine afbeelding
wordprocessor-cmd-picture-medium = middelgrote afbeelding
wordprocessor-cmd-picture-large = grote afbeelding
wordprocessor-cmd-picture-full = afbeelding zo breed als de tekst
wordprocessor-cmd-pagebreak = nieuwe pagina hiervoor
wordprocessor-cmd-save-pdf = bewaar als PDF
wordprocessor-cmd-save-html = bewaar als HTML
wordprocessor-cmd-save-ff = bewaar als .ff

wordprocessor-action-bold = vet
wordprocessor-action-italic = cursief
wordprocessor-action-underline = onderstrepen
wordprocessor-action-highlight = markeren
wordprocessor-action-red = rood
wordprocessor-action-blue = blauw
wordprocessor-action-green = groen
wordprocessor-action-link = koppeling naar { $address }
wordprocessor-action-plain = opmaak weghalen
wordprocessor-action-picture = afbeelding: { $file }

wordprocessor-op-insert = invoegen
wordprocessor-op-delete = verwijderen
wordprocessor-op-trash = { $file } verwijderen
wordprocessor-op-settings = de instellingen wijzigen
wordprocessor-op-style = de stijl wijzigen
wordprocessor-op-align = de uitlijning wijzigen
wordprocessor-op-list = een lijst maken
wordprocessor-op-picture-size = de grootte van de afbeelding wijzigen
wordprocessor-op-page-break = nieuwe pagina
wordprocessor-op-format = tekst opmaken

wordprocessor-tutorial = Tekstverwerker, uit de Store: hij loopt door je mappen zoals het rekenblad, vanaf de instelling pad van de tekstverwerker (eerst je thuismap), en toont alleen mappen en documenten. Ctrl+A of Ctrl+I en een naam: een nieuw document, naam.ff. Een naam die eindigt op een dubbelpunt maakt een map. i hernoemt, en Ctrl+D verplaatst een bestand naar de prullenbak. Rechts opent een document: een rij voor elke alinea, getoond in haar stijl.
wordprocessor-tutorial-2 = i bewerkt een alinea als gewone tekst, en Enter houdt ze. Ctrl+A schrijft een nieuwe alinea na de alinea waar je op staat, Ctrl+I een ervoor, en Ctrl+D verwijdert ze. Om tekst op te maken, selecteer je hem in Invoegmodus met Shift en de pijltjes, dan toont Ctrl+: wat je ermee kunt doen: vet, cursief, onderstrepen, markeren, rood, blauw of groen, opmaak weghalen, en een koppeling als de tekst een web- of e-mailadres is. Het gebeurt meteen, en de alinea toont het als je Invoegmodus verlaat. Zonder selectie toont Ctrl+: de afbeeldingen in de map van het document, om er een na de alinea in te voegen.
wordprocessor-tutorial-3 = De commandolijst, geopend met :, geeft de alinea waar je op staat een stijl: een titel, koppen, kleine tekst, een citaat, en haar uitlijning. Lijst met opsommingstekens en genummerde lijst geven haar punten, die haar kinderen zijn: Rechts gaat naar ze toe, en Ctrl+A voegt het volgende toe. Een afbeelding heeft groottes, van klein tot zo breed als de tekst. Nieuwe pagina hiervoor begint een nieuwe pagina. Ctrl+Z maakt elk hiervan ongedaan.
wordprocessor-tutorial-4 = Druk op m om de meta van een document te tonen, de eerste rij ervan. Ze bevat de instellingen van het hele document. Het paginaformaat, zoals A4 of Letter, de richting, het lettertype en het lettertype van de koppen zijn keuzerondjes: Rechts gaat erin, en Enter kiest. De lettertypes zijn die op deze computer. De marge, de lettergrootte en de regelafstand zijn rijen die je met i bewerkt, als een naam, een dubbelpunt en een waarde, de namen in het Engels, zoals margin. Een lettertype dat niet geïnstalleerd is, wordt vervangen door een met dezelfde breedtes, en de meta zegt dat.
wordprocessor-tutorial-5 = d toont de pagina zoals ze afgedrukt wordt, op de alinea waar je op staat. Omhoog en omlaag, of Page Up en Page Down, bladeren. Escape gaat terug naar de lijst, op de eerste alinea van die pagina. Bewaar als PDF en bewaar als HTML schrijven het document ernaast. Word-, OpenOffice- en PDF-bestanden openen ook, als alleen-lezen, en bewaar als .ff schrijft een kopie die je kunt bewerken, met haar afbeeldingen in een map ernaast. Een tabel staat er rij per rij, met de cellen naast elkaar: rechts gaat een rij in, waar elke cel een eigen rij is. Wat boven en onder aan elke pagina staat, is ook een rij, voor de tekst.
