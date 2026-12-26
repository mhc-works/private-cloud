# Neubau des Core auf PostgreSQL und PostgREST statt Fork

Kein bestehendes Projekt wird als Basis geforkt. Der Core wird neu gebaut, und zwar aus PostgreSQL (ein Schema pro Core Service und Module, Row-Level-Security pro User), PostgREST als Building Block für die REST-Schicht und einem eigenen Go/Rust-Dienst für Sync, Änderungsstrom und Fachlogik. Den Login übernimmt Pocket ID als lokaler Building Block: OIDC-Provider, Anmeldung nur mit Passkey, Daten in einem eigenen Schema derselben DB. Die Wahrheit über einen User liegt im Core, Pocket ID hält nur die Zugangsdaten. Grund: Kein Kandidat erfüllt zugleich „eine PostgreSQL-DB“ und „Go oder Rust“. Unter den fertigen Stacks ist PostgREST pur die leichteste Variante, die Schema, RLS und eine Rolle pro Request genau abbildet.

## Considered Options

- **Cozy (cozy-stack):** Konzeptionell am nächsten, in Go, aber auf CouchDB gebaut. Das widerspricht der Entscheidung für PostgreSQL.
- **oCIS:** Go und Apache-Lizenz, aber ohne Datenbank (Metadaten im Dateisystem) und ohne CalDAV/CardDAV.
- **Nextcloud, ownCloud 10:** PHP-Monolithen, verfehlen die Sprachvorgabe. Nextcloud ist out of scope.
- **Supabase komplett:** 4–8 GB RAM, Elixir und Deno für einen Raspberry Pi neben anderen Diensten zu breit.
- **Hasura/Nhost:** eigene Rechte-Schicht neben RLS; Nhost lässt sich offiziell nur mit Supportvertrag selbst hosten.
- **Supabase Auth (GoTrue):** Passkeys experimentell, OIDC-Server noch Beta.
- **Eigenes Login:** Lohnt sich erst, wenn der User Key aus dem Login abgeleitet werden muss (WebAuthn-PRF). Bis dahin genügt ein fertiger Building Block.

## Consequences

- Die Projekte aus der Recherche dienen nur noch als Vorlagen für Datenmodelle und Protokolle.
- Mit einem fremden Login wird das Entsperren des User Key später ein eigener Schritt beim Core, oder wir wechseln dann zu einem eigenen Login. Das ist bewusst in Kauf genommen, weil die Verschlüsselung verschoben ist.
- Pocket ID übernimmt die Anmeldung auch für die External Services.

## Nachtrag (ADR 0015)

- PostgREST entfällt. Der Core hat eine einzige Go-API; Row-Level-Security bleibt.
- Pocket ID entfällt. Der Core führt die Passkey-Anmeldung selbst durch.
- Die Entscheidung für den Neubau auf PostgreSQL gilt unverändert.
