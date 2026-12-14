"""Doll formulas as Excel functions, through xlwings.

    python -m doll.excel loans.doll --currency USD > loans_excel.py

writes an xlwings module: each Doll formula whose inputs are single values (numbers,
money, percentages, text, yes/no, dates, times, choices) becomes an Excel function of
the same name. Import the module with the xlwings add-in ("Import Functions"), then in
a cell: `=monthly_payment(200000, 6%, 360)`.

Excel holds numbers in binary and has no currencies or time zones, so:
  - money arguments are numbers in the currency given with `--currency`, or text such as
    "12.50 USD"; money answers come back as numbers;
  - percentages are Excel percentages (6% is 0.06), or text such as "6%";
  - times without a zone are read as UTC; times come back in UTC;
  - every number is read the way Excel shows it (0.1, not 0.1000000000000000055…), and
    Doll works on it exactly.
Lists, records and lookups can't come from a cell, so formulas that take them are left out, with
a note in the module.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import os
import sys
from decimal import Decimal
from typing import Any

from . import Doll, DollError, Money, Percent, _decimal, _plain

SINGLE_KINDS = {"decimal", "whole", "approximate", "money", "percent", "text", "yes_no", "date", "time"}


# ----- arguments from cells -----


def number(x: Any) -> Decimal:
    if x is None or x == "":
        raise DollError("A cell is empty, but a number is needed.")
    return _decimal(x)


def whole(x: Any) -> int:
    d = number(x)
    if d != d.to_integral_value():
        raise DollError(f"{_plain(d)} isn't a whole number.")
    return int(d)


def money(x: Any, currency: str | None) -> Money:
    if isinstance(x, str) and len(x.split()) == 2:
        amount, code = x.split()
        return Money(amount, code)
    if not currency:
        raise DollError(
            "This needs an amount with its currency, such as \"12.50 USD\", "
            "or make the module with --currency USD."
        )
    return Money(number(x), currency)


def percent(x: Any) -> Percent:
    if isinstance(x, str) and x.strip().endswith("%"):
        return Percent(x.strip()[:-1])
    # Excel keeps 6% as 0.06.
    return Percent(number(x) * 100)


def date(x: Any) -> _dt.date:
    if isinstance(x, _dt.datetime):
        return x.date()
    if isinstance(x, _dt.date):
        return x
    if isinstance(x, str):
        return _dt.date.fromisoformat(x.strip())
    raise DollError(f"{x!r} isn't a date.")


def time(x: Any) -> _dt.datetime:
    if isinstance(x, str):
        x = _dt.datetime.fromisoformat(x.strip().replace("Z", "+00:00"))
    if isinstance(x, _dt.datetime):
        return x if x.tzinfo else x.replace(tzinfo=_dt.timezone.utc)
    raise DollError(f"{x!r} isn't a time.")


def yes_no(x: Any) -> bool:
    if isinstance(x, bool):
        return x
    if isinstance(x, str) and x.strip().lower() in ("yes", "no", "true", "false"):
        return x.strip().lower() in ("yes", "true")
    raise DollError(f"{x!r} isn't yes or no.")


def text(x: Any) -> str:
    if isinstance(x, float) and x.is_integer():
        return str(int(x))
    return "" if x is None else str(x)


# ----- answers for cells -----


def to_excel(v: Any) -> Any:
    """A Doll answer as something a cell can show."""
    if isinstance(v, Money):
        return float(v.amount)
    if isinstance(v, Percent):
        return float(v.fraction)
    if isinstance(v, Decimal):
        return float(v)
    if isinstance(v, _dt.datetime):
        return v.astimezone(_dt.timezone.utc).replace(tzinfo=None)
    if v is None:
        return ""
    if isinstance(v, list):
        return [[to_excel(x)] for x in v]
    if isinstance(v, dict):
        return [[to_excel(x) for x in v.values()]]
    return v


def call(doll: Doll, formula: str, *args: Any) -> Any:
    """Calls a formula for a cell: a problem shows in the cell as text."""
    try:
        return to_excel(doll.call(formula, *args))
    except (DollError, ValueError, TypeError) as e:
        return f"#DOLL: {e}"


# ----- the module -----


def module(path: str, currency: str | None = None) -> str:
    """The text of an xlwings module for the Doll program at `path`."""
    full = os.path.abspath(path)
    with Doll(full) as d:
        formulas = d.formulas
        described = d.inputs
        skipped = dict(d.skipped)
    lines = [
        f"# Excel functions for {os.path.basename(full)}, made by `python -m doll.excel`.",
        "# Import this module with the xlwings add-in; make it again when the Doll file changes.",
        "",
        "import xlwings as xw",
        "",
        "from doll import Doll",
        "from doll import excel as _x",
        "",
        f"_doll = Doll({full!r})",
        f"_currency = {currency!r}",
    ]
    for name, inputs in formulas.items():
        is_choice = {i["name"]: "options" in i for i in described[name]}
        if not all(k in SINGLE_KINDS or is_choice[n] for n, k in inputs):
            skipped[name] = "it takes a list, a record or a lookup, which a cell can't hold"
            continue
        params = ", ".join(n for n, _ in inputs)
        converted = []
        for n, k in inputs:
            if k == "money":
                converted.append(f"_x.money({n}, _currency)")
            elif k in SINGLE_KINDS and k not in ("approximate", "decimal"):
                converted.append(f"_x.{k}({n})")
            elif k in ("decimal", "approximate"):
                converted.append(f"_x.number({n})" if k == "decimal" else f"float(_x.number({n}))")
            else:
                converted.append(f"_x.text({n})")  # an option of a choice, by name
        args = "".join(f", {c}" for c in converted)
        docs = "; ".join(f"{n}: {k}" for n, k in inputs)
        lines += [
            "",
            "",
            "@xw.func",
            f"def {name}({params}):",
            f'    """{docs}"""',
            f"    return _x.call(_doll, {name!r}{args})",
        ]
    if skipped:
        lines += ["", "", "# Left out:"]
        lines += [f"#   {n}: {why}" for n, why in skipped.items()]
    return "\n".join(lines) + "\n"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m doll.excel",
        description="Write an xlwings module that makes a Doll file's formulas Excel functions.",
    )
    parser.add_argument("file", help="the .doll file")
    parser.add_argument("--currency", help="the currency of money given as plain numbers, such as USD")
    args = parser.parse_args(argv)
    try:
        sys.stdout.write(module(args.file, args.currency))
    except DollError as e:
        sys.stderr.write(f"{e}\n")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
