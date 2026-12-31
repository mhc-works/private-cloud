# Private Cloud

A personal, data-saving Superapp on the Raspberry Pi: a Core (Rust, one HTTP API, Postgres), an Android App, a Web App and Modules. Core, Android App and Web App have their own `AGENTS.md`.

## This repository is public

- Files, file names, commit messages, issues, pull requests and logs hold no real host name, address, email address, account, key or name of a private person, and nothing about the health, location or home network of anybody. Use `example.org`, `192.0.2.10` and "the Admin".
- Here is only what the product does and how it is built. Anything private and every unfixed vulnerability stays out. When in doubt, leave it out and ask the owner.
- Enable the hooks once per clone: `git config core.hooksPath .githooks`. Never skip one with `--no-verify`. Before a push they run the checks of the changed parts, which can take minutes: push in the background.
- Sign off every commit (`git commit -s`).

## Parts

- **Core** (`core/`): check with `core/scripts/check.sh`. Images, nginx, smoke test (`deploy/smoke-test.sh`) and test of the Backup (`deploy/backup-test.sh`): `deploy/README.md`.
- **Android App** (`android/`, application ID `com.mhc_works.privatecloud`): check with `android/scripts/check.sh`.
- **Contract** (`vertrag/`): `openapi.yaml` is generated from the Rust types (ADR 0017), the clients of both apps from it.
- **Web App** (`web/`): Angular (ADR 0006), delivered by the Core under `/app/`. Check with `web/scripts/check.sh`, in a real browser with `web/scripts/browser-test.sh`.

## Rules for every part

- **Smallest change:** Write the least code that solves the whole task. Reuse what exists; no options, layers or dependencies for later. Never cut validation, security, accessibility or protection against data loss.
- **Both apps at once:** A new function for Users comes in the Android App and the Web App at the same time, with the same names and texts. If one of them has to wait, the owner decides and a ticket says so.
- **Interface:** Read `docs/design.md` before you add or change a screen.
- **Settings:** Everything is configurable in the Superapp. `.env` holds only what the Core needs to start.
- **One area, one place:** Each area has its own files. Do not collect screens of several areas in one file.

## Agent skills

- **Issue tracker:** GitHub Issues of `mhc-works/private-cloud`. See `docs/agents/issue-tracker.md`.
- **Triage labels:** the default vocabulary. See `docs/agents/triage-labels.md`.
- **Model labels:** each ticket with `ready-for-agent` has exactly one. See `docs/agents/model-labels.md`.
- **Security review:** tickets on sign-in, permissions, the public site, data leaving the house, Encrypted Items, secrets or foreign input have the label `security-review`. See `docs/agents/security-review-label.md`.
- **Domain docs:** `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.
