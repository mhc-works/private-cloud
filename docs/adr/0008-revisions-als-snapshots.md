# Revisions als vollständige Snapshots wie in Git

Jede Änderung an einem Item oder an Common Data erzeugt eine **Revision**: den vollständigen Stand des Items mit Verweis auf seine Vorgänger, bei einem Zusammenführen auf zwei. Sync und Historie nutzen dieselbe Kette; der Drei-Wege-Merge aus ADR 0003 findet den gemeinsamen Vorgänger direkt in ihr. Flüchtige Zustände (Lesestatus, Häkchen in Checklists) erzeugen keine Revision.

- **Attachments** (Bilder, Dateien) liegen separat und nur einmal; Revisions verweisen auf sie. Sonst kopierte jede Tippänderung das Foto.
- **Kein Zusammenstückeln:** Gespeichert wird der ganze Stand des Items, kein Diff und keine geteilten Textteile. Postgres komprimiert große Zeilen selbst; Items sind klein.
- **Aufbewahrung:** Revisions werden zunächst unbegrenzt aufbewahrt. Jeder User stellt pro Module ein, ob und nach welcher Zeit alte Revisions entfernt werden, und wie lange gelöschte Items im **Trash** liegen (Standard 30 Tage). Danach sind Item, Revisions, nicht mehr verwiesene Attachments und die eigene Änderungshistorie endgültig weg.
- **Common Data:** Revisions ohne Autor. Seine eigenen Änderungen an Common Data sieht jeder User in seinem Vault, sonst niemand.
- Beim Entfernen alter Revisions bleibt jede Revision erhalten, die ein offener Conflict oder ein noch nicht synchronisiertes Gerät braucht.

## Considered Options

- **Diff-Ketten:** Sparsamer, aber ein fehlendes Glied zerstört alle späteren Stände, und alte Stände müssen erst zurückgerechnet werden.
- **Inhaltsadressierte Teile wie Git-Objekte:** Spart bei langen Texten Platz, ist aber komplizierter als nötig. Würden gleiche Teile über User hinweg geteilt, verriete schon der gleiche Hash gemeinsamen Inhalt.
- **Getrennte Mechanismen für Sync und Historie:** Doppelte Arbeit für dieselben Daten.

## Nachtrag (ADR 0013)

- Revisions von Common Data tragen einen Autor mit Namen, außer er wählt beim Anlegen oder Ändern anonym. Wer Common Data nutzt, bleibt verborgen.
- Diffs zwischen zwei beliebigen Revisions werden aus den Snapshots berechnet, nie gespeichert.

## Nachtrag (ADR 0002, Volatile Fields)

- Häkchen und andere Volatile Fields sind Felder im Inhalt und erzeugen Revisions wie jede Änderung; ein zweiter Sync-Weg neben den Revisions entfällt.
- Aufeinanderfolgende Revisions, die nur Volatile Fields ändern, werden zusammengefasst, damit die Historie lesbar bleibt.
