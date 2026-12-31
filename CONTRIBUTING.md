# Contributing

Contributions are welcome as pull requests to
[mhc-works/private-cloud](https://github.com/mhc-works/private-cloud). Every change reaches `main`
through a pull request, never by a direct push.

GitHub allows the merge only when the checks of every part pass. A part that you do not change skips its
checks, and a skipped check counts as passed. The check `review-fix-push` never skips: a pull request that
changes source code also needs a review by the maintainer with `/review-fix-push` on its newest commit.

## Before you start

- Enable the hooks: `git config core.hooksPath .githooks`. They refuse private data and secrets and
  run the checks of the parts you change. Nothing private goes into a file, a commit message, an issue
  or a pull request.
- The rules and the setup of each part are in `core/AGENTS.md`, `android/AGENTS.md` and `web/AGENTS.md`.

## Sign-off (DCO)

You confirm each contribution with the [Developer Certificate of Origin](https://developercertificate.org/):
you wrote the change or have the right to submit it under this project's licence, AGPL-3.0-or-later.
Say so on every commit by adding a sign-off line, which `git commit -s` writes for you:

```
Signed-off-by: your-login <you@users.noreply.github.com>
```

Use your GitHub login and your GitHub noreply address (Settings, Emails) as `user.name` and `user.email`. The checks refuse
other addresses, because everybody can read them in the history.

A pull request with a commit that lacks it is asked to add it before it is merged.

## Licence

Your contribution is licensed under the [AGPL-3.0-or-later](LICENSE) like the rest of the project.
The attribution in [NOTICE](NOTICE) stays.

## Security

Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) says.
