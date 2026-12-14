"""Call Doll formulas from Python.

    from doll import Doll, Money, Percent

    with Doll("loans.doll") as loans:
        payment = loans.monthly_payment(Money("200000", "USD"), Percent("6"), 360)
        print(payment)                      # 1199.10 USD

Doll runs as a separate process (`doll serve`), so the `doll` command must be
installed. Every number travels as exact text, so money and decimals never pass
through binary floating point.
"""

from __future__ import annotations

import datetime as _dt
import json
import os
import shutil
import subprocess
import threading
from dataclasses import dataclass
from decimal import Decimal
from typing import Any, Iterable, Sequence

__all__ = ["Doll", "DollError", "Money", "Percent", "find_doll", "PROTOCOL"]
__version__ = "0.10.0"

#: The version of the `doll serve` protocol this package speaks.
PROTOCOL = 1


class DollError(Exception):
    """A problem Doll reported: a formula that failed, an input of the wrong kind, or a
    program with problems. The message is Doll's own."""


def _decimal(x: Any) -> Decimal:
    if isinstance(x, Decimal):
        return x
    if isinstance(x, bool):
        raise TypeError("yes/no isn't a number")
    if isinstance(x, int):
        return Decimal(x)
    if isinstance(x, float):
        # The shortest text that gives this float back: 0.1, not 0.1000000000000000055…
        return Decimal(repr(x))
    if isinstance(x, str):
        return Decimal(x.strip())
    raise TypeError(f"{x!r} isn't a number")


def _plain(d: Decimal) -> str:
    """A decimal as plain digits, never with an exponent."""
    return format(d, "f")


@dataclass(frozen=True)
class Money:
    """An amount in a currency, exactly: `Money("12.50", "USD")`."""

    amount: Decimal
    currency: str

    def __init__(self, amount: Any, currency: str):
        code = str(currency).strip()
        if len(code) != 3 or not code.isalpha() or not code.isupper():
            raise ValueError(f"{currency!r} isn't a currency code such as 'USD'")
        object.__setattr__(self, "amount", _decimal(amount))
        object.__setattr__(self, "currency", code)

    def __str__(self) -> str:
        return f"{_plain(self.amount)} {self.currency}"


@dataclass(frozen=True)
class Percent:
    """A percentage, by its percentage points: `Percent("8.25")` is 8.25%."""

    points: Decimal

    def __init__(self, points: Any):
        object.__setattr__(self, "points", _decimal(points))

    @property
    def fraction(self) -> Decimal:
        """8.25% as 0.0825."""
        return self.points / 100

    def __str__(self) -> str:
        return f"{_plain(self.points)}%"


def _encode(v: Any) -> Any:
    """A Python value as a `doll serve` input."""
    if v is None:
        return None
    if isinstance(v, bool):
        return v
    if isinstance(v, Money):
        return {"money": _plain(v.amount), "currency": v.currency}
    if isinstance(v, Percent):
        return {"percent": _plain(v.points)}
    if isinstance(v, Decimal):
        return {"decimal": _plain(v)}
    if isinstance(v, (int, float, str)):
        return v
    if isinstance(v, _dt.datetime):
        if v.tzinfo is None or v.utcoffset() is None:
            raise ValueError(
                f"{v!r} has no time zone; give it one, such as datetime(..., tzinfo=timezone.utc)"
            )
        return {"time": v.isoformat()}
    if isinstance(v, _dt.date):
        return {"date": v.isoformat()}
    if isinstance(v, dict):
        # A record's fields, or a lookup's keys: the kind Doll expects says which.
        return {_key(k): _encode(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [_encode(x) for x in v]
    raise TypeError(f"Doll can't take {type(v).__name__} values such as {v!r}")


def _key(k: Any) -> str:
    """A dict key as JSON object keys must be: text."""
    if isinstance(k, (_dt.date, _dt.datetime)):
        return _encode(k)["time" if isinstance(k, _dt.datetime) else "date"]
    if isinstance(k, Decimal):
        return _plain(k)
    return str(k)


def _time(text: str) -> Any:
    """A Doll time as an aware datetime in UTC, or as its ISO text when it has more
    than microsecond precision (a datetime would lose digits)."""
    body = text[:-1] if text.endswith("Z") else text
    if "." in body and len(body.split(".", 1)[1]) > 6:
        return text
    return _dt.datetime.fromisoformat(body).replace(tzinfo=_dt.timezone.utc)


def _decode(j: Any) -> Any:
    """A `doll serve` answer as a Python value."""
    if not isinstance(j, dict):
        raise DollError(f"Doll answered with something this package doesn't know: {j!r}")
    if "money" in j:
        return Money(j["money"], j["currency"])
    if "decimal" in j:
        return Decimal(j["decimal"])
    if "percent" in j:
        return Percent(j["percent"])
    if "whole" in j:
        return int(j["whole"])
    if "approximate" in j:
        return float(j["approximate"])
    if "text" in j:
        return j["text"]
    if "yes_no" in j:
        return bool(j["yes_no"])
    if "date" in j:
        return _dt.date.fromisoformat(j["date"])
    if "time" in j:
        return _time(j["time"])
    if "choice" in j:
        return j["choice"]
    if "list" in j:
        return [_decode(x) for x in j["list"]]
    if "lookup" in j:
        return {_decode(k): _decode(v) for k, v in j["lookup"]}
    if "record" in j:
        return {k: _decode(x) for k, x in j["fields"].items()}
    if "matrix" in j:
        return [[_decode(x) for x in row] for row in j["matrix"]]
    if "missing" in j:
        return None
    raise DollError(f"Doll answered with something this package doesn't know: {j!r}")


def find_doll() -> str:
    """The `doll` command: $DOLL_PATH, then PATH, then where the installers put it."""
    named = os.environ.get("DOLL_PATH")
    if named:
        return named
    found = shutil.which("doll")
    if found:
        return found
    home = os.path.join(os.path.expanduser("~"), ".doll", "bin")
    for name in ("doll.exe", "doll"):
        path = os.path.join(home, name)
        if os.path.isfile(path):
            return path
    raise DollError(
        "The doll command isn't installed. Install it from https://github.com/eniac-caine/Doll "
        "(one line in a terminal), or set DOLL_PATH to it."
    )


class Doll:
    """A Doll program whose formulas Python can call.

    Every formula of the file whose inputs all declare a kind becomes a method:
    `Doll("loans.doll").monthly_payment(...)`. `formulas` lists them.
    """

    def __init__(self, path: str | os.PathLike, doll: str | None = None):
        command = doll or find_doll()
        try:
            self._proc = subprocess.Popen(
                [command, "serve", os.fspath(path)],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                bufsize=1,
            )
        except OSError as e:
            raise DollError(f"Can't start {command}: {e}") from e
        self._lock = threading.Lock()
        self._next = 0
        first = self._proc.stdout.readline() if self._proc.stdout else ""
        if not first:
            err = self._proc.stderr.read() if self._proc.stderr else ""
            self.close()
            raise DollError(
                err.strip() or f"{command} stopped without saying why; is it Doll 0.9 or newer?"
            )
        offer = json.loads(first)
        if "error" in offer:
            self.close()
            raise DollError(offer["error"])
        if offer.get("protocol") != PROTOCOL:
            self.close()
            raise DollError(
                f"This package speaks protocol {PROTOCOL}, but {command} (Doll {offer.get('doll')}) "
                f"speaks {offer.get('protocol')}; use matching versions."
            )
        #: The Doll version serving the program.
        self.version: str = offer.get("doll", "")
        #: Each formula and its inputs: {"monthly_payment": [("loan", "money"), ...]}.
        self.formulas: dict[str, list[tuple[str, str]]] = {
            f["name"]: [(i["name"], i["kind"]) for i in f["inputs"]] for f in offer["formulas"]
        }
        #: Each formula's inputs as Doll describes them, with a choice's `options`.
        self.inputs: dict[str, list[dict]] = {f["name"]: f["inputs"] for f in offer["formulas"]}
        #: Formulas that can't be called, with the reason.
        self.skipped: dict[str, str] = {s["name"]: s["reason"] for s in offer.get("skipped", [])}

    def _request(self, message: dict) -> dict:
        with self._lock:
            if self._proc.poll() is not None or not self._proc.stdin or not self._proc.stdout:
                raise DollError("The Doll process has stopped.")
            self._next += 1
            message = {"id": self._next, **message}
            self._proc.stdin.write(json.dumps(message) + "\n")
            self._proc.stdin.flush()
            line = self._proc.stdout.readline()
        if not line:
            raise DollError("The Doll process stopped while answering.")
        return json.loads(line)

    def call(self, formula: str, *args: Any) -> Any:
        """Calls `formula` with `args`. A formula that fails raises DollError."""
        reply = self._request({"call": formula, "args": [_encode(a) for a in args]})
        if "error" in reply:
            raise DollError(reply["error"])
        return _decode(reply["value"])

    def call_many(self, formula: str, rows: Iterable[Sequence[Any]]) -> list[Any]:
        """Calls `formula` once per row, in one round trip. A row whose call fails gives a
        DollError in its place instead of stopping the others."""
        reply = self._request(
            {"call": formula, "rows": [[_encode(a) for a in row] for row in rows]}
        )
        if "error" in reply:
            raise DollError(reply["error"])
        return [
            DollError(v["error"]) if isinstance(v, dict) and set(v) == {"error"} else _decode(v)
            for v in reply["values"]
        ]

    def __getattr__(self, name: str) -> Any:
        if name.startswith("_") or name not in self.__dict__.get("formulas", {}):
            skipped = self.__dict__.get("skipped", {})
            if name in skipped:
                raise AttributeError(f"`{name}` can't be called from Python: {skipped[name]}")
            raise AttributeError(name)
        return lambda *args: self.call(name, *args)

    def close(self) -> None:
        """Stops the Doll process."""
        proc = self.__dict__.get("_proc")
        if not proc:
            return
        if proc.stdin and not proc.stdin.closed:
            proc.stdin.close()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        for pipe in (proc.stdout, proc.stderr):
            if pipe and not pipe.closed:
                pipe.close()

    def __enter__(self) -> "Doll":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def __del__(self) -> None:
        try:
            self.close()
        except Exception:
            pass
