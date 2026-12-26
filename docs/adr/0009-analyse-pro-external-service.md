# Jeder External Service wird einzeln analysiert, kein Schema F

Für bestehende Anwendungen (Immich, Dawarich, Calibre, Home Assistant, Musik, Podcasts, Dateien) gibt es kein einheitliches Integrationsmuster. Jede bekommt eine eigene Analyse: Wie komplex ist sie, was sind ihre Kernfunktionen, was davon brauchen wir? Daraus folgt jedes Mal neu, ob sie ein eigenes Module wird oder ein Connector bleibt und wie ihre Daten angebunden werden.

- **Bevorzugt in unsere Postgres:** Zuerst wird geprüft, ob die Datenbank der Anwendung in unsere Postgres geholt werden kann, sodass Links, Tags, Suche und Timeline direkt darauf aufbauen. Ändert sich die ursprüngliche Anwendung, analysieren wir die Änderungen, bevor wir nachziehen.
- **SSO:** Der Core ist der Identity Provider für alle angebundenen Anwendungen. Zugangsschlüssel für Connectors legt der Core selbst an und hält sie im Vault; der User bemerkt davon nichts.
- **Home Assistant** bleibt separat; die Superapp bindet nur seine Dashboards ein.
- **Calibre** wird als eigenes Module (Library) mit Book, OPDS und Lesefortschritt nachgebaut.
- **Dawarich** startet als Connector; ein eigenes Orte-Module bleibt Option.
- **Timeline** ist ein Core Service, den jedes Module über sein Manifest befüllt.
- Begonnen wird mit den einfachen Fällen: Dateien und Bücher.

## Considered Options

- **Alles als Connector mit Verweisen und schmalem Cache (ADR 0007):** Einfach und einheitlich, aber Links und Suche hängen dann an fremden APIs.
- **Feste Regel „Module, wenn der Wert im Datenmodell liegt; Connector, wenn er in Verarbeitung, Clients oder Streaming liegt“:** Verworfen als Schema F; sie bleibt eine Frage innerhalb jeder Analyse.

## Consequences

- Für jeden External Service gibt es ein eigenes Analyse-Ticket.
- Wo eine fremde Datenbank in unserer Postgres liegt, ist ihr Schema eine Abhängigkeit, die bei jedem Update geprüft werden muss.

## Nachtrag (ADR 0013)

- Dateien sind kein External Service: Sie werden das eigene Module Drive.

## Nachtrag (ADR 0015)

- SSO heißt: Die Superapp ist das Portal. Kein External Service ist ohne Session des Core erreichbar, und der Core meldet den User dort selbst an. Einen OIDC-Provider braucht es dafür nicht.
- Zugangsschlüssel für Connectors legt der Core beim Einschalten des Connectors an, zusammen mit dem Konto im External Service.
- Die Analysen zu Immich, Dawarich, Home Assistant, Musik und Podcasts sind geparkt, bis der Core steht.
- Den Standort soll langfristig die Superapp erfassen und an Dawarich und Home Assistant weitergeben; Erkennung und Energiesparen von Dawarich werden dafür voraussichtlich nachgebaut.
