# Sicherheitsmodell: Schutz nach außen, Encrypted auf Wunsch, kein technischer Schutz vor dem Admin

Das frühere Ziel „der Admin kann die Daten der User nicht lesen“ ist als technisches Versprechen aufgegeben. Der Pi hat keine geschützte Hardware-Umgebung, und die Web App kommt vom Server; ein Admin, der den Server manipuliert, käme also immer an die Daten. Übrig geblieben wäre ein Schutz nur gegen das Lesen gespeicherter Daten. Dessen Preis war zu hoch: kein Postgres-Volltext für persönliche Daten, Schlüssel bei jeder Anfrage, Hintergrundjobs nur mit Grants, Datenverlust bei verlorenem Recovery-Code. Der Nutzen des Projekts liegt im zentralen Speichern und Vernetzen, und genau das hätte die Verschlüsselung pro User erschwert.

Geschützt wird gegen diese Angreifer, in dieser Rangfolge: das Internet, Diebstahl von Pi, Platte oder Backup, ein verlorenes Handy, ein anderer User desselben Core, der Remote-LLM-Anbieter.

- **Der Server liest, was nicht Encrypted ist.** Suche, OCR, Embeddings und Hintergrundjobs laufen auf dem Server, ohne Erlaubnis pro Job.
- **User voreinander:** Jedes Item hat Owner, Row-Level-Security trennt die User. Der Core bleibt mehrbenutzerfähig, auch wenn es zunächst nur einen User gibt.
- **Hürde statt Krypto für den Admin:** Admin-Oberfläche und Logs zeigen nie Inhalte. Die Superapp sagt jedem neuen User, dass der Betreiber des Servers technisch auf seine Daten zugreifen kann.
- **Encrypted auf Wunsch:** Ein User kann jedes Vault-Item verschlüsseln oder pro Module festlegen, dass neue Items verschlüsselt entstehen (z. B. das ganze Journal). Ver- und entschlüsselt wird nur auf seinen Geräten, mit einem eigenen Kennwort, das nie zum Server geht. Common Data ist nie Encrypted.
- **Preis von Encrypted:** Der Server sieht nur ID, Module, Typ, Owner, Größe, Zeitpunkte und die Kette der Revisions. Es gibt keine Suche auf dem Server, kein OCR, kein LLM, kein Zusammenführen (jede gleichzeitige Änderung ist ein Conflict) und zunächst keinen Share. Die Android App durchsucht Encrypted Items lokal, die Web App zunächst nicht. Die Suche weist darauf hin, wenn der User Encrypted Items hat, die sie nicht erfasst. Wer das Kennwort vergisst, verliert diese Items; der Admin kann nicht helfen.
- **Encrypted wird später gebaut,** nach Anmeldung, Sync, Notizen, Tasks und Suche. Damit nichts es verbaut, gelten ab sofort vier Bauregeln:
  1. Der generische Core liest den Inhalt eines Items nie; er speichert ihn mit einem Feld für die Kodierung (ADR 0016).
  2. Was ein Module aus dem Inhalt ableitet (Suchindex, Abfragetabellen), ist ein Zusatz. Jede Funktion muss damit umgehen, dass ein Item dort fehlt.
  3. Keine Datenbank-Logik am Inhalt: kein Trigger und keine Einschränkung, die den Inhalt liest.
  4. Was der Server zwingend braucht, steht als bewusst gewähltes Metadatum neben dem Inhalt.
- **Im Ruhezustand:** LUKS auf der Datenplatte, verschlüsseltes restic-Backup mit Restore-Prüfung, auf dem Handy die Geräteverschlüsselung von Android und der private Speicher der App; eine eigens verschlüsselte lokale Datenbank gibt es nicht, weil sie gegen ein entsperrtes Handy nicht hilft.
- **Nach außen:** Der Core ist unter einer eigenen Domain öffentlich erreichbar, weil ein dauerndes VPN im Alltag stört. Dafür gilt: Anmeldung nur mit Passkey, Begrenzung von Anfragen und Sperre nach Fehlversuchen im nginx, kein Root für den Core, Datenbank von außen nicht erreichbar, automatische Sicherheitsupdates, Prüfung der Abhängigkeiten im CI. Einen verlorenen Passkey setzt der Admin im Heimnetz zurück, nie über die öffentliche Seite.

## Considered Options

- **Schlüssel pro User, auf dem Server während der Session oder pro Anfrage entsperrt:** Verworfen. Schützt nur vor dem Lesen gespeicherter Daten, kostet aber den Postgres-Volltext, einen eigenen Suchindex pro User und eine Schlüsselhierarchie.
- **Ende-zu-Ende-Verschlüsselung für alles Persönliche:** Verworfen. Eine Suche nur auf dem Gerät ist ein Ausschlusskriterium.
- **Nur per VPN erreichbar:** Verworfen wegen der Bedienung im Alltag.
- **Strikt ein User:** Verworfen. Owner und Row-Level-Security kosten jetzt fast nichts und wären nachträglich ein Umbau.

## Consequences

- ADR 0011 (Background Grants) ist abgelöst. User Key und Background Grant sind keine Begriffe mehr.
- Die Schlüssel pro Item (ADR 0004), die Neuverschlüsselung bei Entzug (ADR 0013) und der Schlüsselteil des App Password (ADR 0012) entfallen.
- „Der Admin entscheidet nur, welche Modules installiert sind, denn er darf die Daten der User nicht lesen“ (ADR 0007) gilt nur noch als Regel für Oberfläche und Logs.
- Vault und Common Data bleiben als Data Classes bestehen; sie regeln, was das Haus verlassen darf (ADR 0010).
- Bei Encrypted Items führt der Client nichts zusammen. Soll das später besser werden, müssen die Merge-Regeln auch auf dem Gerät laufen.
- Die Web App liefert der Server aus. Encrypted schützt im Browser deshalb nicht gegen einen Admin, der den Server manipuliert; in der Android App schon.
