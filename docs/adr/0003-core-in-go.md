# Core in Go, Rust nur später für die Krypto

**Status: superseded by [ADR 0017](0017-server-in-rust.md).**

Der Core (Sync, Änderungsstrom, Fachlogik), die Adapter zu External Services (Connectors), die Importer (z. B. IMAP) und der MCP-Server werden in Go geschrieben. Eine Sprache für alles, damit eine Person ein Toolset pflegt.

Sicherheit kommt aus der Architektur und aus Prüfungen, nicht aus der Sprache allein:

- PostgREST mit einer Rolle pro Request unter Row-Level-Security, nginx davor, Pocket ID für den Login, kein Root für den Core.
- Pflicht im CI: `go vet`, `golangci-lint`, `go test -race`, `govulncheck`.
- Fuzzing für den Sync-Merge und für Eingaben.
- RLS-Tests: User A sieht nie Daten von User B.
- Speicherlimit pro Container; Lasttests im Sync-Durchstich gegen Lecks (Goroutines, wachsende Maps), `pprof` zur Diagnose.
- Kein `unsafe` ohne schriftliche Begründung.

Modules werden zunächst als normaler Code im Core gebaut, aber mit klaren Grenzen: eigenes Schema, eigene Postgres-Rolle, keine Querzugriffe. So lassen sie sich später in Wasm verpacken, ohne dass sich die Datenzugriffe ändern. Zusammenführen in Textstellen läuft als Drei-Wege-Merge über die Revision, nicht über eine CRDT-Bibliothek.

## Considered Options

- **Rust:** Stärkere Typen, keine Data Races, wasmtime mit Component Model für Wasm-Module von Anfang an, Automerge-Kern. Verworfen, weil das Ziel schnelles Liefern in der Freizeit ist, die Einarbeitung 2–3 Monate kostet und der Sync-Durchstich (2–4 Wochen, ADR 0002) das größere Risiko ist. Die realen Risiken (RLS-Fehler, falsch eingesetzte Krypto, Logikfehler im Sync) fängt Rust nicht ab. Die zwei Hauptvorteile entfallen: Wasm kommt später, und der Merge braucht kein CRDT.
- **Python mit strikten Typen (mypy/pyright):** Typen werden nur vor dem Lauf geprüft, der Core hält dauerhaft viele Verbindungen offen (SSE, Warteschlangen), GIL und höherer RAM-Bedarf auf dem Pi, kein einzelnes statisches Binary für arm64. Bleibt für Skripte und Werkzeuge außerhalb des Core erlaubt.

## Consequences

- Eine Wasm-Sandbox mit wazero kann kein Component Model. Kommt fremder Code für Modules, entscheidet sich neu: wazero mit enger Schnittstelle oder Modules in einem Rust-Prozess mit wasmtime.
- Die Krypto-Schnittstelle (User Key, später E2EE) wird so geschnitten, dass sie austauschbar ist. Ein Rust-Krypto-Kern, den Android (JNI) und Web (WASM) mitnutzen, bleibt eine Option und wird jetzt nicht gebaut.
- Go ist speichersicher, aber nicht frei von Lecks. Die Gegenmaßnahmen stehen oben und gehören in den Sync-Durchstich.

## Nachtrag: Modules in anderen Sprachen

Ein Module darf als eigener Prozess in einer anderen Sprache laufen, wenn es Schema, Rolle und Manifest einhält (ADR 0007) und es einen technischen Grund dafür gibt. Ohne einen solchen Grund wird es in Go gebaut. Der News-Server wird deshalb nach Go portiert (ADR 0006).

## Nachtrag (ADR 0014, 0015)

- PostgREST und Pocket ID in der Liste oben entfallen (ADR 0015).
- Ein Rust-Krypto-Kern ist nicht mehr geplant. Encrypted Items verschlüsseln die Clients mit fertigen Bibliotheken (ADR 0014).
- Ob der News-Server nach Go portiert wird, ist wieder offen. News pausiert, bis der Core steht; dann wird entschieden.
