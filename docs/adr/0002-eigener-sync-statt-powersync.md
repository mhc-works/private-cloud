# Eigener Sync nach einem Grundmodell statt PowerSync

Alle Clients synchronisieren nach einem Grundmodell, das der Core selbst umsetzt:

- Jede Änderung landet im Änderungslog in Postgres, pro User und mit fortlaufender Nummer.
- Der Server schickt nur einen inhaltslosen Weckruf: SSE an offene Clients, UnifiedPush über selbst gehostetes ntfy an Android im Hintergrund.
- Der Client holt die Änderungen mit `since=<seq>` selbst ab.
- Offline-Änderungen liegen in einer Warteschlange und tragen die Revision, auf der sie gemacht wurden. Der Core schreibt nur, wenn diese Revision noch aktuell ist.
- Änderungen an verschiedenen Feldern, Listeneinträgen oder Textstellen führt der Core selbst zusammen. Alles andere wird ein Conflict, den der User in der Superapp auflöst. Eine stille Regel nach dem Muster „der Letzte gewinnt“ gibt es nicht.

Kontakte und Kalender laufen über denselben Weg. Auf Android meldet sich die Superapp als System-Sync-Adapter an, DAVx5 ist nicht nötig. Einen CalDAV/CardDAV-Zugang gibt es erst langfristig, für Export und Desktop-Programme.

## Considered Options

- **PowerSync** (Apache-2.0 seit 2026-11-03, Postgres-Speicher GA, Kotlin-SDK) wurde verworfen:
  - Die Conflict-Logik müssten wir trotzdem selbst schreiben.
  - Es käme ein zusätzlicher Node-Dienst mit 0,5–1 GB RAM auf den Pi.
  - Der Dienst liest als privilegierter Mittler mit `BYPASSRLS` alle Zeilen aller User, und die Zugriffsregeln stünden doppelt in RLS und in seinen Sync Rules.
  - Er bleibt Plan B, falls der Eigenbau ausufert.
- **DAVx5 mit WebDAV-Push** wurde verworfen, weil bei DAVx5 im Conflict immer der Server gewinnt. Die lokale Änderung wird verworfen, ohne den User zu fragen.

## Consequences

- Der Sync ist der größte Eigenbau, geschätzt 2–4 Wochen für einen Grundstand, und das höchste Risiko. Er wird deshalb als erstes Stück Core in einem eigenen Durchstich mit Tests für Offline- und Conflict-Fälle gebaut.

## Nachtrag (ADR 0014, 0016)

- Der Sync arbeitet auf dem Item-Umschlag des Core (ADR 0016).
- Er entsteht in Stufen: zuerst Felder, Listeneinträge und Conflicts mit beiden Fassungen. Das Zusammenführen in Textstellen kommt später; bis dahin ist gleichzeitiges Ändern desselben Textes ein Conflict.
- Encrypted Items führt der Core nie zusammen; jede gleichzeitige Änderung ist ein Conflict (ADR 0014).

## Nachtrag (Grilling zum Sync-Durchstich)

- **PowerSync ist kein Plan B mehr.** Es würde nur das Verteilen der Änderungen und die lokale Kopie ersetzen; Schreiben, Zusammenführen und Conflicts blieben Eigenbau. Den Sync-Mechanismus wollen wir selbst kontrollieren.
- **Der Rückfall ist ein einfacheres Modell:** Der Core führt nichts zusammen, jede gleichzeitige Änderung an einem Item ist ein Conflict mit beiden Fassungen. So verhalten sich Encrypted Items ohnehin (ADR 0014).
- **Der Sync wird direkt im Core und in der Android App gebaut,** nicht als Wegwerf-Prototyp. Nach den ersten Tickets steht das Urteil, ob das Zusammenführen von Feldern und Einträgen trägt. Maßstab: Die Szenarien (zwei Geräte offline, Zusammenführen, Conflict mit beiden Fassungen, Löschen gegen Bearbeiten) sind als automatische Tests grün, und ein Fuzz-Test über den Merge findet keine verlorene Änderung.
- **Volatile Fields:** Ein Module kann ein Feld zum Volatile Field erklären (z. B. das Häkchen eines Eintrags der Shopping List). Dort gewinnt der letzte Stand, ohne Conflict. Das ist die einzige Ausnahme von „keine stille Regel nach dem Muster ‚der Letzte gewinnt‘“.
- **Weckruf in Stufen:** zuerst Abholen beim Öffnen und auf Wunsch, dann SSE bei offener App, ntfy für den Hintergrund danach.
- **Vorbilder:** Vor dem Bau werden offene Sync-Protokolle gelesen (z. B. CouchDB-Replikation, WatermelonDB, Joplin).
