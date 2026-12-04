# Doll 0.1 type and run-time rules

These are the rules the type checker (`crates/doll-types`) enforces. `doll check` runs
them once a program parses. The design behind them is in [DESIGN.md](DESIGN.md) §4–10.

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
- Every way through a formula must end with `answer`, and every answer has the same kind
  (whole and decimal answers give a `decimal`). Lines after an `answer` are a problem.
- Inputs with a declared kind are checked where the formula is used. All `money` inputs
  of one formula share a currency, and the answer is in that currency.
- Inputs without a declared kind take the kind of whatever is passed in, and the formula
  body is checked again for those kinds.

## 9. `check`

Patterns must be comparable with the value being checked; ranges (`a to b`) need numbers,
money or percentages. A `check` needs `otherwise` unless its cases cover every value,
which in 0.1 is only `when yes` and `when no` on a yes/no value.

## 10. Running (`doll run`)

The interpreter (`crates/doll-run`) runs programs that passed the checks above.

**Arithmetic**

- `decimal` and money use exact decimal arithmetic with 34 significant digits, like IEEE 754
  decimal128. `0.1 + 0.2` is exactly `0.3`. Results longer than 34 digits, such as `1 / 3`,
  are rounded at the 34th digit with banker's rounding.
- `whole` uses 64-bit integers; going past ±9223372036854775807 stops the program.
- `approximate` uses 64-bit binary floating point; a result that is not a number or is
  infinite stops the program.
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

Values in one `show` are separated by a space, and each `show` ends the line.

**Problems that stop a program**: dividing by zero, a list position outside the list, a
fraction where a whole number is needed (`2.5 as whole`, `repeat 2.5 times`), a result too
large to hold, and `split` of an amount with a fraction smaller than its currency's unit.
