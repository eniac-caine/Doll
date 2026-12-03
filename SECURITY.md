# Security Policy

Doll is meant to run financial systems, so we take security, and **numeric correctness**, seriously.

## Supported versions

Doll has not had a release yet. Until version 1.0, only the latest code on `main` receives fixes.

| Version | Supported |
|---|---|
| `main` | ✅ |
| Anything older | ❌ |

## Reporting a vulnerability

**Please do not report security problems in public issues, discussions or pull requests.**

Report them privately through GitHub:

1. Go to the [Security tab](https://github.com/eniac-caine/Doll/security) of this repository.
2. Click **Report a vulnerability**.
3. Describe the problem, how to reproduce it, and its possible impact.

## What counts as a security problem

Besides the usual issues (memory corruption, code execution, crashes that can be
triggered from input), Doll also treats these as security problems, because in finance
they cause real losses:

- A calculation that **silently** gives a wrong result. This includes decimal arithmetic,
  rounding, currency handling and `with N decimals` guarantees.
- A way to bypass a safety guarantee, such as mixing currencies, ignoring a `fail`,
  using a `missing` value, or overflowing without stopping.
- A `realtime` formula that the compiler accepts but that can allocate memory or block.
- `doll run` and `doll build` giving different results for the same program.

## What happens next

| Step | Target time |
|---|---|
| We confirm we received your report | Within 3 days |
| We assess it and agree on a plan with you | Within 14 days |
| We fix it and publish a security advisory | As soon as possible, normally within 90 days |

We will keep you informed throughout, and credit you in the advisory unless you prefer to stay anonymous.
Please give us a reasonable chance to fix the problem before disclosing it publicly.
