# Doll packages and data (version 0.5)

This document describes packages (`doll.toml`, `doll.lock`, `doll new`, `doll add`,
`doll update`) and reading data with `read from`. The kind rules for `read from` are in
[types.md](types.md) §20, and its grammar is in [grammar.md](grammar.md) §5.3. Writing
tables back to these files with `write … to` (Doll 0.7) is in [types.md](types.md) §21.

## 1. Packages

A **package** is a folder with a `doll.toml` file:

```
loan_app/
  doll.toml     what the package is called and what it uses
  doll.lock     the exact version of every dependency (written by doll)
  main.doll     the program `doll run` runs here
  lib.doll      what other packages get with `use loan_app;`
```

```toml
[package]
name = "loan_app"
version = "0.1.0"

[dependencies]
loan_tools = { path = "../loan_tools" }
rates = { git = "https://github.com/someone/rates", tag = "v1.2.0" }
bonds = "1.4"
```

- A package name has lower-case letters, digits and `_`, and starts with a letter. It
  can't be a Doll keyword or the name of a standard library module.
- `use loan_tools;` brings in everything `lib.doll` of `loan_tools` shares, just like a
  standard library module: `use monthly_payment from loan_tools;` and
  `use loan_tools as tools;` work too.
- A package's `lib.doll` can use its own files (`use "schedule.doll";`) and its own
  dependencies. Those names aren't passed on: a program sees only what `lib.doll`
  itself shares.
- Each package sees only the dependencies in its own `doll.toml`.
- Packages are plain Doll and follow every Doll rule. `lib.doll` and the files it uses
  only define things, so using a package never runs anything and can't read data.

### Where dependencies come from

| `doll.toml` | Comes from |
|---|---|
| `x = { path = "../x" }` | a folder, relative to the package that uses it |
| `x = { git = "https://…" }` | the default branch of a Git repository |
| `x = { git = "https://…", tag = "v1.2.0" }` | a tag |
| `x = { git = "https://…", branch = "main" }` | a branch |
| `x = { git = "https://…", rev = "4f1c…" }` | one commit |
| `x = "1.2"` or `x = { version = "1.2" }` | the package registry: the newest compatible version |

Git dependencies are fetched with the `git` command and checked out in `.doll/git/` of the
package being built (`doll new` adds `.doll/` to `.gitignore`). A local folder works as a
Git URL too, relative to the package.

### `doll.lock`

`doll run`, `check`, `test` and `build` find the package around the file they are given
(or the current folder), fetch what is missing and write `doll.lock`:

```toml
version = 1

[[package]]
name = "rates"
version = "1.2.0"
source = "git+https://github.com/someone/rates?tag=v1.2.0#4f1c2e…"
```

For a Git or registry dependency the lock holds the exact commit; a registry one also
records its version and repository
(`source = "registry+https://github.com/someone/bonds?version=1.4.2#9a0c…"`), so a locked
build needs neither the registry nor its index again. Later builds use that commit, even
if the tag or branch has moved, so a build gives the same result on every machine and
every year. `doll update` moves every Git dependency to the latest commit of what it asks
for, and every registry dependency to the newest version it accepts, and rewrites the
lock. Keep `doll.lock` in version control.

### Commands

| Command | Does |
|---|---|
| `doll new loan_tools` | makes folder `loan_tools` with `doll.toml`, `lib.doll`, `main.doll` and `.gitignore` |
| `doll add bonds` | adds the newest version from the registry (`doll add bonds@1.4` for compatible versions of 1.4) |
| `doll add rates --path ../rates` | adds a folder dependency |
| `doll add rates --git <url> [--tag T \| --branch B \| --rev R]` | adds a Git dependency |
| `doll update` | moves Git dependencies to their latest commits, and registry ones to the newest compatible version |
| `doll search bonds` | looks for packages in the registry, by name and description |
| `doll publish` | shows the registry entry for this package's tagged version (`--to <folder>` writes it into a copy of the registry) |
| `doll run`, `doll check`, `doll test`, `doll build` | with no file, work on the package's `main.doll` |

`doll add` checks the dependency at once: if it isn't a package, or its name doesn't
match, `doll.toml` is left as it was. A program made by `doll build` carries every file
of every package it uses.

### The registry

The registry is an index of packages kept as a Git repository, at
https://github.com/eniac-caine/doll-registry unless `DOLL_REGISTRY` names another
repository, or a folder on this computer. Each package's code stays in its own
repository; the index holds one file per package, `packages/<name>.toml`, that says
where each version is:

```toml
name = "bonds"
description = "Bond prices, yields and durations"
repository = "https://github.com/someone/bonds"

[[versions]]
version = "1.4.2"
tag = "v1.4.2"
commit = "9a0c…"
```

- **Versions** have three numbers. `"1.4"` (or `"^1.4"`) takes the newest version from
  1.4.0 up to, but not including, 2.0.0; `"0.3"` takes 0.3.x only, and `"=1.4.2"` that
  one version, as with Cargo.
- **Fetching:** the version's tag is fetched from the package's repository like a Git
  dependency. If the tag no longer points at the commit the index recorded, or the
  `doll.toml` there has another version, Doll refuses it.
- **The index** is kept in `.doll/registry` in your home folder and brought up to date
  when a dependency isn't in `doll.lock` yet, and by `doll search` and `doll add`.
  Without a network, the copy already there is used.
- **Publishing:** put the package in a Git repository others can fetch, give it a
  `description` in `[package]`, tag the version (`git tag v1.4.2`, then push the tag),
  and run `doll publish`. It checks the package and prints the index file with the new
  version added; it becomes public when that file is merged into the registry
  repository. Published versions are never changed: to fix one, publish the next.

## 2. Reading data

```doll
choice Status is paid, open, overdue;

record Sale {
    month as date;
    region as text;
    amount as money with 2 decimals;
    discount as percent or missing;
    status as Status;
}

sales are read from "data/sales.csv" as Sale in EUR or stop;
amounts are read from "data/sales.csv" as money in EUR column "Amount" or stop;
q4 are read from "book.xlsx" as Sale in EUR sheet "Q4" or stop;
big are read from "shop.db" as Sale in EUR query "SELECT * FROM sales WHERE amount > 1000" or stop;
```

`read from FILE as KIND` gives a list: one record per row when `KIND` is a record, or one
value per row of a single column otherwise.

### Files

| Ending | Read as | Choose the part with |
|---|---|---|
| `.csv` | comma-separated text (or semicolons, when the first line has no commas) | |
| `.tsv` | tab-separated text | |
| `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods` | a spreadsheet; the first sheet unless `sheet` says | `sheet "Q4"` |
| `.db`, `.sqlite`, `.sqlite3` | an SQLite database; its only table unless `table` or `query` says | `table "sales"`, `query "SELECT …"` |

- The first line (or the first non-empty spreadsheet row) names the columns.
- A path is relative to the file that contains the phrase. A program made by
  `doll build` reads relative to the folder it is in, so it can sit next to its data.
- Databases are opened read-only, and a `query` that would change anything is refused.
- CSV files must be UTF-8 text. Quoted values may hold commas, line breaks and doubled
  quotes (`""`).

### Columns and fields

Each field takes the column with the same name. Case, spaces and punctuation don't
matter: `Customer Name`, `customer-name` and `customer_name` all fill `customer_name`.
Extra columns are ignored. A field that is `… or missing` may have no column at all; then
it is always missing. For a single kind, `column "…"` picks the column; a file with only
one column needs none.

### Cells

| Kind | A cell can be |
|---|---|
| `decimal` | `1234.5`, `1,234.50`, `-0.25`, `(12.50)` (negative, as accountants write it); read exactly, never through binary |
| `whole` | a number without a fraction |
| `approximate` | any number |
| money | a number, with or without the currency: `1,200.50`, `1200.50 USD`, `USD 1200.50`, `$1,200.50`, `(300.00)`. A different currency, such as `12 EUR` for USD money, is a problem |
| `percent` | `5%`, or a plain number as a fraction: `0.05` is 5%, as spreadsheets store it |
| `text` | anything; numbers are kept as written |
| `yes_no` | `yes`/`no`, `true`/`false`, `y`/`n`, `1`/`0`, or a spreadsheet TRUE/FALSE |
| `date` | `2026-12-03`, perhaps followed by a time, which is ignored; or a spreadsheet date |
| a choice | an option's name, matched like column names |
| `… or missing` | as above, or an empty cell, which is `missing` |

- Spreadsheet numbers are read with the 15 significant digits a spreadsheet shows, so a
  cell showing `0.3` reads as exactly `0.3`.
- A field with `with N decimals` takes a value with at most `N` places, and keeps exactly
  `N`.
- An empty cell for a field that can't be missing is a problem.

### When reading fails

Reading can fail: the file may not exist, or a cell may not fit its field. So the phrase
needs `or stop` or `or else`, like a formula that can fail. The reason names the file,
the row and the column:

```
The data can't be read. data/sales.csv, row 4, column `Amount`: "12x" isn't an amount.
```

Rows are numbered as people see them: in a CSV file, the line where the row starts; in a
spreadsheet, the row number; in a query, the position in the results.
