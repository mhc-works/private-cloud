# Drive: Dateien als eigenes Module mit Foldern und Rechten wie SharePoint

Für Dateien gibt es keinen External Service, der zu uns passt: Nextcloud ist out of scope (ADR 0001), oCIS hat keine Datenbank, Seafile ist in C und mischt Lizenzen. Ein Dateispeicher braucht vor allem, was der Core ohnehin hat: Item, Revision, Share, Tag, Trash und Sync. Dateien werden deshalb das Module **Drive**. Jede **File** und jeder **Folder** ist ein Item der Data Class Vault. Common Data gibt es in Drive nicht; was mehrere User gemeinsam nutzen, teilen sie über einen Share.

- **Folder, beliebig tief:** Jede File und jeder Folder liegt in genau einem Folder. Das ist eine bewusste Ausnahme von ADR 0004, die nur für Drive gilt. Ein Share auf einen Folder gilt für alles darin, auch für später Hinzugefügtes. Ein Unter-Folder kann die Vererbung unterbrechen; dann gelten ab dort nur seine eigenen Rechte, und wer dadurch den Zugriff verliert, verliert auch die Schlüssel.
- **Owner:** Jedes Item hat einen oder mehrere gleichberechtigte Owner. Nur Owner löschen endgültig und ernennen oder entfernen Owner; der letzte Owner bleibt. Was in einem geteilten Folder liegt, gehört den Ownern des obersten geteilten Folders, auch wenn ein anderer es angelegt hat; der Ersteller bleibt als Autor in den Revisions. Wer eine eigene File in einen fremden Folder verschiebt, gibt sie nach einer Warnung an dessen Owner ab.
- **Stufen eines Share, Core-weit:** Lesen (mit Download), Bearbeiten, Verwalten. Verwalten erteilt und entzieht Shares bis zur eigenen Stufe und unterbricht die Vererbung, sperrt aber keinen Owner aus und löscht nicht endgültig.
- **Inhalt und Revisions:** Der Inhalt einer File ist ein Blob, der wie ein Attachment nur einmal gespeichert wird. Neuer Inhalt ist eine neue Revision (ADR 0008). Ändern zwei Geräte offline denselben Inhalt, entsteht ein Conflict; Name und Inhalt getrennt geändert werden ohne Conflict zusammengeführt.
- **Diffs statt Aktivitätsprotokoll:** Die Aktivität einer File ist eine Ansicht aus ihren Revisions und den Ereignissen zu Share und Trash. Zwischen zwei beliebigen Revisions wird ein Diff berechnet: Text zeilen- oder wortweise, Felder einzeln, PDFs über den OCR-Text, Bilder nebeneinander, sonst nur „Inhalt geändert“. Downloads und Zugriffe werden nicht erfasst.
- **Vorschau und OCR auf dem Gerät:** Das hochladende Gerät erzeugt das Vorschaubild. Volltext mit OCR für PDFs und Nachholen von Vorschaubildern laufen über einen Background Grant (ADR 0011), standardmäßig auf dem Gerät, auf dem Server nur als Opt-in. OCR über ein Remote-LLM gibt es nicht.
- **Offline:** Struktur und Metadaten (Namen, Folder, Tags, Vorschaubilder) sind immer auf dem Gerät. Inhalte von Files, Bildern und Books nur, wenn der User sie oder ihren Folder als offline verfügbar markiert. Auf Android erscheint Drive als Speicheranbieter wie Google Drive; andere Apps öffnen offline verfügbare Files und schreiben sie zurück.
- **File in anderen Items:** Eine Notiz zeigt eine File über einen Link; die File behält ihre eigenen Rechte. „In Drive speichern“ macht aus einem Attachment eine Kopie als File.
- **Kontingent:** Der Admin setzt pro User den Speicherplatz. Er sieht dafür die Summe der Größen, nicht Namen oder Inhalte.

Erster Wurf: Hochladen, Ansehen im Viewer, Herunterladen, Umbenennen, Verschieben, Löschen, Shares, Revisions, Volltextsuche mit OCR, Vorschaubilder, Favoriten und Zuletzt verwendet, Kontingent.

## Considered Options

- **Connector zu oCIS, Nextcloud oder Seafile:** Verworfen. oCIS hält Metadaten im Dateisystem, sodass Links, Tags und Suche nicht in unserer Postgres liegen könnten (ADR 0009); die anderen verfehlen ADR 0001.
- **Drive ohne Folder, nur Tags:** Verworfen. Bestehende Ordnerstrukturen ließen sich nicht übernehmen.
- **Rechte nur additiv vererbt:** Verworfen. Ein privater Unter-Folder in einem geteilten Folder müsste sonst an einen anderen Ort.
- **Stufe „Ansehen ohne Download“:** Verworfen. Wer ansehen darf, hat den Klartext auf dem Gerät; die Sperre wäre nur Schein.
- **Eigenes Aktivitätsprotokoll:** Verworfen. Revisions und Share-Ereignisse tragen schon Autor und Zeitpunkt; Zugriffe zu protokollieren widerspricht der Datensparsamkeit.
- **Files als Common Data mit dem Admin als Owner:** Verworfen. Der Admin könnte gemeinsame Dokumente lesen.

## Consequences

- ADR 0004 gilt mit Nachtrag: drei Stufen statt zwei, mehrere Owner, Folder in Drive.
- ADR 0008 gilt mit Nachtrag: Revisions von Common Data tragen einen Autor, außer er wählt anonym.
- Dateien steht in ADR 0009 nicht mehr unter den External Services.
- Unterbrochene Vererbung und Entzug kosten Neuverschlüsselung pro File. Bei großen Foldern auf dem Pi kann das dauern.
- Offen: Ob das Abgeben einer File beim Verschieben in einen fremden Folder sinnvoll ist, wird am ersten Prototyp geprüft.
- Später: öffentliche Links und File Drop (als Approved Outflow), WebDAV, Desktop-Sync, Kommentare, Ablaufdatum für Shares, Gruppen-Shares, Regeln nach dem Vorbild von Flow, External Storage. Office-Bearbeitung im Browser braucht ein eigenes Ticket.

## Nachtrag (ADR 0014)

- Schlüssel pro File und Neuverschlüsselung bei unterbrochener Vererbung oder Entzug entfallen.
- Volltext mit OCR und Vorschaubilder erzeugt der Server, ohne Background Grant. Für Encrypted Files gibt es beides nicht.
- Ein Folder kann festlegen, dass neue Files darin Encrypted entstehen.
- Das Hochladen im Hintergrund wird einmal gebaut und danach für die Fotosicherung zu Immich genutzt (ADR 0015).
