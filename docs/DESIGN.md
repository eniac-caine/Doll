# Doll

> **The programming language for the finance world.**
> Exact like COBOL. Safe like Rust. Fast like C++. Readable like plain English.

Doll is built for **every part of finance**: banks, insurers, payment companies,
exchanges, high-frequency trading firms, quant funds, asset managers, accountants,
auditors and regulators. It is also simple enough for a commerce student to learn in a day.

```doll
price is 19.99 USD;
quantity is 3;
tax is 8%;

total is round price * quantity * (1 + tax) to 2 decimals;

if total > 50 USD {
    show "Free shipping";
}

show "Total:", total;
```

```
Free shipping
Total: 64.77 USD
```

File extension: `.doll`. Status: **design draft, version 0.1.**

---

## Contents

1. Who Doll is for
2. The problems Doll solves
3. Two basic rules
4. Numbers: `decimal`, `whole` and `approximate`
5. Kinds of values
6. Values that stay the same and values that change
7. Calculations
8. Making decisions
9. Repeating
10. Formulas
11. Records: grouping values
12. Choices: a fixed set of options
13. Missing values
14. When a formula can fail
15. Dates
16. Built-in finance, statistics and maths
17. Using other files
18. Tests
19. Safety: everything Rust gives, without the hard parts
20. When something is wrong
21. Research and production
22. Complete examples
23. Behind the scenes (for the Doll team)
24. Deliberately left out
25. Roadmap
26. Design decisions
27. Appendix: all Doll words

---

## 1. Who Doll is for

| Who | What they build | What Doll gives them |
|---|---|---|
| Banks and credit unions | Core banking, loans, interest, ledgers | COBOL-grade exact decimals, audit-friendly code |
| Insurers | Premiums, reserves, claims | Exact money, plain-English rules that actuaries can read |
| Payment companies and fintech | Transfers, fees, currency conversion | Currency safety; errors can't be ignored |
| Exchanges and HFT firms | Order books, matching engines, market data | Fast `whole` numbers, `realtime` formulas, no garbage-collector pauses |
| Quant funds and risk teams | Pricing models, simulations, statistics | Hardware-speed `approximate` numbers, and the same code from research to production |
| Asset managers | Portfolios, performance, reporting | Exact returns and fees, statistics library |
| Accountants and auditors | Reconciliations, reports, checks | Readable code, built-in tests, the same result every time |
| Regulators | Rules, stress tests | Programs whose meaning is precisely defined |
| Commerce and finance students | Learning finance calculations | Reads like the textbook |

**The rule:** whoever writes Doll thinks only about finance. Memory, safety, speed
and correctness are the compiler's job.

**Easy at the start, powerful when needed.** A student only ever sees the simple parts.
Experts reach for extra power (`whole`, `approximate`, `realtime`, `with N decimals`)
only when they ask for it.

---

## 2. The problems Doll solves

| Problem | Where it hurts | In Doll |
|---|---|---|
| Inexact numbers (`0.1 + 0.2 = 0.30000000000000004`) | Banking, payments, accounting | `decimal` is exact and is the default (§4) |
| Mixed currencies | Payments, treasury, trading | Not allowed; Doll explains why |
| Rate mix-ups (`8` where `8%` was meant) | Lending, insurance | `8` and `8%` are different things |
| Silent overflow and truncation | Everywhere | Doll stops and says what went wrong |
| Hidden rounding | Banking, tax | Rounding happens only where you write `round` |
| Forgotten cases | Loan states, order states | Doll makes you handle every case (§12) |
| Ignored errors | Every system | Doll makes you decide what happens (§13, §14) |
| Crashes and memory bugs | C and C++ trading and banking systems | Impossible in Doll (§19) |
| Garbage-collector pauses | Java and C# trading systems | Doll has no garbage collector |
| Research and production disagree | Quant funds: Python prototypes rewritten in C++ | The same Doll file is used for both (§21) |
| Ageing COBOL | Core banking | A modern language with COBOL's exactness |

---

## 3. Two basic rules

- **Every instruction ends with a semicolon `;`**, like a full stop at the end of a sentence.
- **Groups of instructions go inside braces `{ }`**, for example after `if`,
  `repeat` or `formula`. A brace doesn't need a semicolon after it.

Anything after `//` is a note for people. Doll ignores it:

```doll
tax is 18%;     // GST rate for this product category
```

---

## 4. Numbers: `decimal`, `whole` and `approximate`

Doll has **three kinds of number**. Most people only ever use the first one.

| Kind | Meant for | Exact? | Speed | Who uses it |
|---|---|---|---|---|
| **`decimal`** (default) | Money, rates, everyday calculation | ✅ Always | Fast | Everyone |
| **`whole`** | Counts, quantities, prices in ticks, IDs | ✅ Always | Fastest | Exchanges, HFT, counting |
| **`approximate`** | Simulations, statistics, matrices, models | ❌ About 15–17 digits | Very fast (hardware) | Quants, risk, research |

### 4.1 `decimal`: the default

Every number you write is a `decimal` unless you ask for something else.

```doll
a is 0.1;
b is 0.2;
show a + b;          // 0.3, exactly
show 7 / 2;          // 3.5, never cut down to 3
show 1 / 3;          // 0.3333333333333333333333333333333333
```

| Property | `decimal` |
|---|---|
| Standard | IEEE 754 decimal128 (the international standard for decimal arithmetic) |
| Significant digits | 34 |
| Range | About 10⁻⁶¹⁴³ to 10⁶¹⁴⁴ |
| Size | Always 16 bytes |
| Same result on every computer | Yes |

Rules:

1. **Decimal values such as 0.1 and 19.99 are stored exactly.**
2. **Adding, subtracting and multiplying are exact** whenever the answer fits in 34 digits,
   which covers every amount of money in the world many times over.
3. **Division that never ends** (like `1 / 3`) is rounded at the 34th digit with banker's rounding.
4. **Money is never silently inexact.** If a calculation on money would lose a digit, Doll stops with a message.
5. **Going past the range or dividing by zero stops the program** with a clear message.

### 4.2 `whole`: exact whole numbers, at full speed

For counts, order quantities, share quantities and prices measured in ticks.
Ask for it with `as whole`:

```doll
orders_today is 0 as whole;
shares is 1_500 as whole;
best_bid is 18_240 as whole;        // price in ticks of 0.01 USD
```

| Property | `whole` |
|---|---|
| Stored as | 64-bit integer |
| Range | −9,223,372,036,854,775,808 to 9,223,372,036,854,775,807 |
| Speed | The fastest arithmetic a CPU can do |

Rules:

1. `+`, `-` and `*` on wholes give a whole. Overflow stops the program; it never wraps around.
2. `/` gives a `decimal`, so `7 / 2` is `3.5`, never `3`.
   For whole-number division, use `quotient(7, 2)` → `3` and `remainder(7, 2)` → `1`.
3. A `whole` mixed with a `decimal` becomes a `decimal` automatically. This is always exact.

### 4.3 `approximate`: hardware speed for research and models

For Monte Carlo simulations, statistics on millions of data points, matrices and
machine learning: anywhere a tiny approximation is accepted in exchange for speed.
Ask for it with `as approximate`:

```doll
volatility is 0.2 as approximate;
drift is 0.05 as approximate;
```

| Property | `approximate` |
|---|---|
| Standard | IEEE 754 binary64 (the same "double" used by C++, Rust, Python and Excel) |
| Significant digits | About 15–17 |
| Range | About ±1.8 × 10³⁰⁸ |
| Speed | Hardware speed, the same as C++ |

Rules:

1. **Money and percent can never be `approximate`.** `price as approximate` is a compile error.
   To use a price in a model, take its plain value first: `spot is value of price as approximate;`
2. **Invalid results stop the program.** Calculations that would produce "not a number"
   or infinity (such as `0 / 0`) stop with a message instead of quietly spreading through the results.
3. **Same result on every computer.** Doll uses strict IEEE arithmetic and its own maths
   functions, so a simulation gives the same answer on a laptop and on a server.

### 4.4 Moving between kinds

| From → To | How | What happens |
|---|---|---|
| `whole` → `decimal` | Automatic | Always exact |
| `decimal` → `whole` | `x as whole` | Stops if `x` has a fraction. Round first. |
| `whole` → `approximate` | `x as approximate` | Must be written |
| `decimal` → `approximate` | `x as approximate` | Must be written |
| `approximate` → `decimal` | `x as decimal` | Gives the shortest decimal for that value (`0.1`, not `0.1000000000000000055…`) |
| `approximate` → money | `round x as decimal to 2 decimals` and attach a currency | Always needs an explicit rounding |

Plain written numbers like `100` or `0.05` take whatever kind is expected, so
`simulate(100, 0.05)` works whether the formula expects `decimal` or `approximate`.

### 4.5 Declaring decimal places (from COBOL)

Like COBOL's `PIC 9(13)V99`, a value or record field can fix its number of decimal places:

```doll
balance starts at 0 USD with 2 decimals;
rate is 3.5000% with 4 decimals;
```

Doll then guarantees the value **never** holds more decimal places than declared.
Any calculation that could produce more must be rounded explicitly:

```doll
balance becomes balance + 125.50 USD;                              // fine: still 2 decimals
balance becomes balance * 1.0035;                                  // problem: may need more than 2 decimals
balance becomes round balance * 1.0035 to 2 decimals;              // fine
```

### 4.6 Why three kinds is the right number

| Language | Number types | Finance reputation |
|---|---|---|
| COBOL | 1 concept (exact decimal) plus storage options, plus floats added later | Still runs most of the world's banking |
| SQL | `INTEGER`, `DECIMAL(p,s)`, `FLOAT` | Money is stored as `DECIMAL` everywhere |
| Java | 8 built in, plus `BigDecimal` | Used by banks, but `BigDecimal` is clumsy |
| C# | 11, including `decimal` | Popular in fintech because of `decimal` |
| Rust | 12, no decimal | Safe, but money needs a library |
| kdb+/q | About 6 | Fast, hard to learn |
| **Doll** | **3: `decimal`, `whole`, `approximate`** | One for each need finance actually has |

| Need | Kind | Why nothing else can replace it |
|---|---|---|
| Exactness (banks, accounting, tax) | `decimal` | A lost cent is a regulatory problem |
| Exact whole numbers at top speed (exchanges, HFT) | `whole` | Integers are several times faster, and markets work in whole ticks |
| Raw speed with accepted approximation (quants) | `approximate` | Hardware floats are 10–100× faster than decimal arithmetic |

Other number types, like Rust's `i8`, `u32` or `f32`, exist only to save memory.
The Doll compiler chooses smaller storage by itself when it's safe, so users never have to.

---

## 5. Kinds of values

Doll works out the kind of every value itself; you only name it when you want to.

| Kind | How you write it |
|---|---|
| `decimal` | `42`, `0.5`, `1_000_000` |
| `whole` | `42 as whole` |
| `approximate` | `0.2 as approximate` |
| Money | `19.99 USD`, `500 EUR`, `1000 JPY`, `250 INR` (any ISO currency code). Always exact. |
| Percent | `8%`, `0.25%`. Always exact. |
| Text | `"Invoice 1042"` |
| Yes / no | `yes`, `no` |
| Date | `2026-12-03` |
| List | `10 USD, 20 USD, 30 USD` |
| Record | a group of named values (§11) |
| Choice | one of a fixed set of options (§12) |

---

## 6. Values that stay the same and values that change

### Values that stay the same: `is`

```doll
price is 19.99 USD;
tax_rate is 18%;
company is "Acme Traders";
```

A value written with `is` **never changes**. That protects it from accidental mistakes.

### Values that change: `starts at` … `becomes`

```doll
balance starts at 1000 EUR;

balance becomes balance + 250 EUR;
add 50 EUR to balance;
subtract 20 EUR from balance;

show balance;        // 1280.00 EUR
```

Only a value that `starts at` something can change later. Anyone reading the code can see at a glance what may change.

### Lists: `are`

```doll
payments are 1200 USD, 950 USD, 1430 USD;
show item 1 of payments;     // 1200.00 USD
show count of payments;      // 3
```

List positions start at 1. Asking for `item 4 of payments` is a problem Doll reports, never a crash or garbage value.

---

## 7. Calculations

The symbols are the ones from school and Excel: `+  -  *  /  ^` and brackets `( )`.

```doll
subtotal is price * quantity;
discount is subtotal * 10%;
total is subtotal - discount;
growth is (1 + 5%) ^ 10;
```

### What each calculation gives

| You write | You get | Example |
|---|---|---|
| decimal with decimal | decimal | `7 / 2` → `3.5` |
| whole + whole | whole | `3 as whole + 4 as whole` → `7` |
| money + money (same currency) | money | `10 USD + 5 USD` → `15.00 USD` |
| money × decimal, whole or percent | money | `100 USD * 8%` → `8.00 USD` |
| money ÷ decimal or whole | money | `100 USD / 4` → `25.00 USD` |
| money ÷ money | decimal | `50 USD / 200 USD` → `0.25` |
| 1 + percent | decimal | `1 + 8%` → `1.08` |
| approximate with approximate | approximate | `vol * vol` |

### Doll stops calculations that make no financial sense

| You write | Doll tells you |
|---|---|
| `10 USD + 5 EUR` | You can't add USD and EUR. Convert one of them first. |
| `10 USD * 5 USD` | Multiplying money by money has no meaning. |
| `10 USD + 5` | Is 5 an amount of money? Write `5 USD`. |
| A plain `8` used as a rate | Did you mean `8%`? |
| `price as approximate` | Money must stay exact. Use `value of price as approximate`. |
| `vol + 2.5` where `vol` is approximate | Mixing approximate and decimal must be written: `vol + (2.5 as approximate)` |

### Changing currency

```doll
in_euros is convert 100 USD to EUR at 0.92;      // 92.00 EUR
```

### Rounding: only when you say so

```doll
fee is round amount * 0.25% to 2 decimals;           // banker's rounding
fee is round half up amount * 0.25% to 2 decimals;   // 0.5 always goes up
fee is round up amount * 0.25% to 2 decimals;        // always up
fee is round down amount * 0.25% to 2 decimals;      // always down
```

| Rounding 2.345 to 2 decimals | Result |
|---|---|
| `round` (banker's) | 2.34 |
| `round half up` | 2.35 |
| `round up` | 2.35 |
| `round down` | 2.34 |

### Splitting without losing a cent

```doll
shares are split 100 USD into 3;        // 33.34 USD, 33.33 USD, 33.33 USD
```

---

## 8. Making decisions

### if / otherwise

```doll
if score >= 750 {
    show "Excellent";
} otherwise if score >= 650 {
    show "Good";
} otherwise {
    show "Needs review";
}
```

Comparisons use the familiar symbols from school and Excel:

| Symbol | Meaning |
|---|---|
| `>` | more than |
| `<` | less than |
| `>=` | at least (more than or equal to) |
| `<=` | at most (less than or equal to) |
| `==` | equal to |
| `!=` | not equal to |

`==` compares, while `is` gives a value a name. Writing `if total is 50 USD` is a
problem Doll reports with a hint: *"To compare, write `==`."*

Conditions combine with `and`, `or` and `not`:

```doll
if age > 60 and member == yes {
    show "Senior discount applies";
}
```

### check: one value, many cases

```doll
check score {
    when 750 to 900 { show "Excellent"; }
    when 650 to 749 { show "Good"; }
    otherwise       { show "Needs review"; }
}
```

`check` is Doll's version of Rust's `match`. Doll makes sure every possible case is handled (§12).

---

## 9. Repeating

```doll
repeat 12 times {
    add balance * 0.5% to balance;
}

for each month from 1 to 12 {
    show "Month", month;
}

for each payment in payments {
    show payment;
}
```

Every repeat has a clear end, so **a Doll program can never get stuck running forever.**

---

## 10. Formulas

Write a calculation once and use it anywhere, like a formula in a spreadsheet:

```doll
formula simple_interest(amount, rate, years) {
    answer amount * rate * years;
}

interest is simple_interest(10_000 USD, 6%, 3);      // 1800.00 USD
```

If you want Doll to check the inputs too, say what kind each one is:

```doll
formula simple_interest(amount as money, rate as percent, years as decimal) {
    answer amount * rate * years;
}

interest is simple_interest(10_000 USD, 6, 3);
// Problem: rate should be a percent, but 6 is a plain number. Did you mean 6%?
```

Formula rules:

- **A formula can't change anything outside itself.** It takes inputs and gives an answer,
  and the same inputs always give the same answer.
- **A formula works with any currency automatically.** `simple_interest` works for USD, EUR or JPY,
  and the answer is in the same currency as the amount. (In Rust this is called generics.)
- **A formula can't call itself**, so it always finishes.

### `realtime` formulas, for trading systems

Marking a formula `realtime` makes the compiler guarantee it is predictably fast:

```doll
realtime formula spread_in_ticks(bid as whole, ask as whole) {
    answer ask - bid;
}
```

A `realtime` formula may not create new lists, wait for files or networks, or use
`decimal` division. The compiler rejects the formula if it breaks any of these rules, so
hot trading paths never stall. Most users never need this.

---

## 11. Records: grouping values

A record groups related values under one name, like a row in a spreadsheet:

```doll
record Account {
    id as text;
    balance as money with 2 decimals;
    yearly_rate as percent with 4 decimals;
}

savings is Account with id "SB-1001", balance 10_000.00 USD, yearly_rate 3.5000%;

show savings.balance;        // 10000.00 USD
show savings.yearly_rate;    // 3.5000%
```

Every field must be given when a record is made, so no record is ever half-filled.
Fields declared `with N decimals` keep that guarantee for their whole life (§4.5).
(In Rust this is a `struct`.)

---

## 12. Choices: a fixed set of options

A choice is a value that can only be one of a fixed list of options:

```doll
choice LoanStatus is active, closed, defaulted;

status is active;

check status {
    when active    { show "Collect the monthly payment"; }
    when closed    { show "Nothing to do"; }
    when defaulted { show "Send to recovery team"; }
}
```

**Doll makes sure every option is handled.** If someone later adds `restructured`
to `LoanStatus`, Doll points to every `check` that doesn't handle it yet:

```
Problem on line 7 of loans.doll:
    You haven't said what to do when status is restructured.
```

(In Rust this is an `enum` with `match`.)

---

## 13. Missing values

Many languages have `null`, an empty value that crashes programs when it's used by
mistake. **Doll has no null.** When a value might not exist, Doll says so and makes you decide what to do:

```doll
best is largest of sales;          // if sales is empty, there is no largest

if best is missing {
    show "No sales yet";
} otherwise {
    show "Best month:", best;
}
```

Or give a fallback value in one line:

```doll
best is largest of sales or else 0 EUR;
```

If you use a value that might be missing without checking it, Doll reports it before the program runs.
(In Rust this is `Option`.)

---

## 14. When a formula can fail

A formula can refuse to give an answer, and explain why, with `fail`:

```doll
formula monthly_rate(yearly as percent) {
    if yearly < 0% {
        fail "A rate can't be negative";
    }
    answer yearly / 12;
}
```

Whoever uses that formula must decide what happens when it fails:

```doll
r is monthly_rate(input_rate) or else 0%;      // use a fallback
r is monthly_rate(input_rate) or stop;         // stop the program and show the reason
```

If you forget, Doll tells you:

```
Problem on line 9 of rates.doll:
    monthly_rate can fail, but nothing here says what to do if it does.
    Add "or else <value>" or "or stop".
```

**Errors can never be silently ignored.** (In Rust this is `Result`.)

---

## 15. Dates

```doll
invoice_date is 2026-12-03;
due_date is 30 days after invoice_date;              // 2027-01-02
paid_on is 2027-01-15;

late is days between due_date and paid_on;            // 13

if late > 0 {
    show "Paid", late, "days late";
}
```

| Write | Meaning |
|---|---|
| `30 days after d`, `2 months after d`, `1 year after d` | A later date |
| `30 days before d` | An earlier date |
| `days between a and b` | Number of days (a `whole`) |
| `today` | Today's date |
| `is business day d` | Yes if `d` isn't a weekend or holiday |

---

## 16. Built-in finance, statistics and maths

Written the way you would say them:

| Task | Write |
|---|---|
| Total | `total of payments` |
| Average | `average of returns` |
| Largest / smallest | `largest of sales`, `smallest of sales` |
| How many | `count of invoices` |
| Middle value | `median of prices` |
| Spread | `standard deviation of returns`, `variance of returns` |

Finance and maths functions work like Excel functions:

| Area | Functions |
|---|---|
| Loans and investments | `pmt`, `pv`, `fv`, `npv`, `irr`, `xnpv`, `xirr`, `compound` |
| Everyday maths | `sqrt`, `abs`, `power`, `exp`, `log`, `min`, `max`, `quotient`, `remainder` |
| Statistics | `percentile`, `correlation`, `covariance`, `regression`, `zscore` |
| Random numbers (for simulations) | `random with seed`, `next normal from`, `next uniform from` |
| Fixed income (later) | `bond_price`, `bond_yield`, `duration`, `convexity`, `accrued_interest` |
| Derivatives (later) | `black_scholes`, `delta`, `gamma`, `vega`, `theta` |
| Risk (later) | `returns`, `volatility`, `drawdown`, `sharpe`, `value_at_risk` |

Every maths function works with `decimal` (exact to 34 digits) and with `approximate` (hardware speed).

---

## 17. Using other files

Large work can be split across files. `use` brings in the formulas, records and choices from another file:

```doll
use "tax_rules.doll";

gst is gst_for(invoice_total);
```

---

## 18. Tests

Checks can sit next to the formulas they check:

```doll
test "loan payment matches the bank's figure" {
    expect monthly_payment(200_000 USD, 6%, 360) == 1199.10 USD;
}
```

```
$ doll test loan.doll
✓ loan payment matches the bank's figure
1 test passed
```

---

## 19. Safety: everything Rust gives, without the hard parts

Rust is known as one of the safest languages, but it is hard to learn. Doll gives
the same guarantees and **keeps the hard parts inside the compiler.**

| Rust feature | What it prevents | In Doll | What the user writes |
|---|---|---|---|
| Ownership and borrowing | Memory errors, crashes, leaks | Handled automatically by the compiler | Nothing |
| No garbage collector | Random pauses | Same: memory is freed the moment it's no longer needed | Nothing |
| Immutable by default | Accidental changes | `is` never changes | `is` / `starts at` |
| `Option` (no null) | Null crashes | `missing` | `if … is missing`, `or else` |
| `Result` (no exceptions) | Ignored errors | `fail` must be handled | `or else`, `or stop` |
| `enum` + `match` | Forgotten cases | `choice` + `check` | `check … when` |
| `struct` | Loose, unrelated values | `record` | `record Loan { … }` |
| Generics | Copy-pasted code | Formulas work for any currency | Nothing |
| Strong static types | Wrong kinds of value | Checked before running | Nothing (worked out automatically) |
| Type inference | Writing types everywhere | Doll works out every type | Nothing |
| No implicit conversions | Hidden meaning changes | USD never becomes EUR, 8 never becomes 8%, `approximate` never mixes silently | `convert`, `as` |
| Overflow checks | Totals that wrap around | Program stops with a message | Nothing |
| Bounds checks | Reading outside a list | Program stops with a message | Nothing |
| No undefined behaviour | Unpredictable results | Every program has one defined meaning | Nothing |
| No `unsafe` escape hatch | Bypassing the rules | Doll has no unsafe mode at all | Nothing |
| Fearless concurrency | Data races | Parallel work is safe by design (roadmap) | `at the same time` |
| Predictable performance | Latency spikes | `realtime` formulas | `realtime formula` |
| Modules | Giant files | `use` | `use "file.doll";` |
| Built-in tests | Untested code | `test` and `expect` | `test "…" { … }` |
| Cargo tool | Messy builds | The `doll` command | `doll run`, `doll build`, `doll test` |
| Helpful compiler errors | Confusing messages | Errors in plain English | Nothing |
| Zero-cost abstractions | Slow safe code | Compiled to native code through LLVM | Nothing |

### Safety Doll adds beyond Rust

| Guarantee | How |
|---|---|
| Exact money | `decimal` is the default; money can never be `approximate` |
| Fixed decimal places | `with N decimals`, as in COBOL |
| No currency mix-ups | Money carries its currency |
| No percent mix-ups | `8` and `8%` are different kinds |
| No hidden rounding | Only `round` rounds |
| No silent "not a number" | `approximate` calculations that go invalid stop the program |
| Every program finishes | No endless loops, no formula calling itself |
| Same result everywhere | Exact decimals, strict floating point, Doll's own maths functions |

---

## 20. When something is wrong

Doll explains problems in plain English and points to the exact line:

```
Problem on line 7 of shop.doll:

    total is price + shipping;
             ^^^^^^^^^^^^^^^^
    price is in USD, but shipping is in EUR.
    You can't add two different currencies.

    Try: convert shipping to USD at <rate>
```

```
Problem on line 4 of budget.doll:

    limit becomes 6000 USD;
    ^^^^^
    limit was set with "is", so it can't change.

    If limit needs to change, write:  limit starts at 5000 USD;
```

```
Problem on line 12 of accounts.doll:

    balance becomes balance * 1.0035;
                    ^^^^^^^^^^^^^^^^
    balance is declared with 2 decimals, but this result may have more.

    Try: balance becomes round balance * 1.0035 to 2 decimals;
```

```
Problem on line 3 of budget.doll:

    tax is 18%
              ^
    Every instruction ends with a semicolon.

    Try: tax is 18%;
```

Problems found **while running** (dividing by zero, overflow, asking for item 5 of a
3-item list, an invalid `approximate` result, `or stop`) end the program with a message in the same style.

---

## 21. Research and production

The same `.doll` file is used both ways:

```
doll run   model.doll     # see results now (learning and research)
doll build model.doll     # make a fast native program (production)
doll check model.doll     # only look for problems
doll test  model.doll     # run the tests
```

`doll run` and `doll build` always give **exactly the same results**, for all three
kinds of number. A quant's backtest and the live system can never disagree because of the language.

---

## 22. Complete examples

### Banking: loan payment

```doll
// loan.doll

formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

loan is 200_000 USD;
payment is monthly_payment(loan, 6%, 360);
total_paid is payment * 360;

show "Monthly payment:", payment;          // 1199.10 USD
show "Total paid:", total_paid;            // 431676.00 USD
show "Total interest:", total_paid - loan; // 231676.00 USD

test "matches the bank's figure" {
    expect payment == 1199.10 USD;
}
```

### Banking: daily interest with COBOL-style fields

```doll
// accounts.doll

record Account {
    id as text;
    balance as money with 2 decimals;
    yearly_rate as percent with 4 decimals;
}

savings is Account with id "SB-1001", balance 10_000.00 USD, yearly_rate 3.5000%;

daily_interest is round savings.balance * savings.yearly_rate / 365 to 2 decimals;

show "Daily interest:", daily_interest;    // 0.96 USD
```

### Insurance and lending: loan book

```doll
// loan_book.doll

choice LoanStatus is active, closed, defaulted;

record Loan {
    customer as text;
    amount as money;
    status as LoanStatus;
}

rivera is Loan with customer "A. Rivera", amount 50_000 USD, status active;
chen   is Loan with customer "B. Chen",   amount 20_000 USD, status defaulted;
okafor is Loan with customer "C. Okafor", amount 35_000 USD, status closed;

loans are rivera, chen, okafor;

at_risk starts at 0 USD;

for each loan in loans {
    check loan.status {
        when active    { show loan.customer, "is paying"; }
        when closed    { show loan.customer, "has finished"; }
        when defaulted { add loan.amount to at_risk; }
    }
}

show "Money at risk:", at_risk;      // 20000.00 USD
```

### Accounting: monthly sales report

```doll
// sales.doll

sales are 12_400 EUR, 15_100 EUR, 9_800 EUR, 17_250 EUR;
target is 12_000 EUR;

show "Total sales:", total of sales;                  // 54550.00 EUR
show "Average month:", average of sales;              // 13637.50 EUR
show "Best month:", largest of sales or else 0 EUR;   // 17250.00 EUR

for each month_sales in sales {
    if month_sales < target {
        show "Below target:", month_sales;            // 9800.00 EUR
    }
}
```

### Quant research: Monte Carlo option price with `approximate`

```doll
// option_mc.doll

formula call_price(spot as approximate, strike as approximate,
                   rate as approximate, vol as approximate,
                   years as approximate, paths as whole) {
    rng starts at random with seed 42;
    payoff_sum starts at 0 as approximate;

    repeat paths times {
        z is next normal from rng;
        end_price is spot * exp((rate - vol ^ 2 / 2) * years + vol * sqrt(years) * z);
        add max(end_price - strike, 0) to payoff_sum;
    }

    answer exp(-rate * years) * payoff_sum / (paths as approximate);
}

estimate is call_price(100, 105, 0.05, 0.2, 1, 1_000_000 as whole);
premium is round estimate as decimal to 2 decimals;

show "Estimated option price:", premium;
```

The simulation runs at hardware speed. Turning the result into an amount of money
requires an explicit `as decimal` and `round`. With the same seed, the answer is
identical on every machine.

### Trading: order book spread with `whole` ticks

```doll
// spread.doll

tick is 0.01 USD;

realtime formula spread_in_ticks(bid as whole, ask as whole) {
    answer ask - bid;
}

best_bid is 18_240 as whole;      // 182.40 USD
best_ask is 18_243 as whole;      // 182.43 USD

ticks is spread_in_ticks(best_bid, best_ask);

show "Spread:", ticks, "ticks =", ticks * tick;    // Spread: 3 ticks = 0.03 USD
```

### Savings plan

```doll
// savings.doll

savings starts at 0 USD;
monthly_deposit is 500 USD;
yearly_interest is 4%;

repeat 12 times {
    add monthly_deposit to savings;
    add savings * yearly_interest / 12 to savings;
}

show "After one year:", round savings to 2 decimals;
```

---

## 23. Behind the scenes (for the Doll team)

Users never see this section. It describes how the compiler delivers what Doll promises.

### Compiler pipeline

```
source (.doll)
  → lexer           words, numbers, symbols
  → parser          checks the grammar, builds a syntax tree
  → name checker    every name exists and is used correctly
  → kind checker    works out every type; checks number kinds, currencies, percents,
                    decimal places, missing values, failures
  → safety checker  every case handled, no formula calls itself, every loop ends,
                    realtime rules
  → Doll IR         a simple internal form of the program
  → LLVM IR         handed to LLVM
  → native program
```

`doll run` uses the same pipeline and runs the result straight away.

### How values are stored

| Doll kind | Stored as |
|---|---|
| `decimal`, percent | IEEE 754 decimal128 (BID encoding), through Doll's own runtime library |
| money | a `decimal`; its currency is tracked by the compiler and costs nothing at runtime |
| `whole` | 64-bit integer, with LLVM's overflow-checked operations |
| `approximate` | IEEE 754 binary64, strict mode (no reordering of operations), Doll's own correctly rounded maths functions |
| yes / no | 1 bit |
| date | 32-bit day count |
| text | read-only text data |
| list | a block of values owned by one name |
| record | its fields stored side by side |
| choice | a small integer tag |

Optimisation: when the compiler can prove a `decimal` always holds a small whole
number (for example a loop counter), it stores it as a machine integer. Users can't see the difference.

### Memory model

- Every value has **exactly one owner** (the name that holds it).
- Values are **copied or moved** when given to a formula. Doll never exposes references or pointers.
  This "value semantics" gives Rust-level memory safety without a borrow checker that users must satisfy.
- When the owner goes out of scope, the memory is freed straight away, with no garbage collector.
- Formulas can't change outside values, so there are no hidden side effects.
- `realtime` formulas are checked to make no memory requests at all.

### Runtime checks

Overflow, division by zero, list positions, whole-number checks, lost money digits,
invalid `approximate` results and `or stop` failures all end the program with a
plain-English message, the line number, and exit status 1.

### Tools

The compiler is written in Rust and uses an LLVM backend. MIT licence, hosted on GitHub.

---

## 24. Deliberately left out

| Left out | Why |
|---|---|
| Many number types (`i8`, `u32`, `f32`, …) | Three kinds cover every finance need; the compiler picks storage |
| Null | Replaced by `missing`, which must be handled |
| Exceptions | Replaced by `fail`, which must be handled |
| Pointers and manual memory | The compiler manages memory safely |
| Classes and inheritance | Records and formulas are simpler |
| `while` loops and self-calling formulas | Every program must finish |
| Global changeable values | Formulas can't change things outside themselves |
| Macros, unsafe code | Too easy to misuse |

---

## 25. Roadmap

| Version | Adds |
|---|---|
| **0.1** | `decimal`, `whole`, `approximate`, money, percent, text, yes/no, lists, `is` / `starts at`, calculations, rounding, `if`, `check`, `repeat`, `for each`, formulas, `show`, plain-English errors; `doll run` and `doll check` |
| 0.2 | `doll build` to native programs through LLVM; records, choices, `with N decimals`, `missing`, `fail` |
| 0.3 | Dates, the finance, statistics and maths library, random numbers, `use`, `test` |
| 0.4 | Reading Excel, CSV and database data: `sales are read from "sales.xlsx";` |
| 0.5 | Parallel work (`for each loan in loans at the same time`), safe by design; `realtime` formulas |
| 0.6 | Market data, instruments with tick sizes, trading strategies and risk limits: the same code for backtesting and live trading |
| 1.0 | Frozen language, full test suite, published speed comparisons with C++, Rust, Java and COBOL |

---

## 26. Design decisions

These decisions are settled for version 0.1:

| # | Question | Decision |
|---|---|---|
| 1 | Name of the language | Doll, files end in `.doll` |
| 2 | Statement and block style | Every instruction ends with `;`; groups go in `{ }` |
| 3 | Number kinds | Three: `decimal` (default, exact), `whole`, `approximate` |
| 4 | `decimal` format | IEEE 754 decimal128, 34 significant digits |
| 5 | Fixed decimal places | Optional `with N decimals`, as in COBOL |
| 6 | Where list positions start | 1, as in Excel |
| 7 | How record fields are read | With a dot: `savings.balance` |
| 8 | What `approximate` does on "not a number" or infinity | Stops the program with a message |
| 9 | Name of the trading-speed marker | `realtime` |
| 10 | How comparisons are written | Symbols: `>` `<` `>=` `<=` `==` `!=` |

---

## 27. Appendix: all Doll words

| Purpose | Words |
|---|---|
| Values | `is` `are` `starts at` `becomes` `add … to` `subtract … from` |
| Number kinds | `decimal` `whole` `approximate` `as` `with … decimals` `value of` |
| Decisions | `if` `otherwise` `check` `when` |
| Comparisons | `>` `<` `>=` `<=` `==` `!=` |
| Logic | `and` `or` `not` `yes` `no` |
| Repeating | `repeat … times` `for each … from … to` `for each … in` |
| Formulas | `formula` `answer` `fail` `or else` `or stop` `realtime` |
| Groups | `record` `with` `choice` |
| Missing values | `missing` |
| Money | `convert … to … at` `split … into` `round` `half up` `up` `down` `to … decimals` |
| Lists | `item … of` `total of` `average of` `largest of` `smallest of` `count of` |
| Dates | `days` `months` `years` `after` `before` `between` `today` |
| Random numbers | `random with seed` `next normal from` `next uniform from` |
| Files and tests | `use` `test` `expect` |
| Output | `show` |
