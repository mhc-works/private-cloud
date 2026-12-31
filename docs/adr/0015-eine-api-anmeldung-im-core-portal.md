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

## Addendum: the Web App also uses the token, not a cookie

The Web App sends the token of the Session in the header `Authorization`, like the Android App. The Core sets no cookie.

- **Why:** The API has one way to authenticate. A foreign website cannot use the Session, because the browser adds nothing to a request by itself, so the API needs no protection against CSRF. On a computer that is not the User's, nothing of the Session may stay: the token is only in the memory of the tab.
- **Price:** A script that runs in the page could read the token, which an `HttpOnly` cookie prevents. So the Core delivers the page with a strict CSP and Trusted Types, all scripts come from the Core itself, and a Session of the Web App ends after 24 hours without use instead of 90 days.
- **"Remember me":** If the User chooses it, the token is in the IndexedDB of the browser and the Session ends after 90 days without use, like that of the Android App. The price is higher: whoever can use this account of the computer can use the Session. So the box is off before every sign-in, and a sign-out deletes the database. The browser decides when it also overwrites the deleted data on the disk; until then, somebody with access to the files of its profile could restore some of it. Nothing in a page can change that.
- **Consequence:** Without "Remember me", reloading the page needs a new sign-in. The portal for the External Services needs its own answer, because an embedded page cannot send this header.
