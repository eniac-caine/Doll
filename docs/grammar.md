# Doll grammar: version 0.11

This document defines exactly which programs version 0.11 accepts. It is the reference for
the lexer and parser. The meaning of each construct is in [DESIGN.md](DESIGN.md).

Notation: `"is"` is a literal word or symbol, `NAME` is a token kind, `[ x ]` means
optional, `{ x }` means zero or more, `( a | b )` means one of the choices.

---

## 1. Source text

- Source files are UTF-8 and end in `.doll`.
- Spaces, tabs, carriage returns and line breaks separate tokens and have no other meaning.
- `//` starts a comment that runs to the end of the line. There are no block comments.
- A byte order mark at the start of the file is ignored.

## 2. Tokens

### 2.1 Names

```
NAME = letter { letter | digit | "_" } ;
letter = "a"…"z" | "A"…"Z" ;
digit  = "0"…"9" ;
```

- Names are case-sensitive: `total` and `Total` are different names.
- A name can't start with `_` or a digit.
- A word of **exactly three capital letters** is a currency code (§2.4), not a name.
- A keyword (§2.2) can't be used as a name.

### 2.2 Keywords

Reserved words can never be names. The list includes words that later versions use,
so that programs written for 0.1 keep working:

```
add      and      answer   are      as       becomes  check    choice
convert  each     else     expect   fail     for      formula  if
is       missing  no       not      of       or       otherwise realtime
record   repeat   round    shared   show     split    starts   stop
subtract test     use      when     yes
```

**Contextual words** have a special meaning only in certain positions, and can still be
used as names everywhere else. For example, `total is 5;` is valid, and so is `total of sales`.

```
approximate at average backtest buy count decimal decimals down from half in into item
keyed keys largest limit list lookup money most over percent sell smallest starting
strategy text times to total until up value values whole with yes_no
```

### 2.3 Numbers

```
NUMBER = digits [ "." digits ] ;
digits = digit { [ "_" ] digit } ;
```

- `_` may only appear between two digits: `1_000_000` is valid, but `1__0`, `_1` and `1_` are not.
- A decimal point must have digits on both sides: `0.5` is valid, but `.5` and `5.` are not.
- Scientific notation (`1e-9`) isn't part of 0.1.
- A number may not be followed directly by a letter: `12abc` is an error, and so is
  `100USD` (write `100 USD`).
- There are no negative literals: `-5` is the `-` operator applied to `5`.

### 2.4 Percentages and currency codes

```
PERCENT  = NUMBER "%" ;        (no space before "%")
CURRENCY = "A"…"Z" "A"…"Z" "A"…"Z" ;   (exactly three capital letters)
```

- `8%` and `0.25%` are percentages. `%` anywhere else is an error.
- A money literal is a `NUMBER` followed by a `CURRENCY`: `19.99 USD`. The parser joins
  them; at least one space or tab separates them.
- The type checker validates currency codes against ISO 4217.

### 2.5 Dates

```
DATE = digit digit digit digit "-" digit digit "-" digit digit ;   (no spaces)
```

`2026-12-03` is one date token: year, month, day, in the proleptic Gregorian calendar from
0001-01-01 to 9999-12-31. A date that doesn't exist, such as `2026-02-30`, is reported with
the number of days that month has. To subtract numbers, put spaces around `-`.

```
TIME = digit digit ":" digit digit [ ":" digit digit [ "." digit { digit } ] ] ;   (no spaces; up to nine digits after the point)
```

A time of day, such as `14:30` or `14:30:05.25`, is one token. It is used only after a
date, to write a time (§5.2): `2026-12-13 14:30 UTC`.

### 2.6 Text

```
TEXT = '"' { character | escape } '"' ;
escape = "\\" ( '"' | "\\" | "n" | "t" ) ;
```

- Text can't span lines. A line break before the closing `"` is an error.
- Any other `\` sequence is an error.

### 2.7 Symbols

```
+  -  *  /  ^  (  )  {  }  ,  ;  .  >  <  >=  <=  ==  !=
```

The lexer gives a helpful error for symbols Doll doesn't use:

| Written | Message |
|---|---|
| `=` | Use `is` to name a value, `becomes` to change it, or `==` to compare. |
| `!` alone | Use `not`, or `!=` for "not equal". |
| `%` not after a number | Write the percentage directly after a number, such as `8%`. |
| `&&`, `\|\|` | Use `and` / `or`. |
| Anything else | Doll doesn't use this character. |

---

## 3. Programs and statements

```
program   = { [ "shared" ] statement } EOF ;
block     = "{" { statement } "}" ;

statement = use
          | test
          | expect
          | binding
          | list_binding
          | variable
          | reassign
          | add
          | subtract
          | if
          | check
          | repeat
          | repeat_until
          | for_each
          | formula
          | answer
          | fail
          | order
          | limit
          | record
          | choice
          | show
          | write
          | chart ;

binding      = NAME "is" expr [ decimals ] ";" ;
list_binding = NAME "are" expr { "," expr } ";" ;
variable     = NAME "starts" "at" expr [ decimals ] ";" ;
decimals     = "with" NUMBER "decimals" ;
reassign     = NAME "becomes" expr ";" ;
add          = "add" expr "to" NAME ";" ;
subtract     = "subtract" expr "from" NAME ";" ;

if       = "if" expr block { "otherwise" "if" expr block } [ "otherwise" block ] ;

check    = "check" expr "{" { when } [ "otherwise" block ] "}" ;
when     = "when" pattern { "," pattern } block ;
pattern  = expr [ "to" expr ] ;

repeat   = "repeat" expr "times" block ;
repeat_until = "repeat" "at" "most" expr "times" "until" expr block [ "otherwise" block ] ;
for_each = "for" "each" NAME ( "from" expr "to" expr
                              | "in" expr [ "at" "the" "same" "time" ] ) block ;

formula  = [ "realtime" ] "formula" NAME "(" [ param { "," param } ] ")" block
         | "strategy" NAME "(" [ param { "," param } ] ")" block ;
param    = NAME [ "as" type [ decimals ] ] ;
answer   = "answer" expr ";" ;
fail     = "fail" expr ";" ;
order    = ( "buy" | "sell" ) expr [ "at" expr ] ";" ;
limit    = "limit" ( "position" | "order" | "loss" ) "to" expr ";" ;

record   = "record" NAME "{" field { field } "}" ;
field    = NAME "as" type [ decimals ] ";" ;
choice   = "choice" NAME "is" NAME { "," NAME } ";" ;

show     = "show" expr { "," expr } ";" ;
write    = "write" expr "to" primary { write_option } ";" ;
write_option = ( "sheet" | "table" ) TEXT | "column" TEXT ;
chart    = "chart" ( "line" | "bars" | "points" ) "of" series { "," series }
           [ "against" expr ] [ "titled" expr ] "to" primary ";" ;
series   = expr [ "named" TEXT ] ;

use      = "use" TEXT [ "as" NAME ] ";"
         | "use" NAME [ "as" NAME ] ";"
         | "use" NAME [ "as" NAME ] { "," NAME [ "as" NAME ] } "from" ( TEXT | NAME ) ";" ;
test     = "test" TEXT block ;
expect   = "expect" expr ";" ;
```

In `use`, a `TEXT` is a file path, relative to the file with the `use`, and a lone `NAME`
is a standard library module (`maths`, `stats`, `random`, `finance`). `use x as y;` uses
module `x` under the name `y`; `use x as y from …;` brings in one name under another.

**Rules checked by the parser**

- `formula`, `record`, `choice`, `test` and `use` may only appear at the top level of a file, not inside a block.
- `answer` and `fail` may only appear inside a formula; `expect` only inside a test.
- `shared` goes before a formula (`shared realtime formula …` too), record, choice, or a
  value named with `is` or `are`.
- `write` starts a statement unless `is`, `are`, `starts`, `becomes`, `(`, `.` or `;`
  follows it, so `write` stays an ordinary name. Its options may come in any order, each
  at most once, and only one of `sheet` and `table`; `query` is a problem.
- `chart` starts a statement under the same rule as `write`. `line`, `bars`, `points`,
  `named`, `against` and `titled` are ordinary words that mean something only there.
- `strategy` starts a statement when a name and `(` follow it, and may only appear at
  the top level. `buy`, `sell` and `limit` start a statement under the same rule as
  `write`, so all four stay ordinary names elsewhere: `limit is 5;` is a value.
- `realtime` goes only before `formula`. `at the same time` is four ordinary words after
  the list of a `for each … in`.
- A statement whose last token is `}`, such as `a is matrix { 2, 1; 1, 3; }`, needs no `;`.
- The `NUMBER` in `with N decimals` is a whole number from 0 to 30.
- In `check`, the `otherwise` arm must come last.
- A `list_binding` with a single expression is valid when that expression produces a
  list, as in `shares are split 100 USD into 3;`.

## 4. Types

```
type      = base_type [ "or" "missing" ] ;
base_type = "decimal" | "whole" | "approximate" | "money" | "percent" | "text" | "yes_no"
          | "date" | "time" | "random"
          | "matrix" [ "of" base_type ]
          | "list" "of" base_type
          | "lookup" "from" base_type "to" base_type
          | NAME [ "." NAME ] ;
```

A `NAME` here is a record or a choice; `loans.Loan` is one from a file used with `as`. Whether it exists is checked by the type checker,
so records and choices can be used before the line that defines them.

## 5. Expressions

### 5.1 Precedence

From lowest to highest:

| Level | Operators | Associativity |
|---|---|---|
| 0 | `or else` (followed by a value), `or stop` (postfix) | left |
| 1 | `or` | left |
| 2 | `and` | left |
| 3 | `not` (prefix) | — |
| 4 | `==` `!=` `<` `>` `<=` `>=`, postfix `is missing`, `is not missing` | **none**: `a < b < c` is an error |
| 5 | `+` `-` | left |
| 6 | `*` `/` | left |
| 7 | `-` (prefix) | — |
| 8 | `^` | **right**: `2 ^ 3 ^ 2` is `2 ^ 9` |
| 9 | postfix `as type`, `.field`, call `( … )`, list phrases `where`, `sorted`, `grouped by` | left |
| 10 | primary | — |

Two consequences to note:
- `-2 ^ 2` is `-(2 ^ 2)`, which gives `-4`, as in mathematics.
- `3 as whole + 4 as whole` is `(3 as whole) + (4 as whole)`.

### 5.2 Grammar

```
expr       = or_expr ;
or_expr    = and_expr { "or" and_expr | "or" "else" and_expr | "or" "stop" } ;
and_expr   = not_expr { "and" not_expr } ;
not_expr   = "not" not_expr | comparison ;
comparison = sum [ ( "==" | "!=" | "<" | ">" | "<=" | ">=" ) sum
                 | "is" [ "not" ] "missing" ] ;
sum        = product { ( "+" | "-" ) product } ;
product    = unary { ( "*" | "/" ) unary } ;
unary      = "-" unary | power ;
power      = postfix [ "^" unary ] ;
postfix    = primary { "as" type | "." NAME | list_phrase } ;

list_phrase = "where" expr
            | "sorted" ( "by" sort_key { "then" sort_key } | [ direction ] )
            | "grouped" "by" expr
            | "keyed" "by" expr ;
sort_key    = expr [ direction ] ;
direction   = "descending" | "ascending" ;
list_operand = primary { "." NAME | list_phrase } ;

primary    = NUMBER [ CURRENCY ]
           | PERCENT
           | TEXT
           | DATE
           | DATE TIME ( CURRENCY | "in" TEXT )     (* the CURRENCY must be UTC *)
           | "yes" | "no"
           | "missing"
           | NAME
           | qualified "(" [ expr { "," expr } ] ")"
           | qualified "with" NAME or_expr { "," NAME or_expr }
           | "(" expr ")"
           | "each" expr "in" list_operand
           | phrase ;

qualified  = NAME [ "." NAME ] ;
```

- A call is a `NAME` followed directly by `( … )`. `loans.monthly_payment(…)` calls a
  formula from a file used with `as`; `loans.max_term` (a `.field` in the grammar) reads
  one of its shared values.
- A record is made with its name, `with`, and each field followed by its value:
  `Account with id "SB-1001", balance 10 USD`. `with` starts a record only when a field
  name follows it; `price with 2 decimals` is a declaration (§3).
- Inside a record, a comma followed by a name and a value continues the record. To put
  a new record in a list or `show`, wrap it in brackets: `show (Point with x 1, y 2), z;`.
- `is` inside a calculation must be followed by `missing` or `not missing`. Anything else
  is reported with a hint to write `==`.

### 5.3 Phrase operators

Some operations are written as English phrases. An operand that ends at a keyword (such as
`to`, `into` or `of`) can be a full calculation. A **final** operand is a single value
(a `primary`), and anything after the phrase applies to the whole phrase. This lets each
phrase read naturally:

```
phrase = "round" [ mode ] sum "to" NUMBER "decimals"
       | "convert" sum "to" CURRENCY "at" primary
       | "split" sum "into" primary
       | "item" sum "of" list_operand
       | aggregate "of" ( list_operand | expr "in" list_operand )
       | "value" "of" primary
       | "lookup" "{" entry { entry } "}"
       | "lookup" sum "in" list_operand
       | ( "keys" | "values" ) "of" list_operand
       | "backtest" NAME "over" expr "for" expr "starting" "with" expr
       | "text" "of" list_operand
       | ( "year" | "month" | "day" ) "of" primary
       | "days" "between" sum "and" sum
       | "seconds" "between" sum "and" sum
       | "is" "business" "day" primary
       | "random" "with" "seed" primary
       | "next" ( "normal" | "uniform" ) "from" NAME
       | calculus | matrix_phrase | signal | read ;

calculus = [ "second" ] "derivative" "of" sum "by" NAME "at" sum
         | "gradient" "of" sum "by" NAME { "," NAME } "at" sum { "," sum }
         | "integral" "of" sum "by" NAME "from" limit "to" limit [ "with" "tolerance" primary ]
         | "solve" sum "==" sum "by" NAME ( "between" sum "and" sum | "starting" "at" sum )
         | ( "minimise" | "maximise" ) sum "by" NAME "between" sum "and" sum ;
limit    = sum | "infinity" | "-" "infinity" ;

matrix_phrase = "matrix" "{" row { row } "}"
              | "matrix" "from" "rows" sum { "," sum }
              | "identity" primary | "zeros" primary "by" primary
              | ( "rows" | "columns" | "transpose" | "determinant" | "inverse" | "norm" ) "of" primary
              | ( "row" | "column" ) sum "of" primary
              | "item" sum "," sum "of" primary
              | "solve" sum "with" sum
              | ( "dot" | "cross" ) "of" sum "and" sum
              | "elementwise" ( "product" | "quotient" ) "of" sum "and" sum
              | ( "covariance" | "correlation" ) "matrix" "of" primary ;
row           = expr { "," expr } ";" ;

signal = ( "convolve" | "correlate" ) sum "with" sum [ "keeping" "size" ]
       | "moving" "average" "of" sum "over" primary
       | "exponential" "average" "of" sum "with" "weight" primary
       | ( "difference" | "cumulative" "total" ) "of" primary
       | "lag" sum "by" primary ;
```

```
read = "read" "from" primary "as" type { read_option } ;
read_option = "in" CURRENCY
            | ( "sheet" | "table" | "query" ) TEXT
            | "column" TEXT ;
```

```
entry = expr "to" expr ";" ;
```

- `lookup` starts a phrase only when `{` or a value follows it, and not `(`, `-` or a
  word that can follow a value (such as `in`, `to` or `where`), so a value named
  `lookup` still works: `lookup + 1`. Likewise `keys` and `values` start a phrase only
  before `of`, and `repeat at most` needs both words, so `repeat at times` still repeats
  a value named `at`.
- `read from` starts the phrase only when `from` follows `read`, so `read` stays an
  ordinary name. The options may come in any order; each at most once, and only one of
  `sheet`, `table` and `query`. Its meaning is in [packages.md](packages.md) §2.
- The variable after `by` is a new name, used only inside the phrase's calculation.
- In `solve a with v`, `convolve a with b`, and `exponential average of x with weight w`,
  `name with` doesn't make a record.
- The operands of these phrases extend as far as a calculation can; write brackets to
  end one sooner, such as `(derivative of x ^ 2 by x at 3) + 1`.

```

mode      = "half" "up" | "up" | "down" ;
aggregate = "total" | "average" | "largest" | "smallest" | "count" | "median"
          | "first" | "last"
          | "standard" "deviation" | "variance" | "range" | "quartiles" ;
```

**Moving a date** is written after a calculation, at the level of comparisons:

```
comparison = sum [ unit ( "after" | "before" ) sum ] [ … ] ;
unit       = "day" | "days" | "week" | "weeks" | "month" | "months" | "year" | "years"
           | "hour" | "hours" | "minute" | "minutes" | "second" | "seconds"
           | "millisecond" | "milliseconds" ;
```

So `30 days after invoice_date` and `n * 2 months before d` read as written, and
`days between a and b > 0` compares the number of days.

| You write | It means |
|---|---|
| `round price * qty * (1 + tax) to 2 decimals` | rounds the whole product |
| `round a to 2 decimals + 1` | `(round a to 2 decimals) + 1` |
| `total of sales + 5` | `(total of sales) + 5` |
| `value of price as approximate` | `(value of price) as approximate` |
| `convert 100 USD to EUR at rate * 1.01` | `(convert 100 USD to EUR at rate) * 1.01`; write `at (rate * 1.01)` if that's meant |

`largest of`, `smallest of`, `first of` and `last of` give a value that might be
missing, since an empty list has no largest or first item.

**List phrases.** `where`, `sorted` and `grouped by` come after a list, and `each … in`
before one. Their calculations (the condition, each sort key, the group key and the
`each` calculation) are worked out for every item; inside them `it` is the item and
each field of a record item can be used by its name ([types.md](types.md) §21).

- The condition of `where`, a sort key and a group key end at `or else`, `or stop`, and
  at another `where`, `sorted`, `then`, `descending`, `ascending` or `grouped`, so the
  phrases chain and a fallback applies to the whole: `first of sales where region ==
  "EU" sorted by amount descending or stop`. Brackets start a fresh calculation, where
  these words have their usual meaning: `customers where (discount or else 0%) > 1%`.
- The calculation of `each … in` ends at `in`, so it may hold `or else`.
- `aggregate of X in L` is `aggregate of (each X in L)`: `total of price * quantity in
  orders`. When no `in` follows, the operand is a `list_operand`, so `total of a + b` is
  `(total of a) + b` as before.
- The words `where`, `sorted`, `grouped`, `then`, `descending`, `ascending`, `first`,
  `last` and `it` are not reserved, so they remain ordinary names elsewhere.

| You write | It means |
|---|---|
| `total of amount in sales where region == "EU"` | `total of (each amount in (sales where region == "EU"))` |
| `count of sales where amount > 1 USD + fee` | counts the sales over `1 USD + fee` |
| `first of xs sorted or stop` | `(first of (xs sorted)) or stop` |

### 5.4 Reserved for later versions

No forms are reserved in version 0.11.

---

## 6. Example

```doll
// shop.doll
price is 19.99 USD;
quantity is 3;
tax is 8%;

total is round price * quantity * (1 + tax) to 2 decimals;

if total > 50 USD {
    show "Free shipping";
}

show "Total:", total;
```

Tokens on the `total` line:

```
NAME(total) is round NAME(price) * NAME(quantity) * ( NUMBER(1) + NAME(tax) ) to NUMBER(2) decimals ;
```

`round`, `is` and the symbols are keywords and symbols. `to` and `decimals` arrive as
`NAME` tokens; the parser recognises them because they appear inside a `round` phrase.

---

## 7. Open questions

| # | Question | Provisional answer |
|---|---|---|
| 1 | Type name for yes/no values | `yes_no` |
| 2 | How to write a list type | `list of money` |
| 3 | Non-English letters in names | ASCII only in 0.1, to avoid look-alike characters (for example Latin `a` and Cyrillic `а`); reconsider later |
| 4 | Scientific notation for `approximate` | Not in 0.1 |
