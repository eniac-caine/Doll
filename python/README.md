# Doll for Python and Excel

Call the formulas of a [Doll](https://github.com/eniac-caine/Doll) program from Python,
and from Excel through xlwings, with Doll's exact money, percentages, dates and times.

```python
from doll import Doll, Money, Percent

with Doll("loans.doll") as loans:
    payment = loans.monthly_payment(Money("200000", "USD"), Percent("6"), 360)
    print(payment)                     # 1199.10 USD
    print(payment.amount)              # Decimal('1199.10')
```

## Install

The package runs the `doll` command, so install Doll first (one line, see the
[README](https://github.com/eniac-caine/Doll#install)). Then install the package from
the Doll release, until it is on PyPI:

```
pip install https://github.com/eniac-caine/Doll/releases/latest/download/doll_lang-0.12.0-py3-none-any.whl
```

The import name is `doll`. It has no dependencies (the `jupyter` extra adds Jupyter's)
and works on Python 3.9 or newer.
Use the package with the Doll version of the same number.

## Calling formulas

Every formula of the file whose inputs all declare a kind becomes a method. `formulas`
lists them; `skipped` says why others can't be called.

| Doll | Python, going in | Python, coming back |
|---|---|---|
| `decimal` | `Decimal`, `int`, `float` (read as written: `0.1`), or text | `Decimal` |
| `whole` | `int` | `int` |
| `approximate` | `float` | `float` |
| `money` | `Money("12.50", "USD")` | `Money` |
| `percent` | `Percent("8.25")` (percentage points) | `Percent`; `.fraction` is 0.0825 |
| `text`, `yes_no` | `str`, `bool` | `str`, `bool` |
| `date` | `datetime.date` | `datetime.date` |
| `time` | a `datetime` with a time zone | a `datetime` in UTC (or ISO text if it has nanoseconds) |
| a choice | the option's name, as `str` | `str` |
| a record | a `dict` of its fields | `dict` |
| `list of …` | a `list` | `list` |
| `lookup from … to …` | a `dict` from keys to values | `dict` |
| `… or missing` | `None` | `None` |

A formula that fails raises `DollError` with Doll's reason. So does an input of the
wrong kind, and a program with problems when you open it.

**Many rows at once.** `call_many` runs a formula for every row in one round trip, which
is much faster than calling it row by row:

```python
rates = loans.call_many("safe_rate", [[Percent(r)] for r in ["12", "-5", "1.2"]])
# [Percent('1'), DollError("A rate can't be negative"), Percent('0.1')]
```

With pandas, pass the columns' rows and put the answers in a new column:

```python
df["payment"] = loans.call_many(
    "monthly_payment",
    [[Money(a, "USD"), Percent(r), n] for a, r, n in zip(df.amount, df.rate, df.months)],
)
```

## Excel

With [xlwings](https://www.xlwings.org) installed and its Excel add-in set up:

```
python -m doll.excel loans.doll --currency USD > loans_excel.py
```

Import `loans_excel.py` with the xlwings add-in ("Import Functions"). Each formula that
takes single values becomes an Excel function: `=monthly_payment(200000, 6%, 360)`.

- Money arguments are numbers in the `--currency` you gave, or text such as `"12.50 EUR"`.
- Percentages are Excel percentages (6% is 0.06) or text such as `"6%"`.
- Times without a zone are read as UTC.
- Numbers are read as Excel shows them, then worked on exactly; answers come back as
  Excel numbers, dates and text. A problem shows in the cell as `#DOLL: …`.
- Formulas that take lists, records or lookups are left out, with a note in the module.

## Notebooks and the REPL

`doll.repl.Repl` runs Doll one entry at a time; each entry can use what the earlier
ones named, and a last line without `;` shows its value:

```python
from doll.repl import Repl

with Repl() as doll:
    doll.run("rate is 5%;")
    reply = doll.run("1_000 USD * rate")
    print(reply.output)                # 50.00 USD
    reply.problem                      # None, or why the entry wasn't kept
    reply.charts                       # charts it drew: .path and .svg
```

The Jupyter kernel is built on it. Install the package with the `jupyter` extra, then
tell Jupyter about the kernel once:

```
pip install "doll_lang[jupyter] @ https://github.com/eniac-caine/Doll/releases/latest/download/doll_lang-0.12.0-py3-none-any.whl"
python -m doll.kernel install            # add --sys-prefix inside a virtual environment
```

Choose "Doll" as the kernel of a notebook in JupyterLab, Jupyter Notebook or VS Code.
Each cell builds on the ones before; charts appear under the cell that drew them, and
`%undo`, `%clear` and `%source` work on the cells kept so far.

## How it works

`Doll(...)` starts `doll serve` on the file and talks to it in JSON lines (the protocol
is in `crates/doll-serve`). Numbers travel as text, so no digit is lost on the way. One
`Doll` object is one process; it is safe to share between threads, which take turns.
Close it with `close()` or a `with` block.

The `doll` command is found from `DOLL_PATH`, then `PATH`, then `~/.doll/bin`.

## Tests

```
DOLL_PATH=/path/to/doll python -m unittest discover -s python/tests
```
