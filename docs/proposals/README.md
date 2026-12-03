# Doll Proposals

A **Doll Proposal (DP)** is how the Doll language changes. Any change to syntax, keywords,
number kinds, type rules, or what a Doll program means needs an accepted proposal before
code is written. This keeps the language consistent and simple, and the reasoning behind every change public.

Proposals work like Rust RFCs or Python PEPs, made lighter for a young project.

## When you need one

| Change | Proposal needed? |
|---|---|
| New keyword, operator or syntax | Yes |
| Changing how numbers, money, rounding or types behave | Yes |
| New built-in kind of value | Yes |
| New standard-library function that follows existing rules | No, open a feature request |
| Bug fix that makes the compiler match the design | No |
| Documentation | No |

## Process

1. **Idea.** Open a [language proposal idea](https://github.com/eniac-caine/Doll/issues/new?template=language_proposal.yml) issue to get early feedback.
2. **Draft.** Copy [`0000-template.md`](0000-template.md) to `NNNN-short-title.md` on a `proposal/` branch, fill it in, and open a pull request.
   Use the next free number.
3. **Discussion.** The pull request stays open for at least **14 days** for community comments.
4. **Decision.** The lead maintainer accepts, rejects or postpones the proposal, with a written reason.
   Accepted proposals are merged with status `Accepted`. Rejected ones are merged with status `Rejected`,
   so the reasoning is kept.
5. **Implementation.** Code that implements an accepted proposal links to it. When it ships,
   the status becomes `Implemented` and the [design document](../DESIGN.md) is updated.

## Statuses

`Draft` → `Accepted` / `Rejected` / `Postponed` → `Implemented`

## Index

| Number | Title | Status |
|---|---|---|
| — | No proposals yet | — |
