# Item-Umschlag: Sync, Revision, Share und Trash einmal im Core

Der Core speichert alle Items aller Modules in einem generischen Umschlag: ID, Module, Typ, Owner, Verweis auf die Vorgänger-Revision, Kodierung und Inhalt. Sync, Revisions, Share, Trash und Conflicts werden darauf genau einmal gebaut, nicht pro Module. Den Inhalt behandelt der generische Core als undurchsichtig (ADR 0014).

Ein Module liefert:

- das Schema seines Inhalts,
- die Regeln, nach denen Felder und Listeneinträge zusammengeführt werden,
- und, wo es Abfragen braucht, eigene Tabellen, die aus den Items abgeleitet sind (z. B. Foods auf Shopping Lists, Volltext).

Abgeleitete Tabellen sind ein Zusatz und lassen sich jederzeit aus den Items neu aufbauen. Ein Item mit einer Kodierung, die der Server nicht lesen kann, fehlt dort; Sync, Revisions und Trash laufen für es trotzdem.

## Considered Options

- **Eigene Tabellen pro Module als Wahrheit:** Verworfen. Sync, Historie, Share und Trash müssten pro Module neu angeschlossen werden, und Encrypted Items passten nicht in typisierte Spalten.
- **Reiner Dokumentenspeicher ohne abgeleitete Tabellen:** Verworfen. Abfragen über Items hinweg („welche Foods stehen auf Listen“) wären langsam und umständlich.

## Consequences

- Der Sync-Durchstich prüft genau dieses Modell, mit einem Test, der ein Item unbekannter Kodierung durch Sync, Trash und Revisions schickt.
- Abgeleitete Tabellen laufen dem Umschlag nach; Abfragen können kurz veraltet sein.
- Common Data (z. B. Foods, Books) braucht eine eigene Antwort, ob es denselben Umschlag nutzt. Das klärt der Durchstich.
