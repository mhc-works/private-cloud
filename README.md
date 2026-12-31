# Private Cloud

A personal, data-saving Superapp for a Raspberry Pi at home: files, contacts, calendar, notes, tasks
and more in one Core with one database, connected to services such as Home Assistant and Immich.

**Status: early.** The Core has the sign-in with passkeys, the Setup of the first User and the recovery
of a lost passkey, and it syncs Checklists. The Android App and the Web App use all of it, and
work with Checklists also without a network. Everything else is planned.

| Part | Content |
| --- | --- |
| [core/](core/AGENTS.md) | The Core: Rust, one HTTP API, Postgres with Row-Level-Security |
| [android/](android/AGENTS.md) | The Android App: Kotlin and Compose, English and German |
| [web/](web/AGENTS.md) | The Web App: Angular, English and German, delivered by the Core |
| [vertrag/](vertrag/openapi.yaml) | The contract: OpenAPI file, generated from the Rust types, and the design tokens |
| [deploy/](deploy/README.md) | Installation and update on the Pi with one command |
| [docs/design.md](docs/design.md) | How the Android App and the Web App look and behave |
| [docs/adr/](docs/adr/) | Decisions, the older ones in German. Terms: [GLOSSARY.md](GLOSSARY.md) |

## What never goes into this repository

This repository is public. Files, commit messages, issues and pull requests hold no real host name,
address, email address, account, key or name of a private person. Use `example.org` and `192.0.2.10`.

```
git config core.hooksPath .githooks
```

The hooks and the CI refuse what a machine can find (`tools/check_public.py`, gitleaks). Values that are
public by nature go into `.public-allowlist`. Your own private words go into the git-ignored file
`.private-terms`, one per line.

## Licence

Free software under the [GNU Affero General Public License](LICENSE), version 3 or any later version.
[NOTICE](NOTICE) holds the attribution that must stay. To contribute, read
[CONTRIBUTING.md](CONTRIBUTING.md); to report a vulnerability, [SECURITY.md](SECURITY.md).
