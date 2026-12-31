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

## Nachtrag (Urteil über das Zusammenführen)

**Es trägt, der Rückfall ist nicht nötig.** Jede Zeile der Tabelle „Zusammenführen“ in Ticket #15 hat einen grünen Test über die HTTP-API, soweit die Reihenfolge zählt in beiden Richtungen. Der Zufallstest lässt vier Geräte dieselbe Checklist offline ändern, löschen und Conflicts auflösen und zu zufälligen Zeiten syncen. Er findet keine verlorene Änderung (1000 Items mit je 150 Schritten, in der CI 30); mit einer absichtlich falschen Regel schlägt er an. Geprüft ist das nur für Listen mit Feldern, nicht für das Zusammenführen innerhalb eines Textes. Mit Android App und Web App prüfen das Auflösen die gemeinsamen Szenarien gegen den echten Core (`vertrag/two-devices.json`).

- **Jeder Stand, den der Core bildet, ist eine eigene Revision** mit zwei Vorgängern: dem bisherigen Stand und der gesendeten Revision, die unverändert bleibt. Deshalb ist der gemeinsame Vorgänger immer der Vorgänger der gesendeten Revision, und niemand muss ihn suchen. Kann der Core ein Item nicht lesen oder wird das Ergebnis zu groß, bildet er keinen Stand, und das ganze Item wird ein Conflict. Der Core merkt sich zu jeder Revision, ob ihre Änderungen im Stand angekommen sind. Nur dann taugt sie als gemeinsamer Vorgänger; sonst ginge verloren, was sie geändert hat. Das hat der Zufallstest gezeigt.
- **Ein Conflict ist der aktuelle Stand plus die Fassungen, die er nicht zeigt.** Gespeichert sind nur diese, jede mit ihrer Stelle. Wer den gezeigten Text ändert, berührt den Conflict nicht. Ein Item oder Eintrag mit offenem Conflict lässt sich nicht löschen, ohne ihn zu entscheiden: Die Löschung wird eine weitere Fassung.
- **Eine Auflösung nennt die Fassungen, über die der User entschieden hat.** Was er nicht gesehen hat, bleibt offen. Entscheiden zwei Geräte verschieden, entsteht ein neuer Conflict.
- **Wer löscht, gibt auf, was er dabei gesehen oder selbst geändert hat.** Hat ein Gerät einen Eintrag oder ein Item mit einer fremden Änderung gesehen und gelöscht, ist diese Änderung ersetzt, wie ein Text durch einen neueren. Bringt ein drittes Gerät den Eintrag oder das Item zurück, dann mit seinem eigenen Stand; der Conflict nennt nur die Löschung. Löschen zwei Geräte dasselbe Item nach verschiedenen Änderungen an derselben Stelle, bleibt der Stand des ersten. In allen Fällen bleibt jede gesendete Revision gespeichert. Der Zufallstest rechnet genauso.
- **Grenzen:** Der Core speichert die Revisions nacheinander, auch die verschiedener User. Hat ein Item offene Conflicts von mehr als 2 MB, nimmt der Core keine weitere Fassung an, bis der User entschieden hat; die Änderung bleibt auf dem Gerät. Fehler in seltenen Folgen aus Löschen, Entscheiden und Wiederherstellen fand der Zufallstest erst nach Hunderten Durchläufen. Wer die Regeln ändert, lässt ihn deshalb einmal mit deutlich mehr Items laufen (`ITEMS`).
