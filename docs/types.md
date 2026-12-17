# Doll type and run-time rules (version 0.12)

These are the rules the type checker (`crates/doll-types`) enforces. `doll check`, `doll run`
and `doll build` apply them once a program parses. The design behind them is in
[DESIGN.md](DESIGN.md) §4–18. The library functions are in [library.md](library.md).

## 1. Kinds

| Kind | Written as | Notes |
|---|---|---|
| `decimal` | `42`, `0.5` | The default for written numbers |
| `whole` | `42 as whole` | |
| `approximate` | `0.2 as approximate` | |
| money | `19.99 USD` | Carries its currency: USD money and EUR money are different kinds |
| `percent` | `8%` | |
| `text` | `"Invoice 1042"` | |
| `yes_no` | `yes`, `no` | Conditions must be this kind |
| `list of T` | `are 1 USD, 2 USD` | Every item has the same kind |
| a record | `Account with id "A-1", balance 10 USD` | Its name is its kind (§10) |
| a choice | `active` | One of the options of a `choice` (§11) |
| `T or missing` | `missing as money`, `largest of sales` | A value that might be missing (§12) |
| `date` | `2026-12-03` | §15 |
| `random` | `random with seed 42` | A random number generator, from module `random` |
| `matrix of T` | `matrix { 2, 1; 1, 3; }` | Every element has kind `T`, a number kind or money in one currency (§19) |

## 2. Written numbers adapt

A number written directly in the program, such as `1` or `0.05`, takes whatever kind the
other side needs:

| Where | Example | Result |
|---|---|---|
| With a `whole` | `count + 1` | `whole` (only for numbers without a fraction) |
| With an `approximate` | `vol * 2.5` | `approximate` |
| As a formula input | `monthly_payment(…, 360)` where the input is `whole` | accepted |

A named `decimal` never adapts silently: `vol + rate` with `vol` approximate and `rate`
decimal is a problem; write `vol + (rate as approximate)`.

## 3. Calculations

| Left | Operator | Right | Result |
|---|---|---|---|
| money in C | `+ -` | money in C | money in C |
| money in C | `* /` | `decimal`, `whole`, `percent` | money in C |
| `decimal`, `whole`, `percent` | `*` | money in C | money in C |
| money in C | `/` | money in C | `decimal` |
| `percent` | `+ -` | `percent` | `percent` |
| `percent` | `+ -` | `decimal`, `whole` (either side) | `decimal` (`1 + 8%` is `1.08`) |
| `percent` | `*` | `percent` | `percent` |
| `percent` | `*` | `decimal`, `whole` (either side) | `decimal` (8% of 50 is `4`) |
| `percent` | `/` | `decimal`, `whole` | `percent` (a yearly rate ÷ 12 is still a rate) |
| `percent` | `/` | `percent` | `decimal` |
| `whole` | `+ - *` | `whole` | `whole` |
| `whole` | `/` | `whole` | `decimal` (`7 / 2` is `3.5`) |
| `whole` | any | `decimal` | `decimal` |
| `approximate` | any | `approximate` | `approximate` |
| number | `^` | number | `decimal`, or `approximate` if either side is |

Everything else is a problem, including:

- money in different currencies, in any calculation or comparison;
- money with a plain number in `+`, `-` or a comparison (`10 USD + 5`);
- money times money, a number divided by money, and powers of money or percentages;
- money or percentages with `approximate` values;
- `approximate` mixed with a named `decimal` or `whole`;
- text, yes/no values and lists in calculations.

## 4. Comparisons

`< > <= >=` need two numbers, two percentages, or money in the same currency.
`==` and `!=` also work on two texts or two yes/no values. A comparison gives `yes_no`.

## 5. Conversions with `as`

| From | To | Allowed |
|---|---|---|
| any number kind | any number kind | Yes (`decimal → whole` stops at run time if there is a fraction) |
| `percent` | `decimal` | Yes: `8% as decimal` is `0.08` |
| money | `approximate` | No: use `value of price as approximate` |
| `percent` | `approximate` | No: use `rate as decimal as approximate` |
| money | a number | No: use `value of price` |
| a number | money | No: multiply by an amount, such as `x * 1 USD` |
| a number | `percent` | No: multiply by `1%` |
| text, yes/no, lists | anything else | No |

## 6. Phrases

| Phrase | Needs | Gives |
|---|---|---|
| `round … to N decimals` | `decimal`, `whole`, money or `percent` | the same kind |
| `convert … to CUR at rate` | money not already in CUR; an exact plain rate | money in CUR |
| `split … into n` | money; a whole number of parts | `list of` money |
| `item i of list` | a whole position; a list | the item kind |
| `total of`, `largest of`, `smallest of` | a list of numbers, money or percentages | the item kind |
| `average of` | the same | the item kind (`decimal` for wholes) |
| `count of` | any list | `whole` |
| `median of` | a list of numbers, money or percentages | the item kind (`decimal` for wholes) |
| `value of` | money | `decimal` |
| `quotient(a, b)`, `remainder(a, b)` | two whole numbers | `whole` |

## 7. Names

- A name may be given a value only once in the places it can be seen.
- Only names that `starts at` something can change, with `becomes`, `add` or `subtract`,
  and the new value must have the same kind. A `decimal` can take a `whole`.
- Loop counters, loop items and formula inputs can't change.
- A name must be given a value before it is used.

## 8. Formulas

- A formula can use only its inputs, the values it names itself and other formulas.
  Values named outside it must be passed in as inputs.
- A formula can't `show` anything, and can't use itself, directly or through other formulas.
- Every way through a formula must end with `answer` or `fail`, and every answer has the
  same kind (whole and decimal answers give a `decimal`; `answer missing` makes the answer
  `… or missing`). Lines after an `answer` or `fail` are a problem.
- Inputs with a declared kind are checked where the formula is used. All `money` inputs
  of one formula share a currency, and the answer is in that currency.
- Inputs without a declared kind take the kind of whatever is passed in, and the formula
  body is checked again for those kinds.

## 9. `check`

Patterns must be comparable with the value being checked; ranges (`a to b`) need numbers,
money or percentages. A `check` needs `otherwise` unless its cases cover every value:
every option of a choice, or both `yes` and `no`. A missing option is reported by name:
"You haven't said what to do when status is `defaulted`." An option handled twice is a
problem too.

## 10. Records

- `record Name { field as kind; … }` defines a record at the top level. Field kinds can be
  any kind, including other records, choices, lists and `… or missing`.
- `Name with field value, …` makes one. **Every field must be given**, each once, in any
  order. A field declared `… or missing` can be given `missing`.
- `record.field` reads a field. Records never change; to change a field, make a new record.
- All money in one record shares a currency, so a `Loan` in USD is a different kind
  from a `Loan` in EUR. A formula input declared as a record takes any currency, like a
  `money` input.
- A record can't contain itself through its fields (it could never be made), except
  through a list or `… or missing`.
- Records can't be used in calculations or compared directly; use their fields.
- `show` writes a record the way it is made: `Account with id "SB-1001", balance 10000.00 USD`.

## 11. Choices

- `choice Name is a, b, c;` defines a choice at the top level. Its options are values that
  can be used anywhere, so an option's name can't be used for anything else.
- Options of the same choice can be compared with `==` and `!=`. They have no order.
- `show` writes the option's name.

## 12. Missing values

- `largest of` and `smallest of` give `… or missing`: an empty list has neither.
  `missing as T` is a missing value of kind `T`; a bare `missing` is allowed only where
  the kind is already known (a field or input declared `… or missing`, `answer missing`,
  or a value that changes with `becomes`).
- A value that might be missing can be named and shown (it shows `missing`), but using it
  in a calculation, comparison, condition or phrase is a problem until it is checked.
- Ways to check it:
  - `if x is missing { … } otherwise { … }`: in the `otherwise` block, `x` is present.
  - `if x is not missing { … }`: in the block, `x` is present. `and` carries this on:
    `if x is not missing and x > 0 { … }`.
  - `x or else fallback`: `x` if present, otherwise the fallback, which must have the same kind.
  - `x or stop`: `x` if present, otherwise the program stops and says `x` is missing.
- `x is missing` on a value that can never be missing, and `x == missing`, are problems.
- `missing as money` has no currency until it is given one: the first amount it takes
  with `becomes` fixes it.

## 13. Formulas that can fail

- `fail "reason";` ends a formula without an answer. The reason must be text.
- Using a formula that can fail is a problem unless `or else` or `or stop` follows
  straight away: "`monthly_rate` can fail, but nothing here says what to do if it does."
  `or else` covers both failing and answering `missing`.
- At run time, `or stop` on a failure ends the program with the formula's reason:
  "`monthly_rate` failed: A rate can't be negative".

## 14. Fixed decimal places

- `with N decimals` can follow `is` and `starts at` declarations, record fields and
  formula inputs, for decimal numbers, money and percentages. For percentages, `N` counts
  places of the percentage: `3.5000% with 4 decimals`.
- The type checker works out the most decimal places every value can have, and reports a
  value that might have more than `N`:
  "`balance` is declared with 2 decimals, but this value may have more."
  `+` and `-` keep the larger number of places, `*` adds them, and `/` and `^` can give any
  number, so their results must be rounded first: `round balance * 1.0035 to 2 decimals`.
- A declared value always has exactly `N` places, and `show` writes all of them:
  `3.5000%`, `10000.00 USD`. Results of calculations on it are written without extra zeros.

## 15. Dates

| Write | Needs | Gives |
|---|---|---|
| `2026-12-03` | | a date |
| `30 days after d`, `2 weeks before d` | a whole number; a date | a date |
| `1 month after d`, `2 years before d` | the same | a date; the day is kept where it can be, so one month after 31 January is the last day of February |
| `days between a and b` | two dates | a whole number: `b` minus `a`, negative if `b` is earlier |
| `year of d`, `month of d`, `day of d` | a date | a whole number |
| `is business day d` | a date | yes if it is Monday to Friday (for holidays too, see module `dates`) |
| `today` | | today's date (UTC); a formula can't use it |

- Dates can be compared, used in `check` ranges, and found with `largest of` and
  `smallest of`. They can't be added or subtracted with `+` and `-`: the phrases say
  what is meant.
- A date outside 0001-01-01 to 9999-12-31 stops the program.
- `show` writes dates as `2027-01-02`.

**Times** (Doll 0.8). A `time` is a moment, held to the nanosecond in UTC, from
1677-09-21 to 2262-04-11.

| Write | Needs | Gives |
|---|---|---|
| `2026-12-13 14:30 UTC`, `2026-12-13 09:30:05.25 in "America/New_York"` | a zone: `UTC` or a zone name | a time; the zone must exist, and the clock time is read in it |
| `90 seconds after t`, `2 hours before t` | a whole number; a time | a time. Units: `milliseconds`, `seconds`, `minutes`, `hours`, `days`, `weeks`, each a fixed length; `months` and `years` are a problem |
| `seconds between a and b` | two times | an exact decimal: `b` minus `a` |
| `now` | | the moment the program started; a formula can't use it |

- Times can be compared, sorted, grouped, read from and written to data (as ISO 8601
  text such as `2026-12-13T14:30:00Z`, or with an offset when read), and found with
  `first of` and the other list phrases.
- A clock time that a zone skips (when clocks go forward) moves forward by the gap; one
  that happens twice (when they go back) is the first. The zone database is built into
  Doll, so every machine gives the same answer.
- A date can't move by hours, minutes or seconds; a time can't move by months or years.
- `show` writes times in UTC: `2026-12-13T14:30:00Z`, with as many fraction digits as
  needed. Module `dates` shows a time on a zone's clock (`text_in`), takes its date or
  hour there (`date_in`, `hour_in`, `minute_in`), and makes a time from a date, a clock
  time and a zone (`at`).

## 16. Tests

- `test "name" { … }` sits at the top level of any file; `expect condition;` sits in a test.
  The condition must be yes or no.
- Each test has its own name in its file.
- A test can use the values, formulas, records and choices around it, but it can't
  change a value named outside it, so every test starts from the same values.
- `doll run` skips tests. `doll test file.doll` runs the program without showing
  anything, then runs every test of the file and of the files it uses, and reports each:
  `✓ name`, or `✗ name` with the problem. An `expect` with a comparison says what each
  side was: "This expectation isn't met: the left side is 599.55 USD and the right side
  is 600.00 USD."

## 17. Files and modules

These rules are checked when a program is loaded, before the kinds.

- `shared` marks what other files may use: formulas, records, choices, and values named
  with `is` or `are`. Everything else stays private to its file.
- A file that other files use may only define things: formulas, records, choices, tests
  and values named with `is` or `are`. Using a file therefore never runs anything.
- `use "file.doll";` brings in every shared name; `use a, b from "file.doll";` only
  those; `use "file.doll" as x;` brings them in as `x.name`; `use a as b from …;` renames
  one. The same forms work for standard library modules, without quotes.
- Using a choice brings its options too.
- Problems:
  - a file that doesn't exist, with the path that was tried;
  - files that use each other in a circle, with the circle;
  - a name a file doesn't share, or doesn't have (with a suggestion);
  - a name brought in twice from different places, or brought in when the file defines
    it itself;
  - a library function used without its module: "`sin` comes from module `maths`";
  - `random with seed` and `next … from` without `use random`, and `standard deviation of`,
    `variance of`, `range of` and `quartiles of` without `use stats`.
- Names in different files never clash: each file's private names are its own.
- A name without quotes that isn't a standard module is a **package** from the
  package's `doll.toml`: `use loan_tools;` brings in what its `lib.doll` shares
  ([packages.md](packages.md)). The same forms and problems apply.

## 18. Library functions

- Their kinds are listed in [library.md](library.md). A function that takes "a number"
  takes a decimal, whole or approximate number, and gives a decimal unless an input is
  approximate.
- A function of Doll's own accepts `or else` and `or stop`, for inputs outside its
  domain. `irr`, `xirr`, `bond_yield` and `implied_volatility` can fail, so they need them.
- `x ^ y` with a fraction in `y` is worked out exactly (34 digits), like `power(x, y)`.

## 19. Calculus, solving and matrices

**Calculus.** In `derivative of E by x at v`, `x` is a new name with the kind of `v`.

| Phrase | Kind | Can fail |
|---|---|---|
| `derivative of E by x at v`, `second derivative of …` | `E`'s kind divided by `x`'s, once or twice | No |
| `gradient of E by x, y at a, b` | a list of the partial derivatives, which must share a kind | No |
| `integral of E by x from a to b` | `E`'s kind multiplied by `x`'s | Yes |
| `solve E1 == E2 by x between a and b` / `starting at v` | `x`'s kind | Yes |
| `minimise E by x between a and b`, `maximise …` | `x`'s kind: where `E` is smallest or largest | Yes |

Units divide and multiply as in calculations: the derivative of money by a percentage is
money, of money by money a plain number, of a percentage by a number a percentage. A
derivative of a plain number by money, and an integral of money over money, are problems.
A written number as one limit takes the other limit's kind.

**Matrices.**

| Operation | Kinds |
|---|---|
| `matrix { … }` | every row the same length; elements unify as list items do |
| `a + b`, `a - b` | the same size; element kinds add |
| `a * b` | columns of `a` equal rows of `b`; element kinds multiply |
| `a * v` (`v` a list) | a list |
| `a * k`, `k * a`, `a / k` | element by element |
| `determinant of m` | a number; numbers only |
| `inverse of m`, `solve m with v` | can fail (a singular matrix) |
| `transpose of m`, `row i of m`, `column j of m`, `item r, c of m`, `rows of m`, `columns of m` | |
| `dot of u and v`, `norm of v`, `cross of u and v` | lists; `cross` needs 3 items |
| `elementwise product of a and b`, `elementwise quotient of a and b` | two matrices or two lists of one size |

Sizes are checked when the program runs, and a mismatch names both sizes.

**Signals** (module `signal`): all work on lists of numbers, money or percentages.

| Phrase | Gives |
|---|---|
| `convolve a with b` | the full convolution, `count of a + count of b − 1` items, in the kind of item × item |
| `… keeping size` | the centred part, as long as `a` |
| `correlate a with b` | the cross-correlation (convolution with `b` reversed) |
| `moving average of x over n` | one average per full window: `count of x − n + 1` items |
| `exponential average of x with weight w` | s₁ = x₁, sₜ = w·xₜ + (1 − w)·sₜ₋₁; `w` above 0 and at most 1 |
| `difference of x`, `cumulative total of x` | changes (one fewer item) and running totals |
| `lag x by n` | `x` shifted by `n`; the first `n` items are `missing` |

## 20. Reading data

`read from FILE as KIND` reads a table of data (how cells are read is in
[packages.md](packages.md) §2).

| Phrase | Kind | Can fail |
|---|---|---|
| `read from f as R in C` (`R` a record) | `list of R`, its money in `C` | Yes |
| `read from f as K [in C] column "…"` (`K` one kind) | `list of K` | Yes |

- `f` must be text. When it is written out, its ending must be one Doll reads (`.csv`,
  `.tsv`, `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods`, `.db`, `.sqlite`, `.sqlite3`), and
  `sheet` goes only with spreadsheets, `table` and `query` only with databases.
- Every field of `R`, and `K` itself, must be a kind a cell can hold: a number kind,
  money, `percent`, `text`, `yes_no`, `date`, a choice, or one of these `or missing`.
- Money needs its currency: `in C` is required when `R` or `K` holds money, and a
  problem otherwise.
- `column` goes only with a single kind.
- Like a formula that can fail, reading needs `or else` or `or stop` straight away.
- A formula can't read data, and neither can a file that other files use (§17): using a
  file never runs anything.

## 21. Tables: `where`, `sorted`, `grouped by`, `each … in` and `write`

In the table, `L` is a `list of T`.

| Phrase | Kind | Notes |
|---|---|---|
| `L where c` | `list of T` | the items for which `c` is `yes`, in their order; `c` must be yes/no and can't be missing |
| `L sorted by k [descending] { then k [descending] }` | `list of T` | ascending unless `descending`; later keys break ties |
| `L sorted [descending]` | `list of T` | sorts the items themselves; `T` can't be a record |
| `L grouped by k` | `list of group` | one group per distinct `k`, in the order the values first appear |
| `each x in L` | `list of X`, where `x` is an `X` | `x` worked out for every item, in order |
| `aggregate of x in L` | as `aggregate of (each x in L)` | |
| `first of L`, `last of L` | `T or missing` | missing for an empty list |
| `g.key`, `g.items` (`g` a group) | the kind of `k`; `list of T` | |

- **Names inside.** While the condition, a key or the `each` calculation is worked
  out, `it` is the item, and when `T` is a record each of its fields is a name with the
  field's kind; for a group, `key` and `items` are. Inner phrases name their own items.
- **No hidden names.** If a field (or `it`) has the same name as a value named outside
  the phrase and the name is used inside, that is a problem: write `it.field` for the
  field, or rename the value. This includes values brought in from other files.
- **Order.** Keys of `sorted by` and `grouped by` must be numbers, money, percentages,
  text, dates, yes/no or choices, and can't be missing (give a fallback with `or else`).
  Numbers, money and percentages compare by value, text by its characters (Unicode code
  points, the same on every machine), dates by time, `no` before `yes`, and choice
  options in the order they are written. Sorting is stable: items with equal keys keep
  their order.
- **Groups.** Keys are equal when their values are: `1.5` and `1.50` share a group. A
  group's `key` is the value of the first item in it.
- **`write L to f [sheet "…" | table "…"] [column "…"];`** writes a list as a table:
  a list of records gives one column per field, named as the field and in the order the
  record declares them; a list of single values gives one column, called `value` unless
  `column` names it. Every field, or the single kind, must be one a cell can hold (§20).
  - `f` must be text; when it is written out it must end in `.csv`, `.tsv`, `.xlsx`,
    `.db`, `.sqlite` or `.sqlite3`. `sheet` goes only with `.xlsx`; a database needs
    `table`, and nothing else has tables.
  - Writing replaces the file, or in a database only that table, and makes missing
    folders. A workbook that already has other sheets is not replaced: the program stops
    and says so. A view in a database is not replaced either.
  - Nothing is ever half-written: files are written to a temporary file and then moved
    into place; a table is replaced in one transaction.
  - Values are written as `show` writes them: money with its currency's decimal places
    but without the code, percentages as `8.25%`, dates as `2026-12-03`, yes/no as `yes`
    and `no`, choices by name; missing values are empty cells. A text file is UTF-8,
    with a byte order mark only when it holds characters beyond ASCII, so Excel opens it
    correctly.
  - In Excel, numbers, percentages, dates and yes/no are real cells with formats (`0.00`,
    `0.0%`, `yyyy-mm-dd`). A number Excel can't hold exactly, beyond about 15 digits, is
    written as text so no digit is lost. In SQLite, whole numbers and yes/no are
    `INTEGER`, approximate numbers `REAL`, and decimals, money and percentages (as
    fractions) `TEXT`, which stays exact and which SQL still calculates with.
  - Reading the file back with `read from` gives the same values.
  - A formula can't write data, nor can the items of a loop that run `at the same time`,
    nor a file that other files use. If writing fails, the program stops with the
    reason.

**Text.** `text of x` is `text` for a value of any kind but a random generator,
written exactly as `show` writes it (a missing value is `missing`). `+` on two texts
joins them; text and any other kind can't be added. `add t to name` works on a text name.
Module `text` is in [library.md](library.md).

## 22. Speed: `realtime` formulas and parallel loops

**`realtime formula`** marks a formula that must always be predictably fast, for hot
trading paths. Inside it, these are problems:

| Not allowed | Instead |
|---|---|
| making a new list or matrix (`are`, `split`, `where`, `sorted`, `grouped by`, `each … in`, `aggregate of x in list`, matrix phrases, `read from`) | pass lists in as inputs; `total of`, `count of`, `largest of`, `smallest of`, `first of`, `last of` and `item … of` read them |
| dividing exact numbers, and `average of` on them (it divides) | `whole` numbers with `quotient(…)` and `remainder(…)`, or `approximate` numbers |
| exact powers (`^` on decimals) | `approximate` numbers |
| library functions on exact numbers, except `quotient`, `remainder`, `abs`, `min` and `max` | `approximate` numbers |
| calling a formula that isn't `realtime` | mark it `realtime` too |
| calculus, `solve`, `minimise`, random numbers, `median of` and the other `stats` phrases | |
| `text of` and the functions of module `text` | build text outside the formula |

**`for each x in list at the same time { … }`** may work on the items in parallel. The
result is always exactly what working through them in order gives:

- `show` output appears in list order.
- Names outside the loop can change only with `add … to` and `subtract … from`; the
  changes are made in list order after the items are done. `becomes` on such a name is a
  problem.
- A name the loop changes can't be read inside it: each item would see an unfinished value.
- A random generator named outside the loop can't be used inside it; make one per item.
- If an item stops the program, the output of every item before it is shown first, and
  the problem is the one that item has. Inside a formula, the items are done one at a
  time.

## 23. Running (`doll run` and `doll build`)

The interpreter (`crates/doll-run`) runs programs that passed the checks above. A program
made by `doll build` uses the same interpreter, so it always gives the same results.

**Native code.** When a program starts, every formula whose inputs are declared `whole`,
`approximate` or `yes_no`, and which works only with those kinds, is compiled to the
computer's own machine code (with Cranelift, `crates/doll-native`). It gives exactly the
interpreter's answers: the same overflow checks, the same IEEE operations in the same
order, and the same maths functions. When native code meets anything that would stop the
program or make a formula fail, the interpreter works that call out instead, so every
message is the same. `doll run --interpret` runs every formula in the interpreter, to
compare.

**Arithmetic**

- `decimal`, percentages and money use exact decimal arithmetic with 34 significant
  digits, like IEEE 754 decimal128. `0.1 + 0.2` is exactly `0.3`.
- **`+`, `-` and `*` on exact values never round.** A result that would need more than 34
  significant digits stops the program: "This result needs more than 34 significant
  digits, so Doll can't keep it exact." A written number with more than 34 significant
  digits is a problem before the program runs, and data with one isn't read.
- **Only `/`, `^` and library functions round**, because their results can have endless
  digits (`1 / 3`): at the 34th digit, with banker's rounding. Their results have no fixed
  number of places (§14), so they reach a value declared `with N decimals` only through an
  explicit `round`. Calculations on such a result round in the same way, so
  `(1 / 3) * 3` is `0.9999999999999999999999999999999999`, and `round … to N decimals`
  makes a value exact again.
- `whole` uses 64-bit integers; going past ±9223372036854775807 stops the program.
- `approximate` uses 64-bit binary floating point; a result that is not a number or is
  infinite stops the program.
- **Money is never silently inexact.** An amount so large that its 34 digits can't reach
  its currency's smallest unit (an amount over about 10^31 USD) would lose cents, so it
  stops the program instead. Below that, money keeps up to 34 digits, so dividing never
  loses a cent before an explicit `round`.
- An exact power needs a whole-number exponent: `x ^ 0.5` needs `approximate` numbers.

**Rounding**

| `round` mode | Halves (2.345 → 2 places) | Other remainders |
|---|---|---|
| `round` | to the even digit: 2.34 | to the nearest |
| `round half up` | away from zero: 2.35 | to the nearest |
| `round up` | away from zero: 2.35 | away from zero |
| `round down` | toward zero: 2.34 | toward zero |

Percentages round in percentage points: `round 3.456% to 2 decimals` is `3.46%`.

**`split`** shares out the currency's smallest unit (cents, or whole yen). The first parts
take any units left over, so the parts always add up to the amount:
`split 100 USD into 3` is `33.34 USD, 33.33 USD, 33.33 USD`. An amount with a smaller
fraction must be rounded first.

**`quotient` and `remainder`** divide toward zero: `quotient(-7, 2)` is `-3`.

**How `show` writes values**

| Kind | Written as |
|---|---|
| `decimal` | No trailing zeros: `3.5`, `0.3`, `1280` |
| `whole` | `42` |
| `approximate` | The shortest digits that read back as the same value: `0.1` |
| money | At least the currency's decimal places: `1280.00 EUR`, `1000 JPY`, `1.500 KWD` |
| `percent` | `8%`, `0.5%` |
| `yes_no` | `yes`, `no` |
| list | Items separated by commas |
| record | `Account with id "SB-1001", balance 10000.00 USD` |
| choice | The option's name: `active` |
| lookup | `lookup { "EUR" to 1.08; "GBP" to 1.27; }` |
| missing | `missing` |

Values in one `show` are separated by a space, and each `show` ends the line.

**Problems that stop a program**: dividing by zero, a list position outside the list, a
fraction where a whole number is needed (`2.5 as whole`, `repeat 2.5 times`), a result too
large to hold, an amount too large to keep every cent, `split` of an amount with a fraction
smaller than its currency's unit, `or stop` on a missing value or a failed formula, two
items with one key in `keyed by`, a `repeat at most … until` that reaches its limit
without an `otherwise`, a strategy `limit` of zero or less, and a backtest whose bars
aren't in time order.

## 24. Lookups and `repeat at most … until` (0.10)

**Lookups** find values by their keys. `lookup from K to V` is their kind; `K` must be
`whole`, `decimal`, `text`, `date`, `time` or a choice, and `V` can be any kind.

| Phrase | Kind | Notes |
|---|---|---|
| `lookup { k to v; … }` | `lookup from K to V` | at least one entry; every key one kind, every value one kind; the same key written twice is a problem |
| `L keyed by k` | `lookup from K to T` | `L` a `list of T`; each item under its key, in list order. Inside, names work as in `where` (§21) |
| `lookup k in t` | `V or missing` | missing when `t` has no key `k`; `k` must suit the keys |
| `keys of t`, `values of t` | `list of K`, `list of V` | in the order the entries were given |
| `count of t` | `whole` | the number of keys |

- Keys are equal when their values are: `1.5` and `1.50` are one key, as in `grouped by`.
- Two items of a list with the same key stop the program, with the key; to collect
  items that share a key, use `grouped by`.
- A lookup can't be compared with `==`, gone through with `for each … in` (go through
  its `keys of` or `values of`), or used by aggregates other than `count of` (write
  `total of values of t`).
- A formula input can be a lookup (`fees as lookup from text to percent`); money values
  take their currency from the lookup given, as lists do. `doll serve` takes a lookup as
  a JSON object from text keys to values, or a list of `[key, value]` pairs, and answers
  `{"lookup": [[key, value], …]}`; the Python package uses a `dict`.
- `show` writes `lookup { "EUR" to 1.08; "GBP" to 1.27; }`.
- A `realtime` formula can read a lookup with `lookup … in`, but can't make one.

**`repeat at most N times until c { … } [otherwise { … }]`** runs its body until `c` is
`yes`, but never more than `N` times, so every program still ends.

- `N` is a whole number of zero or more, worked out once. `c` is yes/no and can't be
  missing.
- `c` is checked before every pass, and once more after the last: if it is already
  `yes`, the body never runs.
- If the body has run `N` times and `c` is still `no`, the `otherwise` block runs. With
  no `otherwise`, the program stops: the loop didn't reach its condition.
- Something inside the body must change a value that `c` reads (with `becomes`, `add`,
  `subtract`, or by taking a random number from a generator); otherwise the condition
  would be the same on every pass, which is a problem. A condition that reads no named
  value is a problem too.
- `answer` and `fail` inside end the formula, as in other loops.

## 25. Strategies, risk limits and backtests (0.11)

These need `use market;`, which brings the records `Bar`, `Instrument`, `Position`,
`Order`, `Refusal`, `Decision`, `Fill` and `Backtest`, and the choice `Side` (`buying`,
`selling`). Their fields are in [library.md](library.md).

**`strategy name(bars as list of Bar, position as Position) { … }`** is a formula that
decides instead of answering. Its inputs are always the bars so far (oldest first) and
the position held now; it may name them as it likes.

- Inside, `buy q;` and `sell q;` place an order at the market, and `buy q at p;` and
  `sell q at p;` a limit order. `q` is a whole number and `p` is money. Orders come out
  in the order they are placed.
- `limit position to n;`, `limit order to n;` and `limit loss to m;` go at the very top,
  each at most once, written out (`100`, `5_000 USD`), never inside a block.
- Everything else follows the rules of formulas (§8): a strategy uses only its inputs
  and what it names, can't `show`, and gives the same decision for the same inputs.
  `answer` and `fail` are problems in a strategy; when there is nothing to do, it simply
  doesn't buy or sell. `buy`, `sell` and `limit` are problems outside one, and inside a
  loop that runs `at the same time`.
- Calling it, `s(bars, position)`, gives a `Decision`: the `orders` that pass its limits
  and the `refused` ones, each `Refusal` with the `order` and its `reason`.

**Limits** are checked each time the strategy decides, order by order, starting from
`position.quantity` and counting each order that passed:

| Limit | An order is refused when |
|---|---|
| any | its quantity is zero or less |
| `order` | its quantity is above the limit |
| `position` | the position after it would be beyond the limit either way, unless it makes the position smaller |
| `loss` | `position.profit` is a loss at or beyond the limit, unless it makes the position smaller |

An order makes the position smaller when it brings it closer to zero without turning
it around: selling 4 of 5 does, selling 8 of 5 doesn't. A refused order doesn't count
toward the next one. The checks are the same wherever the strategy runs, so a backtest
and live trading (through `doll serve` or the Python package) refuse the same orders.

**`backtest s over bars for instrument starting with cash`** gives a `Backtest`. `bars`
is a `list of Bar`, `instrument` an `Instrument`, `cash` money; all three in one currency.

- The bars must be in time order. For each bar but the last, the strategy decides with
  the bars up to and including it, and its orders fill on the **next** bar: a market
  order at the open; a limit buy if the low reaches its price, at the open or the limit,
  whichever is lower; a limit sell if the high reaches it, at the open or the limit,
  whichever is higher. An order that doesn't fill on that bar is cancelled. So a
  strategy never sees a bar before it has closed.
- A limit price that isn't a whole number of the instrument's `tick` doesn't fill, and
  is counted with the refused orders.
- Each fill moves `quantity × price × multiplier` of cash and pays `commission` per unit.
  `average_price` is the average price of what is held; it resets when the position is
  closed or turned around.
- The strategy is given its `Position` at the bar's close, with `profit` the gain or loss
  since the start, counting what is held at the close.
- `equity` holds the cash plus the value of the position at each close; `finish` is the
  last of them. `growth` is `profit / start`, and `drawdown` the largest fall from a
  peak of equity, as a percentage of the peak. `refused` counts the orders refused by
  limits and the limit orders off the tick.
- Everything is exact: a backtest gives the same result on every machine.

## 26. Charts, `doll repl` and notebooks (0.12)

**`chart line of a, b against x titled t to "file.svg";`** draws one or more lists as an
SVG picture, which any web browser opens. `line` can be `bars` or `points`.

- Each series is a list of numbers, percentages or money. All the series of one chart
  measure the same thing, so they share the scale up the side: numbers with numbers
  (any kind), percentages with percentages, money in one currency. Mixing them is a
  problem, found before the program runs.
- `named "…"` after a series gives its name in the legend; without it the series is
  named by its calculation as written. The legend appears when there are two or more.
- `against x` places the values along the bottom: a list of numbers, dates, times or
  text with one item for each value. Without it they go at 1, 2, 3, …. Text is spaced
  evenly in the order given, and so is everything under `bars`.
- A series shorter than the others lines up with the end, as a moving average does.
- `titled` takes text. The file must be text, and a file written out must end in
  `.svg`. It is relative to the file with the statement, like `write`, and is written
  whole or not at all.
- Like `write`, `chart` is a problem inside a formula and inside a loop that runs `at the
  same time`. The values stay exact; only their places on the picture are approximate,
  and the same values always draw the same file, byte for byte.

**`doll repl`** runs Doll one entry at a time; `doll repl file.doll` starts with a file.

- The entries kept so far make one program. Each new entry is checked with them, so it
  can use every name they made, and it is kept only if it passes and runs.
- An entry that ends with `;` or `}` is statements. Otherwise the calculation after its
  last statement is shown, and not kept: `rate is 5%;` then `1_000 USD * rate` shows
  `50.00 USD`. If that calculation can't be shown, the entry is read as a statement, so
  `rate is 5%` works too. A line that opens a `{` reads on until it is closed.
- The whole program runs again for each entry, with the earlier entries quiet: they
  show, write and draw nothing the second time. Doll programs give the same result
  every run, so their values come back as they were. Only data read from files is read
  again, and `today` and `now` are the moment of the latest run.
- A name can't be given a second value, as in any program: `:undo` forgets the last
  entry, `:clear` all of them, `:source` shows them and `:save f.doll` writes them out.
- `doll repl --json` speaks JSON lines: `{"code":"…"}` gives
  `{"output":"…","problem":null,"charts":[{"path":"…","svg":"…"}]}`, and
  `{"command":"undo"}` (or `clear`, `source`) works on the entries. The Python class
  `doll.repl.Repl` and the Jupyter kernel `doll.kernel` use it: each notebook cell is one
  entry, and its charts are shown under it.

