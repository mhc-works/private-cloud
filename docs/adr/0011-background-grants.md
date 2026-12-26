# Background Grants: Hintergrundjobs auf Vault ohne Sitzung

Hintergrundjobs auf Vault (Embeddings, Importe, Zusammenfassungen) sind vom User gewollt und müssen auch ohne seine Sitzung laufen. Dafür erteilt er pro Job einen **Background Grant**: eine widerrufbare Erlaubnis, die nur den Schlüssel des abgegrenzten Datenbereichs freigibt, nie den ganzen User Key. Der Widerruf vernichtet diesen Schlüssel.

- **Standard auf dem Gerät:** Ein Grant läuft zuerst auf einem Gerät des Users (z. B. Android beim Laden im WLAN); der Server sieht keinen Klartext.
- **Server nur als ausdrückliche Wahl:** Ein Grant auf dem Server ist ein Opt-in. Die Superapp sagt bei der Erteilung, dass ein Admin mit Root-Zugriff diese Daten lesen könnte. Daten ohne Grant bleiben ohne Sitzung unlesbar.
- **Grant und Outflow:** Ein Hintergrundjob, der ein Remote-LLM nutzt, braucht beides (ADR 0010); der Widerruf eines der beiden stoppt ihn.
- **Designregel ab heute:** Jeder Vault-Job ist ein Job, der warten kann, nie ein Trigger der DB an Vault-Inhalten.

## Considered Options

- **Jobs nur während einer Sitzung, sonst Warteschlange:** Verworfen, Hintergrundarbeit ist ausdrücklich gewollt.
- **Core hält den User Key nach dem Login eine Zeit lang:** Verworfen, öffnet alles statt eines Datenbereichs.
- **Nur Server-Grants mit TPM:** Schützt den Schlüssel im Ruhezustand, nicht vor Root während des Laufs; der Pi 5 hat keine Enklave.

## Consequences

- Der Schutz vor dem Admin ist für Server-Grants ein offenes Restrisiko, kein Versprechen.
- Ohne eingeschaltetes Gerät laufen Grants auf dem Gerät nicht; Jobs müssen das aushalten.

## Nachtrag: abgelöst durch ADR 0014

Background Grants entfallen. Der Server darf alles verarbeiten, was nicht Encrypted ist; Encrypted Items verarbeitet er nie. Die Designregel „kein Trigger der DB an Inhalten“ gilt weiter und steht jetzt in ADR 0014.
