# Contributing to Doll

Thank you for helping build Doll, the programming language for the finance world.
This guide explains how to contribute and the rules every contribution follows.

By taking part, you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Ways to contribute

| You can… | Start here |
|---|---|
| Report a bug | [Open a bug report](https://github.com/eniac-caine/Doll/issues/new?template=bug_report.yml) |
| Suggest a feature or library function | [Open a feature request](https://github.com/eniac-caine/Doll/issues/new?template=feature_request.yml) |
| Propose a change to the language itself | [Write a Doll Proposal](docs/proposals/README.md) |
| Ask a question or share an idea | [GitHub Discussions](https://github.com/eniac-caine/Doll/discussions) |
| Improve documentation | Open a pull request |
| Write code (compiler, library, tools) | Pick an issue labelled `good first issue` or `help wanted` |
| Report a security problem | **Do not open an issue.** Follow [SECURITY.md](SECURITY.md). |

---

## The golden rules

1. **Nobody pushes directly to `main`, except the lead maintainer.** Every other change
   arrives as a pull request from a branch or fork. GitHub enforces this.
2. **Open or find an issue first** for anything bigger than a typo, so effort isn't wasted.
3. **Changes to the language itself need an accepted [Doll Proposal](docs/proposals/README.md)**
   before any code is written. This covers syntax, keywords, number kinds, type rules
   and anything else that changes what a Doll program means.
4. **One pull request does one thing.** Small, focused pull requests are reviewed faster.
5. **Every pull request is reviewed** and approved by a code owner before it is merged.
6. **Be kind.** Critique ideas, never people.

---

## Workflow

### 1. Get a copy

- **Outside contributors:** [fork the repository](https://github.com/eniac-caine/Doll/fork), then clone your fork.
- **Collaborators with write access:** clone this repository and create a branch.
  Never commit to `main`.

```powershell
git clone https://github.com/<your-username>/Doll.git
cd Doll
git remote add upstream https://github.com/eniac-caine/Doll.git
```

### 2. Create a branch

Always branch from an up-to-date `main`:

```powershell
git fetch upstream
git switch -c feature/money-rounding upstream/main
```

Branch names use one of these prefixes:

| Prefix | For | Example |
|---|---|---|
| `feature/` | New features | `feature/split-money` |
| `fix/` | Bug fixes | `fix/decimal-overflow-check` |
| `docs/` | Documentation only | `docs/rounding-examples` |
| `proposal/` | A new Doll Proposal | `proposal/0004-date-ranges` |
| `test/` | Tests only | `test/lexer-edge-cases` |
| `refactor/` | Code changes that don't change behaviour | `refactor/parser-errors` |
| `chore/` | Build, tooling, CI, dependencies | `chore/update-llvm` |

Use lowercase letters, numbers and hyphens only.

### 3. Commit

We follow [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<optional area>): <short summary in the present tense>

<optional body: what changed and why>

Signed-off-by: Your Name <you@example.com>
```

| Type | Use for |
|---|---|
| `feat` | A new feature |
| `fix` | A bug fix |
| `docs` | Documentation |
| `proposal` | Adding or updating a Doll Proposal |
| `test` | Tests |
| `refactor` | Restructuring without changing behaviour |
| `perf` | Performance improvements |
| `build` / `ci` / `chore` | Build system, CI, maintenance |

Examples:

```
feat(lexer): recognise currency codes after numbers
fix(decimal): stop on overflow instead of wrapping
docs(design): add example for split
```

### 4. Sign your work (DCO)

Every commit must be signed off to certify that you wrote it, or have the right to
submit it, under the [Developer Certificate of Origin](https://developercertificate.org/).
Add `-s` when committing:

```powershell
git commit -s -m "fix(decimal): stop on overflow instead of wrapping"
```

There is no separate contributor licence agreement. Your contribution is licensed under
the project's [MIT License](LICENSE).

### 5. Open a pull request

```powershell
git push origin feature/money-rounding
```

Then open a pull request against `main` and fill in the template. Your pull request:

- links the issue it resolves (`Closes #123`)
- passes all automated checks
- includes tests for any code change, once the compiler exists
- updates documentation for any user-visible change
- has every review conversation resolved before merging

### 6. Review and merge

- A code owner reviews every pull request. Expect a first response within **7 days**.
- Pushing new commits after an approval dismisses that approval, so the final version is always reviewed.
- Pull requests are merged with **squash merge**: one clean commit per pull request on `main`.
- The branch is deleted automatically after merging.
- Pull requests with no activity from the author for 30 days may be closed. They can always be reopened.

---

## Keeping your branch up to date

Rebase on the latest `main` rather than merging `main` into your branch:

```powershell
git fetch upstream
git rebase upstream/main
git push --force-with-lease
```

Force-pushing is fine on **your own branch**. It is blocked on `main`.

---

## Standards

### Correctness first

Doll exists to make money calculations impossible to get silently wrong. Any change that
could alter a numeric result must include tests that show the exact expected output.
Expected figures should be checked independently, for example with an exact-decimal calculator.

### Code (once the compiler exists)

- The compiler is written in **Rust** (stable toolchain).
- Format with `cargo fmt` and lint with `cargo clippy -- -D warnings` before pushing.
- No `unsafe` Rust without a written justification in the pull request and maintainer approval.
- Error messages shown to Doll users must be plain English and say how to fix the problem.

### Documentation

- Explain the language precisely: state the rule, its types and its edge cases, and keep
  wording consistent with [docs/DESIGN.md](docs/DESIGN.md).
- Every Doll code example must be valid Doll and state its expected output.

---

## Labels

| Label | Meaning |
|---|---|
| `good first issue` | Small and well defined, suitable for newcomers |
| `help wanted` | Maintainers would welcome a contribution |
| `bug` | Something doesn't work as designed |
| `enhancement` | A new feature or improvement |
| `language-design` | Affects the language itself; needs a Doll Proposal |
| `documentation` | Documentation only |
| `needs-triage` | Not yet reviewed by a maintainer |

---

## Recognition

Every contributor is credited in the release notes of the version their work ships in.

## Two branches, two release lines

| | Language | VS Code extension |
|---|---|---|
| Branch | `main` | `vscode` |
| Version | `Cargo.toml` | `package.json` |
| Numbers | 0.7.x now; 0.8 when the next gap in the [roadmap](README.md#roadmap) is filled | its own, from 0.1.0 |
| Tag | `v0.7.1` | `vscode-v0.1.0` |

Each has its own CI and release workflow, and neither waits for the other. The numbers
are unrelated on purpose: a language release never needs an extension release, and the
other way round. Language
work, including `doll lsp`, goes to `main`; colours, snippets and the extension's code go
to `vscode` (see `DEVELOPING.md` there). When the language adds words, add their colours
on `vscode` too.

The Python package (`python/`) belongs to the language: it speaks `doll serve`'s
protocol, so it lives on `main`, has the language's version (`python/pyproject.toml`
must match `Cargo.toml`), and ships in the language's release as a wheel. Run its tests
with `DOLL_PATH=target/debug/doll python -m unittest discover -s python/tests`.

Questions? Ask in [Discussions](https://github.com/eniac-caine/Doll/discussions). Thank you for making finance software safer.
