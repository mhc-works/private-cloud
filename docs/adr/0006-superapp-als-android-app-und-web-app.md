# Superapp als Android App und Web App

Die Superapp ist ein Produkt in zwei Implementierungen: eine native **Android App** (Kotlin/Compose) und eine **Web App** (Angular), die auf dem Desktop als PWA läuft. Beide haben ein Gesicht nach außen, weil sie denselben Vertrag und dieselbe Designsprache nutzen:

- **Ein Vertrag:** eine versionierte OpenAPI für PostgREST und die Go-Endpunkte des Core. Die Clients für Kotlin und TypeScript werden daraus generiert, nicht von Hand geschrieben.
- **Ein Satz Design-Tokens** (DTCG, umgesetzt in Compose M3 und Angular Material M3). Jeder Bereich darf eine eigene Akzentfarbe und eigene Komponenten haben, etwa eine Lese-Typografie für News, aber die Grundtokens nicht überschreiben.
- **Den Sync-Client gibt es zweimal**, in Kotlin und in TypeScript. Das bleibt dünn, weil der Core zusammenführt (ADR 0002). Eine gemeinsame Testsuite aus Szenario-Fixtures hält beide Fassungen gleich.
- **Offline:** Die Android App funktioniert vollständig offline. Die Web App ist niedriger priorisiert und arbeitet offline so weit es geht: Sie puffert Änderungen in einer Warteschlange in IndexedDB, und zuletzt angesehene Items sind offline lesbar. Conflicts löst sie erst auf, wenn sie wieder online ist.
- **External Services mit eigener Oberfläche** werden eingebettet, nicht nachgebaut: Home Assistant auf Android per WebView mit `external_auth`, im Web per iframe auf seiner eigenen Subdomain, freigegeben nur für die Superapp über `frame-ancestors`.
- **Eigene Modules** wie News sind Bereiche in der Superapp, mit derselben Navigation und demselben Login. Sie sind keine eigenen Apps, zu denen man springt.
- **Code:** ein Monorepo mit `core/`, `android/`, `web/` und `vertrag/` (OpenAPI, Tokens), damit eine Vertragsänderung in einem PR alle Seiten trifft.

## Considered Options

- **Kotlin Multiplatform für geteilte Logik:** Teilen ließe sich nur der dünne Sync-Client. Dafür bräuchte die Web App eine Kotlin/JS-Brücke, was sich nicht lohnt.
- **Compose Multiplatform auch fürs Web:** Ist für das Web noch Beta. Angular ist im News-Modul schon vorhanden.
- **Gemeinsamer Rust-Kern via UniFFI:** Lohnt sich erst mit CRDT oder E2EE. Bleibt Option für die Krypto (ADR 0003).
- **Server-Driven UI (z. B. DivKit):** Wird grundsätzlich verworfen. Aufwendige Darstellungen müssten ohnehin als native Komponenten in beiden Apps entstehen, und die zweite UI-Sprache kostet mehr, als sie spart.

## Consequences

- Jede Oberfläche entsteht zweimal. Das ist der Preis für eine native, offline-feste Android App.
- News übernimmt sofort die Leitplanken: eigenes Schema in Postgres, Login über Pocket ID, OpenAPI, Tokens aus `vertrag/`. Sein Server wird nach Go portiert.

## Nachtrag (ADR 0014, 0015)

- Der Vertrag ist eine OpenAPI für die eine Go-API des Core; PostgREST entfällt.
- Der erste Ausschnitt entsteht nur in der Android App. Die Web App folgt danach.
- Home Assistant behält seine Subdomain, ist aber wie jeder External Service nur mit einer Session des Core erreichbar.
- News pausiert, bis der Core steht. „Login über Pocket ID“ und die Portierung nach Go gelten nicht mehr als beschlossen.

## Addendum (ADR 0017)

- The Core is written in Rust. Its Rust types are the source of the contract: `vertrag/openapi.yaml` is generated from them and checked in, and no longer written first. The clients are still generated from this file.
- The News server will be written in Rust.
- A shared Rust core for the Android App stays an option. The sync prototype decides whether it is worth it.

## Addendum: the Web App works offline like the Android App

This replaces the limits of the Web App under "Offline" above. With "Remember me" the Web App can do without a network what the Android App can: it starts, shows all Checklists, changes them and decides on Conflicts.

- **Storage:** Token, Items and queue are in one IndexedDB that all tabs share. A service worker keeps the program files, never an answer of the Core.
- **New versions:** The service worker fetches a new version in the background at one opening, and it applies at the next one: a start, for example in a train, never waits for the network.
- **Without "Remember me"**, which is the default, everything is only in the memory of the tab, and the Web App needs a network to start.
- **Limit:** A browser can delete its storage by itself. The Web App asks for persistent storage and says so beside the box.
