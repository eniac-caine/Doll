# Governance

This document explains who makes decisions in the Doll project, and how.

## Roles

| Role | Who | Responsibilities | Permissions |
|---|---|---|---|
| **Lead maintainer** | [@eniac-caine](https://github.com/eniac-caine) (founder) | Final say on language design, the roadmap and releases; manages repository settings; appoints maintainers | Admin. The only person who may push directly to `main`. |
| **Maintainers** | Appointed by the lead maintainer | Review and merge pull requests in their area, triage issues, mentor contributors | Write access. Changes still go through pull requests. |
| **Contributors** | Anyone who opens an issue, pull request, proposal or discussion | Follow [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md) | Fork, branch and open pull requests |

Doll uses a **lead-maintainer model**, common for young open-source projects: decisions are
made in the open, with community input, and the lead maintainer makes the final call when
consensus can't be reached.

## How decisions are made

| Kind of change | Process | Decided by |
|---|---|---|
| Typos, small fixes, docs | Pull request plus one approving review | Any maintainer |
| New features within the existing design | Issue, then pull request | Maintainers |
| **Changes to the language** (syntax, keywords, number kinds, types, meaning of programs) | [Doll Proposal](docs/proposals/README.md), public discussion for at least 14 days | Lead maintainer |
| Roadmap and releases | Public discussion | Lead maintainer |
| This governance document | Pull request, public discussion for at least 14 days | Lead maintainer |

All decisions and their reasons are recorded publicly: in the pull request, the issue,
or the accepted proposal.

## Becoming a maintainer

Contributors who show sustained, high-quality work, good judgement in reviews and
respectful conduct may be invited to become maintainers. As a guide:

- several merged pull requests over at least three months
- helpful reviews or answers for other contributors
- a clear record of following the Code of Conduct

Maintainers who are inactive for six months may move to emeritus status. They can return at any time.

## Repository rules

These rules are enforced through GitHub settings:

- `main` is protected by a ruleset (see [`.github/rulesets/protect-main.json`](.github/rulesets/protect-main.json)):
  - changes arrive only through pull requests
  - every pull request needs one approving review from a [code owner](.github/CODEOWNERS)
  - approvals are dismissed when new commits are pushed
  - every review conversation must be resolved
  - history stays linear: no force pushes, no deleting `main`
  - only repository admins (the lead maintainer) may bypass these rules
- Pull requests are merged by **squash merge** only, and branches are deleted after merging.
- Security reports go through GitHub private vulnerability reporting ([SECURITY.md](SECURITY.md)).

## Changing this document

Changes to governance follow the process in the table above, so the community can always see
and discuss how the project is run.
