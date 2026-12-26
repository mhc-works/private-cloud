# Label `security-review`

Ein Ticket mit dem Label `security-review` wird erst gemergt, nachdem `/security-review` auf dem Branch gelaufen ist und seine Befunde behoben oder im PR begründet abgelehnt sind. Das gilt unabhängig vom Model-Label.

## Wann das Label gesetzt wird

Ein Ticket bekommt das Label, wenn es einen dieser Bereiche anfasst:

- Anmeldung, Passkeys, Sessions, App Passwords.
- Rechte: Row-Level-Security, Owner, Shares, Module Permissions, Rolle Admin.
- Die öffentliche Seite: nginx, Begrenzung von Anfragen, das Portal vor den External Services und seine Ausnahmen.
- Datenflüsse aus dem Haus: Approved Outflows, LLM Gateway, Anonymized Calls.
- Encrypted Items und alles mit Schlüsseln oder Kennwörtern.
- Geheimnisse und Zugangsschlüssel, auch die der Connectors.
- Verarbeitung fremder Eingaben: Datei-Uploads, Importer, eingebettete Inhalte.
- Logs und Admin-Oberfläche, soweit sie Inhalte von Usern zeigen könnten.

Im Zweifel wird das Label gesetzt.

## Wer es setzt

- **Grilling:** Berührt eine Entscheidung einen der Bereiche, steht das im Ergebnis-Kommentar, und Tickets, die daraus entstehen, bekommen das Label.
- **`/to-spec`:** Die Spec nennt pro Ticket, ob es `security-review` braucht.
- **`/to-tickets`:** Das Label wird beim Veröffentlichen gesetzt, zusammen mit dem Model-Label (`docs/agents/model-labels.md`).
- **Wer ein Ticket umsetzt** und dabei merkt, dass es einen der Bereiche anfasst, setzt das Label nach.

## Mit welchem Model geprüft wird

- **Mindestens Opus, und nie schwächer als das Model, das den Code geschrieben hat.** Ein schwächeres Model übersieht eher dieselben Fehler.
- **Fable, wenn ein Fehler eine Hintertür wäre:** Anmeldung, Passkeys, Sessions, Zurücksetzen von Zugängen, Row-Level-Security, Shares und Encrypted Items.
- **In einer frischen Session.** Die Prüfung liest den Branch ohne den Kontext der Umsetzung, damit sie deren Annahmen nicht übernimmt.
- **Lehnt Fable eine Prüfung ab,** läuft sie mit Opus, und der PR vermerkt das.

## Was beim Umsetzen gilt

- `/security-review` läuft vor dem Merge auf dem fertigen Branch.
- Der PR nennt das Ergebnis: keine Befunde, oder welche Befunde wie behandelt wurden.
- Tickets mit `ready-for-human` tragen das Label ebenfalls, wenn sie einen der Bereiche anfassen; die Prüfung macht dann der Mensch anhand der Kriterien des Tickets.
