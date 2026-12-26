# Issue tracker

Issues and specs are GitHub issues of `mhc-works/private-cloud`. Use the `gh` CLI in the clone.

- **Public:** an issue says what the product does and how it is built. Nothing private and no unfixed vulnerability; vulnerabilities go through private vulnerability reporting (`SECURITY.md`). When in doubt, leave it out and ask the owner. Never quote or link anything that is not public.
- **Read** an issue with its comments: `gh issue view <number> --json number,title,body,labels,comments`.
- **Tickets of a spec** are sub-issues of the spec (`gh issue create --parent <spec>`). An order between them is a dependency (`gh issue edit <number> --add-blocked-by <number>`); a ticket is ready when every blocker is closed.
- **Close** in two steps: explain with `gh issue comment`, then `gh issue close`.
- Pull requests are not a way to request features.
- "Publish to the issue tracker" means: create an issue here.
