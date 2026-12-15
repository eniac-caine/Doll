"""Tests for the `doll` package. They run the real `doll` command: set DOLL_PATH to it,
or have it on PATH.

    python -m unittest discover -s python/tests
"""

import datetime as dt
import os
import sys
import tempfile
import types
import unittest
from decimal import Decimal

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

from doll import Doll, DollError, Money, Percent  # noqa: E402
from doll import excel  # noqa: E402

LOANS = """
choice Status is active, closed;

record Loan {
    customer as text;
    amount as money with 2 decimals;
    status as Status;
}

formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

formula owed(loans as list of Loan) {
    answer total of amount in loans where status == active;
}

formula biggest(loans as list of Loan) {
    answer first of loans sorted by amount descending;
}

formula safe_rate(rate as percent) {
    if rate < 0% {
        fail "A rate can't be negative";
    }
    answer rate / 12;
}

formula add_tenth(x as decimal) {
    answer x + 0.1;
}

formula sign(status as Status) {
    check status {
        when active { answer 1; }
        when closed { answer 0; }
    }
}

formula settle(trade_date as date, at_time as time, open as yes_no) {
    answer 2 days after trade_date;
}

formula later(t as time) {
    answer 1 second after t;
}

formula fee(region as text, fees as lookup from text to percent) {
    answer lookup region in fees or else 1%;
}

formula holidays(year as whole) {
    answer lookup { 2026-12-25 to "Christmas"; 2026-01-01 to "New Year"; };
}
"""


class DollTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory()
        cls.path = os.path.join(cls.dir.name, "loans.doll")
        with open(cls.path, "w", encoding="utf-8") as f:
            f.write(LOANS)
        cls.doll = Doll(cls.path)

    @classmethod
    def tearDownClass(cls):
        cls.doll.close()
        cls.dir.cleanup()

    def test_money_and_percentages_are_exact(self):
        p = self.doll.monthly_payment(Money("200000", "USD"), Percent("6"), 360)
        self.assertEqual(p, Money("1199.10", "USD"))
        self.assertEqual(str(p), "1199.10 USD")
        self.assertEqual(self.doll.add_tenth(Decimal("0.2")), Decimal("0.3"))
        self.assertEqual(self.doll.add_tenth(0.2), Decimal("0.3"))
        self.assertEqual(self.doll.safe_rate(Percent("6")).points, Decimal("0.5"))

    def test_records_lists_and_choices(self):
        loans = [
            {"customer": "A. Shah", "amount": Money("25000", "USD"), "status": "active"},
            {"customer": "B. Rivera", "amount": Money("1000.50", "USD"), "status": "closed"},
            {"customer": "C. Chen", "amount": Money("0.10", "USD"), "status": "active"},
        ]
        self.assertEqual(self.doll.owed(loans), Money("25000.10", "USD"))
        self.assertEqual(self.doll.biggest(loans)["customer"], "A. Shah")
        self.assertIsNone(self.doll.biggest([]))
        self.assertEqual(self.doll.sign("closed"), 0)

    def test_lookups_are_dicts(self):
        fees = {"EU": Percent("2"), "US": Percent("3")}
        self.assertEqual(self.doll.fee("US", fees), Percent("3"))
        self.assertEqual(self.doll.fee("XX", fees), Percent("1"))
        self.assertEqual(
            self.doll.holidays(2026),
            {dt.date(2026, 12, 25): "Christmas", dt.date(2026, 1, 1): "New Year"},
        )

    def test_dates_and_times(self):
        t = dt.datetime(2026, 12, 14, 9, 30, tzinfo=dt.timezone(dt.timedelta(hours=-5)))
        self.assertEqual(self.doll.settle(dt.date(2026, 12, 14), t, True), dt.date(2026, 12, 16))
        self.assertEqual(
            self.doll.later(t), dt.datetime(2026, 12, 14, 14, 30, 1, tzinfo=dt.timezone.utc)
        )
        with self.assertRaises(ValueError):
            self.doll.later(dt.datetime(2026, 12, 14, 9, 30))

    def test_failures_and_mistakes(self):
        with self.assertRaisesRegex(DollError, "can't be negative"):
            self.doll.safe_rate(Percent("-1"))
        with self.assertRaisesRegex(DollError, "an option of `Status`"):
            self.doll.sign("lost")
        with self.assertRaisesRegex(DollError, "takes 3 inputs"):
            self.doll.monthly_payment(Money("1", "USD"))
        with self.assertRaises(AttributeError):
            self.doll.no_such_formula

    def test_many_rows(self):
        out = self.doll.call_many("safe_rate", [[Percent("12")], [Percent("-5")], [Percent("1.2")]])
        self.assertEqual(out[0], Percent("1"))
        self.assertIsInstance(out[1], DollError)
        self.assertEqual(out[2], Percent("0.1"))

    def test_lists_what_it_offers(self):
        self.assertEqual(
            self.doll.formulas["monthly_payment"],
            [("loan", "money"), ("yearly_rate", "percent"), ("months", "whole")],
        )
        self.assertEqual(self.doll.inputs["sign"][0]["options"], ["active", "closed"])

    def test_a_program_with_problems(self):
        bad = os.path.join(self.dir.name, "bad.doll")
        with open(bad, "w", encoding="utf-8") as f:
            f.write("x is 10 USD + 5 EUR;\n")
        with self.assertRaisesRegex(DollError, "You can't add USD and EUR"):
            Doll(bad)


class ExcelTests(unittest.TestCase):
    """The generated module, run with a stand-in for xlwings."""

    def test_generated_functions_take_cell_values(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "loans.doll")
            with open(path, "w", encoding="utf-8") as f:
                f.write(LOANS)
            source = excel.module(path, currency="USD")
            self.assertIn("def monthly_payment(loan, yearly_rate, months):", source)
            self.assertIn("#   owed: it takes a list, a record or a lookup", source)
            self.assertIn("#   fee: it takes a list, a record or a lookup", source)

            fake = types.ModuleType("xlwings")
            fake.func = lambda f: f
            sys.modules["xlwings"] = fake
            try:
                namespace: dict = {}
                exec(compile(source, "loans_excel.py", "exec"), namespace)
                # What Excel passes: floats, Excel percentages, text, datetimes.
                self.assertEqual(namespace["monthly_payment"](200000.0, 0.06, 360.0), 1199.1)
                self.assertEqual(namespace["monthly_payment"]("200000 EUR", "6%", 360), 1199.1)
                self.assertAlmostEqual(namespace["safe_rate"](0.06), 0.005)
                self.assertEqual(namespace["add_tenth"](0.2), 0.3)
                self.assertEqual(namespace["sign"]("active"), 1)
                self.assertEqual(
                    namespace["settle"](dt.datetime(2026, 12, 14), dt.datetime(2026, 12, 14, 9, 30), True),
                    dt.date(2026, 12, 16),
                )
                self.assertTrue(namespace["safe_rate"](-0.01).startswith("#DOLL: A rate can't be negative"))
                namespace["_doll"].close()
            finally:
                del sys.modules["xlwings"]


STRATEGY = """
use market;

strategy follow(bars as list of Bar, position as Position) {
    limit position to 10;
    limit loss to 50 USD;
    latest is last of bars or stop;
    if latest.close > latest.open {
        buy 6;
    }
}
"""


class StrategyTests(unittest.TestCase):
    def test_a_strategy_decides_live_with_its_limits(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "follow.doll")
            with open(path, "w", encoding="utf-8") as f:
                f.write(STRATEGY)
            utc = dt.timezone.utc
            bars = [
                {
                    "time": dt.datetime(2026, 1, 5, 21, tzinfo=utc),
                    "open": Money("100", "USD"),
                    "high": Money("102", "USD"),
                    "low": Money("99", "USD"),
                    "close": Money("101.25", "USD"),
                    "volume": 12000,
                }
            ]

            def position(quantity, profit):
                return {
                    "quantity": quantity,
                    "average_price": Money("100", "USD"),
                    "profit": Money(profit, "USD"),
                }

            with Doll(path) as doll:
                d = doll.follow(bars, position(0, "0"))
                self.assertEqual(d["orders"], [{"side": "buying", "quantity": 6, "price": None}])
                self.assertEqual(d["refused"], [])
                d = doll.follow(bars, position(2, "-75"))
                self.assertEqual(d["orders"], [])
                self.assertIn("beyond the loss limit of 50.00 USD", d["refused"][0]["reason"])


class ReplTests(unittest.TestCase):
    def test_entries_and_charts(self):
        from doll.repl import Repl

        with tempfile.TemporaryDirectory() as d:
            with Repl(cwd=d) as doll:
                self.assertTrue(doll.run("rate is 5%;").ok)
                self.assertEqual(doll.run("1_000 USD * rate").output, "50.00 USD\n")
                bad = doll.run("rate * missing_name")
                self.assertFalse(bad.ok)
                self.assertIn("missing_name", bad.problem)
                reply = doll.run('prices are 1, 3, 2;\nchart bars of prices to "p.svg";')
                self.assertEqual(len(reply.charts), 1)
                self.assertTrue(reply.charts[0].svg.startswith("<svg"))
                self.assertTrue(os.path.exists(os.path.join(d, "p.svg")))
                self.assertIn("prices are 1, 3, 2;", doll.source())
                self.assertTrue(doll.undo())
                doll.clear()
                self.assertEqual(doll.source(), "")

    def test_kernel_spec(self):
        from doll import kernel

        spec = kernel.kernel_spec()
        self.assertEqual(spec["language"], "doll")
        self.assertEqual(spec["argv"][1:3], ["-m", "doll.kernel"])


if __name__ == "__main__":
    unittest.main()
