# DP-NNNN: Title

| Field | Value |
|---|---|
| Author(s) | @your-username |
| Status | Draft |
| Created | YYYY-MM-DD |
| Discussion | Link to the pull request |

## Summary

One paragraph explaining the change.

## Motivation

What can't be expressed in Doll today, or is verbose or error-prone? Show the code
people have to write without this change, and what goes wrong.

## Proposed design

Explain the change precisely, with Doll examples:

```doll
// before

// after
```

Cover:

- the exact syntax
- the rules: which kinds of values it works with, and what happens in edge cases
- the plain-English error messages users will see when they get it wrong

## Interaction with the language

- Which grammar rules and type rules does it add or change?
- How does it interact with existing features: the three number kinds, currency and
  percent checking, `with N decimals`, `missing`, `fail`, `check`, `realtime`?
- Does it add a new keyword? If so, why can't a library function do the job?
- What does the compiler need to change (parser, kind checker, safety checker, code generation)?

## Safety and correctness

Does the change affect exactness, rounding, currency checks, missing values, failures,
memory safety or `realtime` guarantees? How are they preserved?

## Alternatives considered

Other designs and why this one is better. Include "do nothing".

## Compatibility

Does it change the meaning of any existing valid Doll program?

## Open questions

Anything still to be decided.
