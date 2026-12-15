# Doll

**A compiled, statically typed programming language for financial software.**

Doll makes exact decimal arithmetic the default and checks currencies and percentages
when a program compiles. It guarantees memory safety without a garbage collector.
Its syntax uses plain English keywords, statements end with `;`, and blocks go in `{ }`.
The compiler is written in Rust. It runs programs with its own interpreter and compiles formulas on whole and approximate numbers to native machine code.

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

> **Status:** early development. The language is specified in [docs/DESIGN.md](docs/DESIGN.md)
> and its grammar and type rules in [docs/grammar.md](docs/grammar.md) and
> [docs/types.md](docs/types.md). Versions 0.1 to 0.12 are built: `doll run` executes
> programs with exact decimal arithmetic, `doll check` reports problems without running,
> `doll test` runs a program's tests, and `doll build` makes a standalone program. Records,
> choices, `missing`, `fail`, dates, modules, calculus, `solve`, matrices, packages,
> reading CSV, Excel and SQLite data ([docs/packages.md](docs/packages.md)), filtering,
> sorting and grouping tables and writing them back to those files, lookups, trading
> strategies with risk limits and backtests, charts, `doll repl` and Jupyter notebooks, a
> package registry, `realtime` formulas, parallel loops, native
> code for number formulas and the `maths`, `stats`, `random`, `finance`, `matrix`,
> `signal`, `dates` and `market` libraries
> ([docs/library.md](docs/library.md)) all work. Features marked for later versions in the [roadmap](#roadmap) are
> designed but not built yet.

---

## Install

**macOS and Linux:**

```
curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh
```

**Windows (PowerShell):**

```
irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex
```

Then your first program, in any folder:

```
doll hello        # makes hello.doll and runs it: 1 + 1 = 2
doll run hello.doll
```

If VS Code is installed, the installer adds the Doll extension: colours, problems as you
type, hover, go to definition, completion, formatting on save and a run button. Other
editors can use `doll lsp`. The extension is developed on the
[`vscode` branch](https://github.com/eniac-caine/Doll/tree/vscode) and released on its
own, with its own version numbers and tags such as `vscode-v0.1.0`.

Nothing else is needed: no Rust and no C compiler. The
[Getting started guide](docs/getting-started.md) goes on from there.

---

## Contents

- [Install](#install)
- [The language at a glance](#the-language-at-a-glance)
- [Program structure](#program-structure)
- [Values and names](#values-and-names)
- [Types](#types)
- [Numbers](#numbers)
- [Arithmetic, units and rounding](#arithmetic-units-and-rounding)
- [Control flow](#control-flow)
- [Formulas](#formulas)
- [Records and choices](#records-and-choices)
- [Missing values and failures](#missing-values-and-failures)
- [Dates](#dates)
- [Maths](#maths)
- [Modules and packages](#modules-and-packages)
- [Working with tables](#working-with-tables)
- [Trading strategies](#trading-strategies)
- [Python and Excel](#python-and-excel)
- [Charts, the REPL and notebooks](#charts-the-repl-and-notebooks)
- [Safety model](#safety-model)
- [Deliberately left out](#deliberately-left-out)
- [How Doll is compiled](#how-doll-is-compiled)
- [Building from source](#building-from-source)
- [Tooling](#tooling)
- [Keywords](#keywords)
- [Roadmap](#roadmap)
- [Contributing](#contributing)

---

## The language at a glance

| Property | Doll |
|---|---|
| Paradigm | Imperative, with side-effect-free formulas |
| Typing | Static, strong, inferred. Type annotations (`as`) are optional. |
| Default number | Exact decimal: IEEE 754 decimal128, 34 significant digits |
| Units | Currency and percent are part of the type and checked at compile time |
| Mutability | Immutable by default; changing a value has to be declared |
| Memory | Value semantics, single ownership, memory freed as soon as it's no longer used, no garbage collector |
| Absence and errors | No null (`missing`), no exceptions (`fail`); both must be handled |
| Termination | Every program terminates: no `while` loops, no recursion; `repeat at most … until` has a limit |
| Determinism | The same program gives the same result on every machine |
| Execution | `doll run` runs a program straight away; `doll build` makes a standalone program. Formulas on whole and approximate numbers run as native machine code in both, with exactly the interpreter's results. |
| Modules | Every file is a module; `shared` exports names; packages with `doll.toml` and a lock file |
| Maths | Trigonometry, automatic differentiation, integration, equation solving, matrices, convolution, statistics, finance |
| Source files | `.doll`, UTF-8 |

---

## Program structure

A Doll program is a sequence of statements, run from top to bottom. There is no
required `main` function.

- Every statement ends with `;`.
- Blocks are enclosed in `{ }`.
- Comments start with `//`.
- Names use letters, digits and `_`, such as `monthly_rate` or `loan2`.
- Underscores can separate digits in numbers: `1_000_000`.

---

## Values and names

```doll
rate is 6%;                       // "is": an immutable binding
balance starts at 1000 EUR;       // "starts at": a mutable binding

balance becomes balance * 1.01;   // reassignment
add 250 EUR to balance;           // compound update
subtract 20 EUR from balance;

payments are 1200 USD, 950 USD, 1430 USD;   // a list
first is item 1 of payments;                // list positions start at 1
```

A name bound with `is` can never change. Only names bound with `starts at` can be
reassigned, and only with `becomes`, `add … to` or `subtract … from`.

`is` binds a name and `==` compares values; the two are never confused.

---

## Types

Doll infers every type. You can state one with `as`, for example on formula inputs.

| Type | Literal or form |
|---|---|
| `decimal` | `42`, `0.5`, `1_000_000` |
| `whole` | `42 as whole` |
| `approximate` | `0.2 as approximate` |
| money | `19.99 USD`, `500 EUR`, `1000 JPY`: a decimal with an ISO 4217 currency |
| percent | `8%`, `0.25%`: always exact |
| text | `"Invoice 1042"` |
| yes / no | `yes`, `no` |
| date | `2026-12-03` |
| list | `10 USD, 20 USD, 30 USD` |
| record | a named group of fields (see [Records](#records-and-choices)) |
| choice | one of a fixed set of options |

---

## Numbers

Doll has exactly three number kinds:

| Kind | Representation | Exact | Use |
|---|---|---|---|
| `decimal` (default) | IEEE 754 decimal128: 34 digits, range about 10⁻⁶¹⁴³ to 10⁶¹⁴⁴ | Yes | Money, rates, general arithmetic |
| `whole` | 64-bit signed integer, overflow-checked | Yes | Counts, quantities, prices in ticks |
| `approximate` | IEEE 754 binary64 in strict mode | No | Simulation, statistics, models |

```doll
a is 0.1;
show a + 0.2;                     // 0.3, exactly

shares is 1_500 as whole;
volatility is 0.2 as approximate;
```

**Conversion rules**

- `whole` converts to `decimal` automatically. Every other conversion is written with `as`.
- A plain number literal takes the kind its context expects.
- Dividing a `whole` by a `whole` gives a `decimal`. Use `quotient` and `remainder` for
  integer division.
- Money and percent can never be `approximate`. To take the plain number out of a money
  amount, write `value of price as approximate`.
- An `approximate` result that is NaN or infinity stops the program.

**Fixed decimal places, as in COBOL.** You can give a value a fixed number of decimal
places. Assigning it a result with more places is a compile error unless you round:

```doll
balance starts at 0 USD with 2 decimals;

balance becomes round balance * 1.0035 to 2 decimals;
```

---

## Arithmetic, units and rounding

The operators are `+ - * / ^` and brackets. The type checker follows units:

| Expression | Result |
|---|---|
| `10 USD + 5 USD` | `15.00 USD` |
| `100 USD * 8%` | `8.00 USD` |
| `100 USD / 4` | `25.00 USD` |
| `50 USD / 200 USD` | `0.25` (a decimal) |
| `1 + 8%` | `1.08` |
| `10 USD + 5 EUR` | **compile error:** different currencies |
| `10 USD * 5 USD` | **compile error:** money × money has no meaning |
| `10 USD + 5` | **compile error:** write `5 USD` |

Currency conversion, rounding and splitting are written out explicitly:

```doll
in_euros is convert 100 USD to EUR at 0.92;       // 92.00 EUR

fee is round amount * 0.25% to 2 decimals;           // banker's rounding (default)
fee is round half up amount * 0.25% to 2 decimals;
fee is round up amount * 0.25% to 2 decimals;
fee is round down amount * 0.25% to 2 decimals;

shares are split 100 USD into 3;     // 33.34 USD, 33.33 USD, 33.33 USD
```

Doll never rounds unless you write `round`. If a value declared `with N decimals` would
lose digits, the program won't compile.

---

## Control flow

Comparisons use `> < >= <= == !=`, and logic uses `and`, `or` and `not`.

```doll
if balance < 0 USD {
    show "Overdrawn";
} otherwise if balance < 100 USD {
    show "Low balance";
} otherwise {
    show "OK";
}

check score {                          // pattern matching, with ranges
    when 750 to 900 { show "Excellent"; }
    when 650 to 749 { show "Good"; }
    otherwise       { show "Needs review"; }
}

repeat 12 times {
    add balance * 0.5% to balance;
}

for each month from 1 to 12 {
    show month;
}

for each payment in payments {
    show payment;
}

for each loan in loans at the same time {   // items may run in parallel
    add payment_of(loan) to total;          // added in list order afterwards
}

repeat at most 100 times until change < 0.000001 {   // until it converges
    next is (guess + 2 / guess) / 2;
    change becomes abs(next - guess);
    guess becomes next;
} otherwise {
    show "No answer after 100 steps";
}
```

All loops are bounded. Doll has no `while` loop and no recursion, so every program terminates.
`repeat at most … until` stops as soon as its condition is `yes`, and never runs more than
its limit; without `otherwise`, reaching the limit stops the program. Something inside must
change what the condition reads, or the compiler says the loop could never end early.
A loop marked `at the same time` always gives exactly the result of working in order: its
output comes in list order, and outside names change only through `add` and `subtract`.

---

## Formulas

Formulas are Doll's functions. They take inputs, `answer` a result, and can't change
anything outside themselves.

```doll
formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

payment is monthly_payment(200_000 USD, 6%, 360);    // 1199.10 USD
```

A `realtime formula` is checked to stay predictably fast: it makes no new lists, never
divides exact numbers, and never waits on files. Trading systems use it for code with
strict latency requirements. Formulas on `whole` and `approximate` numbers run as native
machine code, with exactly the interpreter's results.

---

## Records and choices

```doll
choice LoanStatus is active, closed, defaulted;      // an enum

record Loan {                                        // a struct
    customer as text;
    amount as money with 2 decimals;
    status as LoanStatus;
}

loan is Loan with customer "A. Shah", amount 25_000 USD, status active;

check loan.status {                  // must cover every option, or it won't compile
    when active    { show "Collect payment"; }
    when closed    { show "Nothing to do"; }
    when defaulted { show "Send to recovery"; }
}
```

---

## Missing values and failures

Doll has no null and no exceptions. Both cases are part of the type, and the compiler
rejects code that ignores them.

```doll
best is largest of sales or else 0 EUR;      // "largest of" an empty list is missing

formula monthly_rate(yearly as percent) {
    if yearly < 0% {
        fail "A rate can't be negative";
    }
    answer yearly / 12;
}

r is monthly_rate(input_rate) or else 0%;    // handle the failure with a fallback
r is monthly_rate(input_rate) or stop;       // or stop the program with the reason
```

`missing` corresponds to Rust's `Option`, and `fail` to `Result`.

---

## Dates

```doll
invoice_date is 2026-12-03;
due_date is 30 days after invoice_date;          // 2027-01-02
late is days between due_date and 2027-01-15;    // 13
```

Doll also provides `months`, `years`, `before`, `today` and `is business day`.

**Finance dates** come with `use dates;`: day counts, holiday calendars, business-day
rules and payment schedules.

```doll
use dates;

coupons are schedule(2026-01-31, 2027-01-31, quarterly);      // month ends kept
paid are each adjust(it, euro_target, modified_following) in coupons;
fraction is year_fraction(2026-01-30, 2026-04-30, act_360);   // 0.25
open is is_business_day(2026-04-03, us_markets);             // no: Good Friday
```

| Choices | Options |
|---|---|
| Day counts | `act_360` `act_365` `act_act` (ISDA) `thirty_360` (bond basis) `thirty_e_360` |
| Calendars | `weekends_only` `euro_target` `us_federal` `us_markets` (NYSE) `uk_bank`, or any list of dates |
| Business-day rules | `following` `modified_following` `preceding` `modified_preceding` |
| Frequencies | `weekly` `monthly` `quarterly` `half_yearly` `yearly` |

The functions are in [docs/library.md](docs/library.md#module-dates).

**Times** are moments, kept to the nanosecond, always written with their zone:

```doll
use dates;

open is 2026-12-14 09:30 in "America/New_York";      // 2026-12-14T14:30:00Z
close is at(2026-12-14, "16:00", "America/New_York");
show seconds between open and close;                  // 23400
show text_in(open, "Asia/Kolkata");                   // 2026-12-14 20:00:00 +05:30
fill is 250 milliseconds after open;
```

Daylight saving is handled the same way on every machine: Doll carries its own time zone
database.

---

## Maths

Doll's maths goes well beyond arithmetic. Core operations are part of the language;
named functions live in standard library modules.

**Trigonometry and special functions** (module `maths`)

```doll
use maths;

s is sin(pi / 6);                 // 0.5
angle is atan2(1, 1);             // pi / 4
d is degrees(angle);              // 45
```

`sin` `cos` `tan` `asin` `acos` `atan` `atan2`, hyperbolic functions, `ln` `log10` `exp` `root`,
`factorial` `choose` `gcd`, `erf` `math_gamma` `normal_cdf` `inverse_normal_cdf` and more. For
`decimal` values, results are correctly rounded to 34 digits.

**Calculus.** `by` names the variable. Any calculation works, including calls to your own formulas.

```doll
slope is derivative of x ^ 3 + 2 * x by x at 2;          // 14
curve is second derivative of x ^ 3 by x at 2;           // 12
area is integral of x ^ 2 by x from 0 to 3 or stop;      // 9

delta is derivative of call_price(s, 105 USD, 5%, 20%, 1) by s at 100 USD;
slopes are gradient of risk(a, b) by a, b at 0.4, 0.6;
```

- Derivatives use **automatic differentiation**: they're exact to the number kind's
  precision, with no step size to choose, and they never fail.
- Integrals use adaptive Gauss–Kronrod quadrature with a fixed limit on work. If the
  accuracy target can't be met, the integral fails and must be handled.
- Units carry through: a derivative divides units and an integral multiplies them.

**Solving equations**

```doll
rate is solve npv(r, flows) == 0 USD by r between -99% and 100% or stop;   // an IRR
root is solve x ^ 2 == 2 by x starting at 1 or else 0;                     // 1.414213…
```

`solve` uses Brent's method between two limits, or Newton's method from a starting point.
`minimise` and `maximise` work the same way.

**Matrices and vectors**

```doll
a is matrix {
    2, 1;
    1, 3;
}
v are 3, 5;

d is determinant of a;              // 5
x is solve a with v or stop;        // 0.8, 1.4
p is a * transpose of a;            // matrix product
```

- Matrix operations: `inverse of`, `identity`, `zeros … by …`, `item r, c of m`, `elementwise product of`.
- Vector operations: `dot of`, `norm of`, `cross of`.
- Module `matrix` adds `cholesky`, `lu`, `qr`, `eigenvalues` and `svd`.
- Sizes are checked at compile time when known.

**Convolution and series** (module `signal`): `convolve a with b`, `correlate a with b`,
`moving average of x over n`, `difference of`, `cumulative total of`, `lag x by n`.

**Statistics** (module `stats`) and **finance** (module `finance`)

| Area | Examples |
|---|---|
| Built in | `total of`, `average of`, `largest of`, `smallest of`, `count of`, `median of` |
| Statistics | `standard deviation of`, `variance of`, `percentile`, `correlation`, `regression`, `covariance matrix of` |
| Random numbers | `random with seed`, `next normal from`, `next uniform from` (seeded, reproducible) |
| Finance | `pmt`, `pv`, `fv`, `npv`, `irr`, `xirr`, `bond_price`, `duration`, `black_scholes`, `implied_volatility`, `value_at_risk` |

---

## Modules and packages

Every `.doll` file is a module. Names marked `shared` can be used by other files;
everything else stays private.

```doll
// loans.doll
shared formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is monthly_rate(yearly_rate);
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

formula monthly_rate(yearly as percent) {        // private to loans.doll
    answer yearly / 12;
}
```

```doll
// main.doll
use "loans.doll";                                // every shared name
use monthly_payment from "loans.doll";           // only some names
use "tax/india.doll" as india;                   // under a prefix: india.gst_for(...)
use maths;                                       // a standard library module
use sin, cos from maths;

show monthly_payment(200_000 USD, 6%, 360);      // 1199.10 USD
```

- A file that other files use may contain only definitions, so using a file never runs code.
- Circular `use` and name clashes are compile errors.
- **Packages** are folders with a `doll.toml`. `doll new` makes one, `doll add` adds a
  dependency from a folder or a Git repository, and `doll.lock` pins exact commits so
  builds can be repeated. `use loan_tools;` brings in what a package shares
  ([docs/packages.md](docs/packages.md)).
- **The registry** lists published packages: `doll add bonds` adds the newest version,
  `bonds = "1.4"` in `doll.toml` takes compatible updates, `doll search` finds packages
  and `doll publish` prepares a new version. The registry is a Git repository of small
  index files, so it needs no server of its own.
- Packages follow every Doll rule; none can bring in unsafe code.

**Data** is read from CSV, Excel and SQLite files into records, exactly:

```doll
record Sale {
    month as date;
    region as text;
    amount as money with 2 decimals;
}

sales are read from "data/sales.csv" as Sale in EUR or stop;
q4 are read from "book.xlsx" as Sale in EUR sheet "Q4" or stop;
big are read from "shop.db" as Sale in EUR query "SELECT * FROM sales WHERE amount > 1000" or stop;
```

Each column fills the field with its name. A cell that doesn't fit stops the program
with the file, row and column:

```
The data can't be read. data/sales.csv, row 4, column `Amount`: "12x" isn't an amount.
```

**Tests** sit next to the code they check:

```doll
test "loan payment matches the bank's figure" {
    expect monthly_payment(200_000 USD, 6%, 360) == 1199.10 USD;
}
```

---

## Working with tables

Once data is read, phrases work on the whole list at once. Inside them, each field of a
record can be used by its name, and `it` is the item itself.

```doll
large are sales where amount > 10_000 EUR;
show total of amount in sales where region == "North";      // 44750.00 EUR

for each sale in sales sorted by amount descending then month {
    show sale.region, sale.amount;
}

biggest is first of sales sorted by amount descending or stop;   // `first of` may be missing

for each area in sales grouped by region {
    show area.key, count of area.items, total of amount in area.items;
}

discounts are each round amount * (discount or else 0%) to 2 decimals in sales;
```

**Lookups** find a value by its key at once, however many there are:

```doll
rates is lookup { "EUR" to 1.08; "GBP" to 1.27; "JPY" to 0.0067; };
rate is lookup "GBP" in rates or else 1;          // missing if the key isn't there

by_id is accounts keyed by id;                     // each account under its id
owner is (lookup "B-7" in by_id or stop).owner;

show keys of rates, count of rates;                // EUR, GBP, JPY 3
show total of values of rates;
```

A lookup's kind is written `lookup from text to decimal`, so formulas can take one. Keys
are numbers, text, dates, times or choices; two items with one key in `keyed by` stop the
program (use `grouped by` to collect them).

| Phrase | Gives |
|---|---|
| `list where condition` | the items for which the condition is `yes`, in order |
| `list sorted by key [descending] then key …` | the items in order; ties keep their order. `list sorted` sorts plain values |
| `list grouped by key` | one group per value, in the order they first appear; each has `key` and `items` |
| `list keyed by key` | a lookup from each item's key to the item |
| `each calculation in list` | the calculation for every item |
| `total of calculation in list` | works for every aggregate: `average of`, `largest of`, `count of`, … |
| `first of list`, `last of list` | the item, or `missing` if the list is empty |

**Writing** puts a list back into a file, one row per item and one column per field:

```doll
write large to "out/large.csv";
write large to "report.xlsx" sheet "Large";
write large to "shop.db" table "large";
write each amount in sales to "amounts.csv" column "amount";
```

Writing never loses a digit. Excel gets real numbers, percentages and dates; a number
Excel can't hold exactly is written as text. SQLite keeps decimals exact as text, which
SQL still calculates with. A file is written completely or not at all. A workbook that
has other sheets is never replaced, and a database only has the named table replaced.
Reading a written file back gives exactly the same values. The rules are in
[docs/types.md](docs/types.md) §21.

**Text for reports.** `text of x` writes any value as text, exactly as `show` would, and
`+` joins texts. Module `text` lines up columns and groups digits:

```doll
use text;
title is "Sales report: " + text of count of sales + " sales";
for each sale in sales {
    show pad_right(sale.region, 8) + pad_left(thousands(sale.amount), 15);   // North       12,400.00 EUR
}
```

Its other functions are `length`, `upper`, `lower`, `trim`, `contains`, `starts_with`,
`ends_with`, `replace`, `left`, `right`, `join` and `parts`
([docs/library.md](docs/library.md)).

---

## Trading strategies

A `strategy` sees the bars so far and the position it holds, and decides with `buy` and
`sell`. Its risk limits sit at the top, and are checked every time it decides:

```doll
use market;
use signal;

strategy crossover(bars as list of Bar, position as Position) {
    limit position to 300;
    limit order to 100;
    limit loss to 1_000 USD;

    closes are each close in bars;
    if count of closes >= 20 {
        fast is last of (moving average of closes over 5) or stop;
        slow is last of (moving average of closes over 20) or stop;
        if fast > slow and position.quantity < 300 {
            buy 100;                             // or a limit order: buy 100 at 101.25 USD;
        }
        if fast < slow and position.quantity > 0 {
            sell min(position.quantity, 100);
        }
    }
}

bars are read from "acme_bars.csv" as Bar in USD or stop;
acme is Instrument with symbol "ACME", tick 0.01 USD, multiplier 1, commission 0.01 USD;
result is backtest crossover over bars for acme starting with 50_000 USD;
show result.profit, result.growth, result.drawdown, count of result.fills;
```

A backtest never shows the strategy a bar before it has closed, and fills its orders on
the next bar, so it can't trade on prices it couldn't have known. Live, the same
strategy runs through `doll serve` or the Python package: given the bars and the
position, it gives a `Decision` with the orders to send and the ones its limits refused,
with the reason. Both use the same code and the same exact arithmetic, so they can never
disagree. `round_to_tick`, `tick_below`, `tick_above`, `on_tick` and `ticks_between`
keep prices on an exchange's ticks. The full example is
[examples/backtest.doll](examples/backtest.doll); the rules are in
[docs/types.md](docs/types.md) §25.

---

## Python and Excel

Doll formulas can be called from Python, and from Excel through
[xlwings](https://www.xlwings.org), with every number kept exact. Install Doll, then the
package from the release (`pip install` its `doll_lang-…whl`):

```python
from doll import Doll, Money, Percent

with Doll("loans.doll") as loans:
    loans.monthly_payment(Money("200000", "USD"), Percent("6"), 360)   # Money('1199.10', 'USD')
    loans.call_many("monthly_payment", rows)                           # one round trip for many rows
```

`python -m doll.excel loans.doll --currency USD > loans_excel.py` writes an xlwings
module that makes each formula an Excel function: `=monthly_payment(200000, 6%, 360)`.

Underneath, `doll serve loans.doll` answers formula calls as JSON lines on stdin and
stdout, so any language can use it. Money, decimals and percentages travel as exact text.
Details are in [python/README.md](python/README.md) and `crates/doll-serve`.

---

## Charts, the REPL and notebooks

`chart` draws lists as SVG pictures that any browser opens:

```doll
closes are each close in bars;
chart line of closes named "close", moving average of closes over 10 named "10-day average"
    against each time in bars titled "ACME" to "acme.svg";
chart bars of totals against regions titled "Sales by region" to "sales.svg";
```

![ACME closing prices and their 10-day average](examples/charts/acme.svg)

Every series shares one scale, so a chart can't mix money with percentages or two
currencies; Doll says so before running. A shorter series, such as a moving average,
lines up with the end.

`doll repl` runs Doll one entry at a time. Statements are kept, and a calculation
without `;` shows its value:

```
doll> rate is 5%;
doll> 1_000 USD * rate
50.00 USD
```

**Notebooks:** `pip install "doll-lang[jupyter]"`, then `python -m doll.kernel install`,
and "Doll" appears as a kernel in JupyterLab, Jupyter Notebook and VS Code. Each cell
builds on the ones before, and charts appear under the cell that drew them.

**Speed:** `bench/` times the same work in Doll, Python and Rust and checks that every
answer agrees; the latest results are in [bench/README.md](bench/README.md).

---

## Safety model

Doll provides the guarantees Rust is known for. The compiler does the work, so the
programmer never handles ownership, borrowing or lifetimes:

| Guarantee | How Doll provides it |
|---|---|
| Memory safety | Value semantics and single ownership. No pointers or references are exposed, so no borrow checker is needed. |
| No garbage collector | Each value is freed when its owner goes out of scope |
| No data races | No shared mutable state; formulas are side-effect free |
| No null | `missing`, which must be handled |
| No unchecked errors | `fail`, which must be handled with `or else` or `or stop` |
| Exhaustive matching | `check` on a `choice` must cover every option |
| No silent overflow | Overflow, division by zero and out-of-range list positions stop the program |
| No undefined behaviour | There is no `unsafe` |

Doll also adds checks that Rust doesn't have:
- currency and percent checking
- no silent loss of decimal places
- guaranteed termination
- `realtime` checks for predictable speed

Errors are reported in plain English with the location and a suggested fix:

```
Problem on line 7 of shop.doll:

    total is price + shipping;
             ^^^^^^^^^^^^^^^^
    price is in USD, but shipping is in EUR.
    You can't add two different currencies.

    Try: convert shipping to USD at <rate>
```

---

## Deliberately left out

| Not in Doll | Why |
|---|---|
| Many integer and float types | Three number kinds; the compiler chooses storage |
| Null, exceptions | Replaced by `missing` and `fail` |
| Pointers, manual memory, `unsafe` | Memory is managed by the compiler |
| Classes and inheritance | Records and formulas are enough |
| Formulas as values (closures) | Calculus and `solve` take a calculation and a `by` variable instead |
| `while` loops, recursion | Every program must terminate; `repeat at most … until` covers "until it converges" |
| Global mutable state, macros | Too easy to misuse |

---

## How Doll is compiled

```
source (.doll)
  → lexer → parser → name checker
  → kind checker     types, number kinds, currencies, percents, decimal places,
                     missing values, failures
  → safety checker   exhaustive checks, termination, realtime rules,
                     parallel-loop rules
  → interpreter      runs the program; formulas on whole, approximate and yes/no
                     numbers become native machine code (Cranelift) at start-up
```

| Doll type | Runtime representation |
|---|---|
| `decimal`, percent | IEEE 754 decimal128 (BID encoding) |
| money | a `decimal`; the currency exists only at compile time, at zero runtime cost |
| `whole` | 64-bit integer with overflow-checked operations |
| `approximate` | binary64, strict mode, correctly rounded maths functions |
| date | 32-bit day count |
| record | fields stored side by side |
| choice | small integer tag |

---

## Building from source

Doll is written in Rust. With a stable Rust toolchain installed (on Windows, also the
Visual Studio C++ Build Tools):

```
cargo build --release
cargo test
cargo run -p doll-cli -- run examples/shop.doll
```

| Folder | Contents |
|---|---|
| `crates/doll-syntax` | Lexer, parser, syntax tree and plain-English error messages |
| `crates/doll-types` | Type checker: number kinds, currencies, percentages, formulas |
| `crates/doll-load` | Loads a program with the files, library modules and packages it uses |
| `crates/doll-data` | Reads tables from CSV, Excel and SQLite files |
| `crates/doll-native` | Compiles formulas on whole and approximate numbers to machine code |
| `crates/doll-run` | Interpreter, exact 34-digit decimal arithmetic, parallel loops and the standard library |
| `crates/doll-pkg` | Packages: `doll.toml`, `doll.lock` and fetching dependencies |
| `crates/doll-cli` | The `doll` command |
| `examples/` | Example programs; each `.out` file holds the exact output the tests expect |
| `docs/` | Design document, grammar, type rules, library reference and Doll Proposals |

## Tooling

```
doll run   model.doll     # compile and run straight away (`--interpret`: no native code)
doll build model.doll     # make a standalone program
doll check model.doll     # type-check and report problems only
doll test  model.doll     # run the tests in the file
doll new   loan_tools     # make a package
doll add   rates --git <url> --tag v1   # add a dependency (or --path ../rates)
doll update               # move Git dependencies to their latest commits
doll serve loans.doll     # let Python, Excel and other programs call its formulas (JSON lines)
doll repl                 # type Doll and see each result at once (`--json` for notebooks)
doll search bonds         # look for packages in the registry
doll add   bonds          # add the newest version from the registry
doll publish              # prepare this package's tagged version for the registry
```

Inside a package, `doll run`, `check`, `test` and `build` work on its `main.doll` when no
file is given.

---

## Keywords

| Purpose | Words |
|---|---|
| Values | `is` `are` `starts at` `becomes` `add … to` `subtract … from` |
| Number kinds | `decimal` `whole` `approximate` `as` `with … decimals` `value of` `text of` |
| Decisions | `if` `otherwise` `check` `when` |
| Logic | `and` `or` `not` `yes` `no` |
| Loops | `repeat … times` `repeat at most … times until` `for each … from … to` `for each … in` |
| Formulas | `formula` `answer` `fail` `or else` `or stop` `realtime` |
| Types | `record` `with` `choice` `missing` |
| Money | `convert … to … at` `split … into` `round` `half up` `up` `down` `to … decimals` |
| Lists | `item … of` `total of` `average of` `largest of` `smallest of` `count of` |
| Dates and times | `days` `months` `years` `hours` `minutes` `seconds` `milliseconds` `after` `before` `between` `today` `now` `UTC` |
| Calculus and solving | `derivative of` `second derivative of` `gradient of` `integral of` `by` `at` `solve` `minimise` `maximise` |
| Matrices | `matrix` `identity` `transpose of` `determinant of` `inverse of` `elementwise product of` `dot of` |
| Modules | `use` `from` `as` `shared` |
| Data | `read from … as …` `in` `sheet` `table` `query` `column` `write … to` |
| Tables | `where` `sorted by` `descending` `then` `grouped by` `keyed by` `each … in` `first of` `last of` `it` |
| Lookups | `lookup { … to …; }` `lookup … in` `keys of` `values of` `lookup from … to` |
| Trading | `strategy` `buy` `sell` `at` `limit … to` `backtest … over … for … starting with` |
| Charts | `chart line of` `chart bars of` `chart points of` `named` `against` `titled` `to` |
| Tests, output | `test` `expect` `show` |

The full specification, including every rule, example and design decision, is in
[**docs/DESIGN.md**](docs/DESIGN.md).

---

## Roadmap

| Version | Adds |
|---|---|
| **0.1** ✓ | Lexer, parser and type checker; the three number kinds, money, percent, lists, arithmetic, rounding, `if`, `check`, loops, formulas; `doll run` and `doll check` |
| **0.2** ✓ | Records, choices, `with N decimals`, `missing`, `fail`; `doll build` to standalone programs |
| **0.3** ✓ | Modules (`use`, `shared`), dates, tests; `maths` (including trigonometry), `stats`, `random`, `finance` |
| **0.4** ✓ | Derivatives, integrals, `solve`, matrices and vectors, convolution |
| **0.5** ✓ | Packages (`doll.toml`, `doll.lock`, `doll new`, `doll add`); reading CSV, Excel and SQLite data |
| **0.6** ✓ | Native code for number formulas (Cranelift); safe parallelism; `realtime` formulas |
| **0.7** ✓ | Tables: `where`, `sorted by`, `grouped by`, `each … in`, `first of`; writing CSV, Excel and SQLite; text: `text of`, `+` on texts, module `text` |
| **0.8** ✓ | Finance dates (module `dates`): day counts, holiday calendars, business-day rules, schedules; times to the nanosecond with time zones |
| **0.9** ✓ | Python and Excel: `doll serve`, the `doll` Python package (exact `Money`, `Percent`, `Decimal`, dates and times), Excel functions through xlwings |
| **0.10** ✓ | Lookups (`lookup { "EUR" to 1.08; }`, `accounts keyed by id`, `lookup k in t`) and `repeat at most … times until …`, so every program still ends |
| **0.11** ✓ | Trading: module `market` (bars, instruments, ticks), `strategy` with `buy`, `sell` and risk limits, and `backtest`; the same strategy runs live through `doll serve` and Python |
| **0.12** ✓ | Charts (`chart line of … to "x.svg"`), `doll repl` and a Jupyter kernel, a package registry (`doll add`, `search`, `publish`), and benchmarks against Python and Rust |
| 1.0 | Stable language, full test suite, published benchmarks |

Each version fills one gap and moves the minor number on; fixes go out as patches (0.7.1).
The VS Code extension has its own numbers (0.1.0, …), so it never changes these.

---

## Contributing

Contributions are welcome: language design discussion, the compiler, the standard library
and documentation.

- [CONTRIBUTING.md](CONTRIBUTING.md): workflow, branch names, commit style, sign-off
- [Doll Proposals](docs/proposals/README.md): how changes to the language are proposed and decided
- [Code of Conduct](CODE_OF_CONDUCT.md) · [Governance](GOVERNANCE.md) · [Security](SECURITY.md) · [Support](SUPPORT.md)

`main` is protected: every change from contributors arrives through a reviewed pull request.

## License

[MIT](LICENSE) © 2026 eniac-caine
