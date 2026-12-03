# Doll

**The programming language for the finance world.**

Exact like COBOL. Safe like Rust. Fast like C++. Readable like plain English.

```doll
price is 19.99 USD;
quantity is 3;
tax is 8%;

total is round price * quantity * (1 + tax) to 2 decimals;

if total > 50 USD {
    show "Free shipping";
}

show "Total:", total;     // Total: 64.77 USD
```

> **Status:** design stage. The language design is complete
> ([docs/DESIGN.md](docs/DESIGN.md)); work on the compiler is starting.
> Code examples in this README show how Doll *will* work.

---

## Why Doll?

Finance runs on arithmetic, and most programming languages make that arithmetic easy to get wrong:

| Problem | In most languages | In Doll |
|---|---|---|
| Inexact numbers | `0.1 + 0.2` gives `0.30000000000000004` | Exact decimals by default |
| Mixed currencies | Dollars added to euros without warning | Compile error |
| Rate mix-ups | `8` used where `8%` was meant | `8` and `8%` are different things |
| Silent overflow | A total quietly wraps around | The program stops with a clear message |
| Hidden rounding | Pennies disappear somewhere | Rounding only happens where you write `round` |
| Ignored errors and null | Crashes and silent failures | No null; every failure must be handled |
| Memory bugs | Common in C and C++ systems | Impossible: Rust-level safety, no garbage collector |
| Research ≠ production | Python prototype rewritten in C++ | The same Doll code runs in both |

## Who it's for

Banks, insurers, payment companies, exchanges, HFT firms, quant funds, asset managers,
accountants, auditors, regulators, and commerce students learning finance.

**Easy at the start, powerful when needed.** A student only ever sees the simple parts.
Experts ask for extra power, such as fast number kinds or `realtime` formulas, only when they need it.

---

## A quick tour

### Values

```doll
price is 19.99 USD;              // "is": never changes
balance starts at 1000 EUR;      // "starts at": can change

add 250 EUR to balance;
balance becomes balance - 20 EUR;

payments are 1200 USD, 950 USD, 1430 USD;     // a list
```

### Three kinds of number

| Kind | For | Exact? |
|---|---|---|
| `decimal` (default) | Money, rates, everyday calculations | ✅ IEEE decimal128, 34 digits |
| `whole` | Counts, share quantities, prices in ticks | ✅ 64-bit integer, fastest |
| `approximate` | Simulations, statistics, models | ≈ 64-bit float, hardware speed |

```doll
a is 0.1;
show a + 0.2;                    // 0.3, exactly

shares is 1_500 as whole;
volatility is 0.2 as approximate;
```

Money is always exact. It can never be `approximate`.

### Fixed decimal places, as in COBOL

```doll
balance starts at 0 USD with 2 decimals;

balance becomes round balance * 1.0035 to 2 decimals;   // rounding is required
```

### Decisions and repeating

```doll
check score {
    when 750 to 900 { show "Excellent"; }
    when 650 to 749 { show "Good"; }
    otherwise       { show "Needs review"; }
}

repeat 12 times {
    add balance * 0.5% to balance;
}

for each payment in payments {
    show payment;
}
```

### Formulas

```doll
formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

payment is monthly_payment(200_000 USD, 6%, 360);    // 1199.10 USD
```

### Records, choices and no null

```doll
choice LoanStatus is active, closed, defaulted;

record Loan {
    customer as text;
    amount as money with 2 decimals;
    status as LoanStatus;
}

check loan.status {                          // every option must be handled
    when active    { show "Collect payment"; }
    when closed    { show "Nothing to do"; }
    when defaulted { show "Send to recovery"; }
}

best is largest of sales or else 0 EUR;      // values that may be missing must be handled
```

### Errors in plain English

```
Problem on line 7 of shop.doll:

    total is price + shipping;
             ^^^^^^^^^^^^^^^^
    price is in USD, but shipping is in EUR.
    You can't add two different currencies.

    Try: convert shipping to USD at <rate>
```

---

## Safety without the hard parts

Doll gives the guarantees Rust is known for, and the compiler handles the difficult parts:

- **Memory safety** without a garbage collector, and with no ownership rules for users to learn
- **Immutable by default**: only values that `start at` something can change
- **No null**: possibly missing values must be checked (`missing`, `or else`)
- **No exceptions**: failures must be handled (`fail`, `or else`, `or stop`)
- **Every case handled**: `check` must cover every option of a `choice`
- **Overflow and bounds checks** on every operation
- **No undefined behaviour** and no `unsafe` escape hatch
- **Every program finishes**: no endless loops
- **Same result on every machine**, in research and in production

---

## Tooling (planned)

```
doll run   model.doll     # run now: learning and research
doll build model.doll     # build a fast native program: production
doll check model.doll     # look for problems only
doll test  model.doll     # run the built-in tests
```

The compiler is written in **Rust** and generates native code through **LLVM**.

## Roadmap

| Version | Adds |
|---|---|
| **0.1** | Core language: three number kinds, money, percent, lists, calculations, rounding, `if`, `check`, loops, formulas, plain-English errors; `doll run` and `doll check` |
| 0.2 | Native programs through LLVM; records, choices, `with N decimals`, missing values, failures |
| 0.3 | Dates, the finance, statistics and maths library, `use`, tests |
| 0.4 | Reading Excel, CSV and database data |
| 0.5 | Safe parallel work; `realtime` formulas for trading systems |
| 0.6 | Market data, instruments, strategies and risk limits, with one codebase for backtest and live |
| 1.0 | Stable language, full test suite, published benchmarks |

## Documentation

- [**Design document**](docs/DESIGN.md): the complete language design, with every feature, example and decision

## Contributing

Doll is at an early stage, and contributions are welcome: ideas, documentation, finance
use cases and, soon, compiler code.

- [**CONTRIBUTING.md**](CONTRIBUTING.md): how to contribute (fork or branch, pull requests, commit style, sign-off)
- [**Doll Proposals**](docs/proposals/README.md): how to propose changes to the language itself
- [**Code of Conduct**](CODE_OF_CONDUCT.md): how we treat each other
- [**Governance**](GOVERNANCE.md): who decides what, and how
- [**Security policy**](SECURITY.md): how to report security and correctness problems privately
- [**Support**](SUPPORT.md): where to ask questions

`main` is protected: every change from contributors arrives through a reviewed pull request.

## License

[MIT](LICENSE) © 2026 eniac-caine
