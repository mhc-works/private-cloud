# Server in Rust

The Core is written in Rust, and the News server will follow. This supersedes ADR 0003. One server language stays the goal: one person maintains one toolset.

Nothing is in productive use yet. The change therefore costs a rewrite of the Core, but no data migration and no compatibility with the old API.

## Reversed reasons

ADR 0003 rejected Rust mainly for these reasons. They no longer decide:

- **Learning effort (2 to 3 months):** This was the main reason. The owner now accepts the effort: one server language with strict checks at compile time is worth more than a fast start.
- **Sync as the larger risk:** The Core so far contains only the sign-in. A change now is cheap, and it becomes more expensive with every feature that Sync adds.
- **No use for the main advantages:** Stronger types already pay off without Wasm and CRDT. A verified Session, for example, can be a type that only the sign-in creates. An exhaustive `match` finds every place that a new error code affects.

One reason stays true: Rust does not prevent errors in Row-Level-Security, wrongly used cryptography or wrong sync logic. Tests against a real Postgres still cover these.

## Decision

- One package, a library plus a thin binary. We split it only when a real need appears.
- axum, tokio, sqlx, webauthn-rs-core, utoipa, tracing, serde and thiserror. We use the lower-level library of the webauthn-rs project, because the wrapper always accepts a web origin. Any further dependency needs a reason.
- The Rust types are the source of the API. The OpenAPI file is generated from them, and a check fails when it is out of date (addendum to ADR 0006).
- `unsafe` is forbidden. One script checks format, clippy, tests, dependencies (cargo-deny) and the OpenAPI file, locally and in the CI.
- Unchanged from ADR 0003: no root for the Core, a memory limit per container, fuzzing for the sync merge, tests that User A never sees data of User B.

## Considered Options

- **Stay with Go:** No rewrite, but the types stay weaker, and News would be ported to a language we would choose differently today.
- **Port the Go code line by line:** Rejected. It would carry over the structure and the German names. The behaviour is the reference, not the code.
- **Generate the server from the OpenAPI file:** Rejected. A trial with the OpenAPI Generator (`rust-axum`) produced about 5,100 lines, 401 responses without a body, and validation texts in responses.

## Consequences

- Compile times are longer than with Go. The CI caches the build.
- Modules are written in Rust (addendum to ADR 0007).
- The Android App stays Kotlin/Compose.
