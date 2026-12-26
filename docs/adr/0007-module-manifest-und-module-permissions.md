# Modules mit Manifest statt Plugins, Sandbox erst für fremden Code

Erweiterungen des Core heißen **Module**; ein **Connector** ist ein Module, das einen External Service anbindet. Vorerst laufen nur eigene Modules: in Go im Core oder, mit technischem Grund, als eigener Prozess in einer anderen Sprache (ADR 0003). Deshalb gibt es jetzt keine Sandbox.

Fremde Modules und Connectors sind langfristig gewollt. Damit die Sandbox dann nur noch eine Hülle ist und kein neues Rechtemodell, gilt schon heute jedes Module als fremd:

- **Manifest pro Module** (`module/<name>/`): Schema, Postgres-Rolle, berührte Data Classes, verlangte Module Permissions, nötige Approved Outflows. Ein CI-Test prüft das Manifest gegen die tatsächlichen Grants.
- **Kein Querzugriff:** Ein Module liest fremde Daten nur über Views und Grants des Core, nie an seinem Manifest vorbei.
- **Module Permission:** Wie bei Android-Apps verlangt das Module im Manifest den Zugriff, jeder User erteilt und widerruft ihn für seine eigenen Daten. Der Admin entscheidet nur, welche Modules installiert sind, denn er darf die Daten der User nicht lesen.
- **Zwei Data Classes:** Alles Persönliche ist **Vault**. Nur globale, abstrahierte Objekte (Foods, News-Artikel) sind **Common Data**; sie verweisen nie auf Vault; ihr Autor ist sichtbar, außer er wählt anonym (ADR 0013).
- **Approved Outflow:** Vault verlässt das Haus nur über einen im Manifest erklärten und vom User freigegebenen Fluss, zu einem Remote-LLM oder zu einem External Service. Die Superapp zeigt jedem User, welche Outflows aktiv sind, mit Protokoll, was zuletzt hinausging.
- **Connector-Daten:** Zu Objekten eines External Service hält der Core nur Verweise mit eigenen Tags und Links. Teilen des Inhalts bleibt beim External Service; dessen Rechte werden nicht nachgebaut.

## Considered Options

- **Sandbox sofort (wazero oder wasmtime):** Kostet heute viel und schützt vor niemandem, solange nur eigener Code läuft.
- **Abgestufte Data Classes für Persönliches (z. B. Einkaufsliste weniger streng als Tagebuch):** Verworfen, weil jede Grenze zwischen den Stufen eine Fehlerquelle ist. Der Preis: Remote-LLM für persönliche Daten nur noch über Approved Outflows.

## Consequences

- Die Wahl der Sandbox fällt, sobald das erste fremde Module ansteht: wazero mit enger Schnittstelle, wasmtime in einem Rust-Prozess (ADR 0003) oder ein Prozess oder Container pro Module.
- Leichte Domäne, Schwerer Dienst und Plugin sind keine Begriffe mehr (GLOSSARY.md).

## Nachtrag (ADR 0014)

- Jetzt gebaut werden nur Schema und Rolle pro Module. Die Prüfung des Manifests im CI und die Module Permissions kommen, sobald das zweite Module auf Daten des ersten zugreift.
- Der Admin kann als Betreiber technisch auf Daten zugreifen; seine Oberfläche und die Logs zeigen sie nie.

## Addendum (ADR 0017)

- Our own Modules are written in Rust inside the Core, no longer in Go. A separate process in another language still needs a technical reason.
- With the Core in Rust, wasmtime with the Component Model can run inside the Core. The choice of the sandbox still waits for the first foreign Module.
