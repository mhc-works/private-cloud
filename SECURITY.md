# Security

The Core holds the personal data of a household and is meant to be reachable from the internet. Please report
anything you find privately, not in a public issue.

## How to report

Use GitHub's private vulnerability reporting of
[mhc-works/private-cloud](https://github.com/mhc-works/private-cloud): open the repository's Security
tab and choose **Report a vulnerability**. Only the maintainers see the report.

Please include what is affected, the steps to reproduce it, and what an attacker could do with it.

## What counts

- A way past the sign-in, or to Setup and recovery from outside the home network.
- A way for one User to see or change data of another.
- A Setup Code or Recovery Code that somebody other than the Admin on the server can get.
- Anything in a pull request that runs code on a contributor's or maintainer's machine.
- Private data or a secret in this repository or its history.

## What happens next

You get a reply within a few days. Fixes go into `main` with credit to you, unless you would rather
stay anonymous. Please give a fix a reasonable chance to ship before you publish details.
