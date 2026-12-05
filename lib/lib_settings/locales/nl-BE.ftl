# Settings provider strings — Belgian Dutch (Flemish).

settings-radio-color-scheme = kleurenschema
settings-radio-language = taal

# Color-scheme options
settings-colorScheme-option-dark = donker
settings-colorScheme-option-light = licht

# Language options — shown in their native form (same across all locale files).
settings-language-option-en-US = English
settings-language-option-nl-BE = Nederlands (België)
settings-language-option-fr-BE = Français (Belgique)
settings-language-option-de-BE = Deutsch (Belgien)

# Section display names. "sicompass" is the product name and stays in all
# locales.
settings-section-sicompass = sicompass
settings-section-file-browser = bestandsverkenner
settings-section-web-browser = webbrowser
settings-section-email-client = e-mailclient
settings-section-chat-client = chatclient
settings-section-terminal = terminal
settings-section-text-editor = tekstverwerker
settings-section-tutorial = handleiding

# Setting labels
settings-label-version = versie
settings-label-version-app = versie (app)
settings-label-version-sdk = versie (SDK)
settings-checkbox-maximized = gemaximaliseerd
settings-checkbox-shoulder-surfing-protection = schermbescherming (blanco scherm)
settings-checkbox-reduce-motion = beweging beperken (animaties staan stil)
settings-checkbox-screen-reader = schermlezer
settings-screen-reader-failed = Kon de schermlezer niet starten: { $error }
settings-checkbox-auto-update-check = controleer op updates bij opstarten
settings-onboarding-body = Druk voor hulp op de Tab-toets. Druk twee keer op de pijl naar links voor de hoofdlijst met programma's.
settings-radio-font-scale = tekstgrootte
settings-radio-sort-order = sorteervolgorde

# Sort-order options
settings-sortOrder-option-alphanumerically = alfanumeriek
settings-sortOrder-option-chronologically = chronologisch
settings-textEditorLineNumbers-option-none = geen
settings-textEditorLineNumbers-option-absolute = absoluut
settings-textEditorLineNumbers-option-relative = relatief

# Foutmeldingen
settings-error-malformed-undo-payload = instellingen: ongeldige undo-payload
settings-error-malformed-redo-payload = instellingen: ongeldige redo-payload

# Updates klaar om te installeren (de melding bovenaan en Ctrl+U)
updates-ready = Updates klaar: { $list } (Ctrl+U om te installeren)
updates-app = sicompass { $version }
updates-programs = { $count ->
    [one] 1 programma
   *[other] { $count } programma's
}
updates-need-approval = { $count ->
    [one] 1 programma-update vraagt meer toegang: keur hem goed in de store
   *[other] { $count } programma-updates vragen meer toegang: keur ze goed in de store
}
updates-nix = sicompass { $version } is uit: werk je flake-pin bij en bouw opnieuw
updates-need-newer-app = { $count ->
    [one] 1 programma-update vraagt sicompass { $version }
   *[other] { $count } programma-updates vragen sicompass { $version }
}
updates-installing = { $count ->
    [one] 1 programma-update wordt geïnstalleerd…
   *[other] { $count } programma-updates worden geïnstalleerd…
}
updates-installed = { $name } is bijgewerkt naar { $version }.
updates-failed = Kon { $name } niet bijwerken: { $error }
updates-none = Geen updates om te installeren.
updates-release-page-opened = De releasepagina is geopend in de browser.
updates-apply-failed = Kon de update niet installeren: { $error }
