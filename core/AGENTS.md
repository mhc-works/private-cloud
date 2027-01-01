## Core

One Rust package with one HTTP API on Postgres (ADR 0015, 0017). The API is in `../vertrag/openapi.yaml`, operation and deployment in `../deploy/README.md`.

### Setup

- `rustup` installs the toolchain from `rust-toolchain.toml`. `cargo-deny` is needed in the version that `../.github/workflows/core.yml` names. Docker must run: the tests start Postgres.
- `src/configuration.rs` lists the environment variables, `cargo run` without a command prints the commands. For a local run: `migrate`, then the login role as in `../deploy/db/core-role.sql`, then `serve`.
- `docker build --build-context web=web core` (at the root of the repo) builds the image with the Web App; `../deploy/smoke-test.sh` tests it with Postgres and nginx. `docker build --target backup core` builds the image of the Backup.

### Check

`scripts/check.sh` before every push; its last line is `OK` or `ERROR: ...`. CI and the pre-push hook run it too. After a change of the Backup or the schema also `../deploy/backup-test.sh`: it backs up to a disk and an S3 server in containers and restores.

### Rules

- **Contract:** Generated from the Rust types: `cargo run --example openapi > ../vertrag/openapi.yaml`. Name the body of an operation with `request_body`: utoipa does not recognize `JsonBody`.
- **Access:** Only `security(())` makes an operation public; add it to `PUBLIC_OPERATIONS` in `tests/integration/contract.rs` as well. Handlers take the Session as `VerifiedSession`, never a token or User ID from the request.
- **Errors:** Handlers return `ErrorCode`. Take bodies with `JsonBody` and turn every other rejection into an `ErrorCode`: axum answers with error texts otherwise.
- **Database:** Queries rely on Row-Level-Security and do not filter by User again. A new table needs policies and explicit grants to `core_user`. Only before the User is known, or for a column that `core_user` must not read (`confirm_backup_password`): a `SECURITY DEFINER` function with fixed `search_path` and no rights for `PUBLIC`.
- **Passkeys:** webauthn-rs-core does every check; never verify WebAuthn yourself. Whoever ends all access of a User deletes the passkeys first, then the Sessions, in separate statements (`src/recovery.rs`).
- **Codes:** Only `setup-code` and `recovery-code` create codes, with the role that owns the tables. Never give `core_user` a right or function that creates or changes one, and never give `serve` that access.
- **Backup (ADR 0018):** `core_user` may set the secrets of the Backup but never read them. Every request needs the Admin. The same goes for the address at Healthchecks. A `PasskeyConfirmation` is optional in a change, but a wrong one refuses it. Secrets reach restic, curl and the tools of Postgres through the environment or standard input, never through arguments (`src/backup/program.rs`).
- **Schema:** The Core is in use: Users, passkeys, Sessions and Items must survive every update. Never change a migration that is on `main`; add a file per change.
- **Logs:** Messages are fixed texts. A new field needs an entry in `ALLOWED_FIELDS` and never carries content. Never log a driver error: it can contain the connection URL. Describe a new `error_kind` in `../deploy/README.md`.
- **Tests:** Over HTTP or the command line against the real Postgres, never a mock. New files are modules of `tests/integration/main.rs`, so all share one container.
- **Dependencies:** A new crate needs a reason in the PR.
