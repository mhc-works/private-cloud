# Eine Go-API, Anmeldung im Core, Superapp als Portal

Der Core ist ein einziges Go-Programm mit einer HTTP-API. PostgREST und Pocket ID entfallen (Nachtrag zu ADR 0001). Die Superapp ist das Portal: Kein External Service ist ohne Session des Core erreichbar.

- **Eine API:** Die OpenAPI-Datei wird zuerst geschrieben; Server-Gerüst und beide Clients werden daraus erzeugt. Row-Level-Security bleibt, der Core setzt Rolle und User pro Transaktion. Grund: Offline-Clients sprechen den Sync-Endpunkt, Suche und Zusammenführen laufen im Core. Für PostgREST blieben nur Lesezugriffe, zum Preis von zwei API-Schichten und zwei Auth-Wegen.
- **Anmeldung:** Der Core führt die Passkey-Anmeldung selbst durch, mit einer fertigen WebAuthn-Bibliothek, und verwaltet die Sessions. Ein Dienst weniger, und die Wahrheit über einen User liegt ohnehin im Core.
- **Portal:** nginx lässt jede Anfrage an einen External Service erst beim Core prüfen. Der Core meldet den User selbst beim External Service an; kein External Service braucht eine eigene Anmeldung. Ein OIDC-Provider im Core ist dafür nicht nötig und kommt höchstens für den MCP-Zugang.
- **Home Assistant** behält seine eigene Subdomain (ADR 0006), hinter derselben Prüfung. Einzige Ausnahme: der Webhook-Pfad, über den die Home-Assistant-App Standort und Geofencing meldet. Das ist vor dem Bau gegen die Dokumentation von Home Assistant zu prüfen. Langfristig erfasst die Superapp den Standort selbst und gibt ihn an Home Assistant und Dawarich weiter; dann entfällt die Ausnahme.
- **Apps der External Services** (z. B. Immich) erreichen ihren Dienst nur im Heimnetz. Die Fotosicherung übernimmt die Android App, sobald das Hochladen im Hintergrund für Drive steht.
- **Hintergrundjobs** laufen über eine Warteschlange in Postgres, ohne weiteren Dienst. Neben dem Core laufen nur Postgres, nginx und ntfy.

## Considered Options

- **Pocket ID behalten:** Verworfen. Es wäre ein zweiter Dienst nur für die Anmeldung, und die External Services brauchen durch das Portal kein OIDC.
- **OIDC-Anmeldung an jedem External Service:** Verworfen zugunsten des Portals. Jede öffentlich erreichbare Oberfläche wäre eine weitere Angriffsfläche.
- **Oberflächen der External Services nur im Heimnetz:** Verworfen. Eingebettete Dashboards sollen auch unterwegs gehen.

## Consequences

- „Ein Hostname“ wird zu „eine Anmeldung“: Es gibt mehr als einen Hostnamen, aber keinen Zugang ohne Session des Core.
- Die Anmeldung ist eigener, sicherheitskritischer Code auf Basis einer Bibliothek und braucht Tests für Session, Abmeldung und Zurücksetzen.
- Solange die Superapp den Standort nicht selbst meldet, bleibt der Webhook-Pfad die eine öffentliche Ausnahme.
