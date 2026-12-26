# LLM Gateway als einziger Weg zu einem Remote-LLM

Jeder LLM-Aufruf, lokal wie remote, läuft über das **LLM Gateway**, einen Core Service. Nur das Gateway hält den Schlüssel eines Remote-Anbieters; Modules haben keinen eigenen. Ausgenommen sind Modelle auf dem Gerät des Users, deren Daten das Gerät nicht verlassen.

- **Data Class durch Erklärung, nicht durch Raten:** Ein Aufruf nennt seinen Approved Outflow. Ohne Outflow darf er nur Common Data enthalten.
- **Anonymisierung pro Outflow im Core:** Zu jedem Outflow, der Vault an ein Remote-LLM schickt, gehört eine im Core registrierte Funktion, die den Anonymized Call baut; gemeinsame Bausteine sind z. B. Metadaten entfernen und Pseudonymisieren. Das Module anonymisiert nicht selbst.
- **Lokal ist frei:** Lokale Modelle brauchen keinen Outflow, laufen aber über das Gateway, damit Routing und Budget an einer Stelle liegen.
- **Freigabe pro Outflow:** Der User gibt einen Outflow einmal frei und widerruft ihn jederzeit, mit sofortiger Wirkung auch für wartende Jobs. Löst er einen Aufruf selbst aus (z. B. Essensfoto), ist die Aktion die Zustimmung.
- **Kein stiller Rückfall:** Fällt der Remote-Anbieter aus, ist das Budget erschöpft oder der Outflow widerrufen, fällt das Gateway nur auf ein lokales Modell zurück, wenn das Manifest eines erklärt; sonst schlägt der Aufruf sichtbar fehl. Von lokal auf remote wird nie automatisch gewechselt.
- **Protokoll ist Vault:** Was hinausging, sieht nur der User. Der Admin sieht Zähler pro User und Outflow, setzt ein globales Budget und optional Limits pro User.

## Considered Options

- **Gateway erkennt die Data Class am Inhalt:** Verworfen, Raten ist eine Fehlerquelle.
- **Module anonymisiert selbst, Gateway prüft nur die Form:** Verworfen, weil jedes Module die Regel neu und anders umsetzen würde, sobald fremde Modules kommen (ADR 0007).
- **Generische Anonymisierung im Gateway für alles:** Verworfen als einzige Lösung; was anonym heißt, hängt vom Zweck ab. Bleibt als Baustein.

## Consequences

- Ein Module ohne Vault-Outflow kann Vault nur durch einen Fehler hinausschicken, den das Gateway nicht erkennt; bei eigenem Code akzeptiertes Restrisiko, bei fremdem Code Aufgabe der Sandbox.
- Jeder neue Remote-Anwendungsfall braucht einen Outflow mit Anonymisierungsfunktion im Core.
