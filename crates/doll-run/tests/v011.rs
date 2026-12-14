//! Doll 0.11 end to end: strategies, their limits, backtests and ticks, loaded as a
//! program is.

use doll_load::load_text;

fn problems(src: &str) -> Vec<String> {
    load_text("main.doll", src)
        .check()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

fn has_problem(src: &str, part: &str) {
    let p = problems(src);
    assert!(
        p.iter().any(|m| m.contains(part)),
        "wanted {part:?} for {src}\ngot {p:#?}"
    );
}

fn output(src: &str) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    match doll_run::run(&loaded.program, &mut out) {
        Ok(()) => Ok(String::from_utf8(out).expect("utf-8")),
        Err(d) => Err(d.message),
    }
}

fn shows(src: &str, expected: &str) {
    assert_eq!(output(src).as_deref(), Ok(expected), "program: {src}");
}

fn stops(src: &str, part: &str) {
    match output(src) {
        Err(m) => assert!(m.contains(part), "wanted {part:?}, got {m:?}"),
        Ok(out) => panic!("expected a stop, got output {out:?}"),
    }
}

/// Four bars a day apart, and a strategy that does something different after each.
const SCRIPT: &str = "use market;
strategy script(bars as list of Bar, position as Position) {
    n is count of bars;
    if n == 1 {
        buy 2 at 99.50 USD;
        buy 1 at 99.10 USD;
    }
    if n == 2 {
        sell 5;
    }
    if n == 3 {
        buy 3 at 100.75 USD;
    }
    if n == 4 {
        buy 1;
    }
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 100 USD, high 101 USD, low 99 USD, close 100.5 USD, volume 10),
    (Bar with time 2026-01-06 21:00 UTC, open 100.5 USD, high 102 USD, low 98 USD, close 101 USD, volume 10),
    (Bar with time 2026-01-07 21:00 UTC, open 101 USD, high 101.5 USD, low 100 USD, close 100 USD, volume 10),
    (Bar with time 2026-01-08 21:00 UTC, open 100 USD, high 100 USD, low 97 USD, close 98 USD, volume 10);
future is Instrument with symbol \"F\", tick 0.25 USD, multiplier 2, commission 1 USD;
";

#[test]
fn backtests_fill_on_the_next_bar() {
    let src = format!(
        "{SCRIPT}r is backtest script over bars for future starting with 10_000 USD;
for each f in r.fills {{
    show f.time, f.side, f.quantity, f.price, f.commission;
}}
show r.equity;
show r.start, r.finish, r.profit, r.growth, r.refused;
show round r.drawdown to 4 decimals;"
    );
    // After bar 1: a limit buy at 99.50 fills on bar 2, whose low reaches it; the buy
    // at 99.10 is off the 0.25 tick and is refused. After bar 2: selling 5 turns +2
    // into -3 at bar 3's open. After bar 3: a limit buy at 100.75 fills at bar 4's
    // open of 100, the better price. Bar 4 is the last, so its order never fills.
    shows(
        &src,
        "2026-01-06T21:00:00Z buying 2 99.50 USD 2.00 USD
2026-01-07T21:00:00Z selling 5 101.00 USD 5.00 USD
2026-01-08T21:00:00Z buying 3 100.00 USD 3.00 USD
10000.00 USD, 10004.00 USD, 10005.00 USD, 10002.00 USD
10000.00 USD 10002.00 USD 2.00 USD 0.02% 1
0.03%
",
    );
}

#[test]
fn a_backtest_sees_only_closed_bars() {
    // The strategy buys when the latest close is the highest so far. Were it to see
    // the next bar, it would buy before the rise; it can only buy after it.
    let src = "use market;
strategy breakout(bars as list of Bar, position as Position) {
    latest is last of bars or stop;
    best is largest of (each close in bars) or stop;
    if latest.close == best and position.quantity == 0 {
        buy 1;
    }
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 10 USD, high 10 USD, low 9 USD, close 9 USD, volume 1),
    (Bar with time 2026-01-06 21:00 UTC, open 9 USD, high 12 USD, low 9 USD, close 12 USD, volume 1),
    (Bar with time 2026-01-07 21:00 UTC, open 12 USD, high 13 USD, low 11 USD, close 11 USD, volume 1);
i is Instrument with symbol \"X\", tick 0.01 USD, multiplier 1, commission 0 USD;
r is backtest breakout over bars for i starting with 100 USD;
show r.fills;";
    // Bar 1 is its own best close, so the buy fills at bar 2's open.
    let out = output(src).expect("runs");
    assert!(out.contains("price 9.00 USD"), "{out}");
    assert_eq!(out.matches("Fill with").count(), 1, "{out}");
}

#[test]
fn limits_refuse_orders_in_order() {
    let src = "use market;
strategy s(bars as list of Bar, position as Position) {
    limit position to 10;
    limit order to 6;
    limit loss to 100 USD;
    buy 6;
    buy 7;
    buy 6;
    sell 3;
    buy 0;
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1);
d is s(bars, Position with quantity 0, average_price 0 USD, profit 0 USD);
show count of d.orders;
for each o in d.orders {
    show o.side, o.quantity, o.price;
}
for each r in d.refused {
    show r.order.quantity, r.reason;
}";
    shows(
        src,
        "2
buying 6 missing
selling 3 missing
7 This order is for 7, above the order limit of 6.
6 This order would make the position 12, beyond the position limit of 10.
0 The quantity must be above zero, but this is 0.
",
    );
}

#[test]
fn past_the_loss_limit_only_smaller_positions() {
    let src = "use market;
strategy s(bars as list of Bar, position as Position) {
    limit loss to 100 USD;
    buy 1;
    sell 4;
    sell 5;
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1);
d is s(bars, Position with quantity 5, average_price 30 USD, profit -100 USD);
for each o in d.orders {
    show o.side, o.quantity;
}
for each r in d.refused {
    show r.reason;
}";
    // Selling 4 makes 5 into 1; selling 5 more would turn the position around.
    shows(
        src,
        "selling 4
The loss is 100.00 USD, at or beyond the loss limit of 100.00 USD: only orders that make the position smaller are allowed.
The loss is 100.00 USD, at or beyond the loss limit of 100.00 USD: only orders that make the position smaller are allowed.
",
    );
}

#[test]
fn backtest_problems_when_running() {
    stops(
        "use market;
strategy s(bars as list of Bar, position as Position) {
    buy 1;
}
bars are (Bar with time 2026-01-06 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1),
    (Bar with time 2026-01-05 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1);
i is Instrument with symbol \"X\", tick 0.01 USD, multiplier 1, commission 0 USD;
r is backtest s over bars for i starting with 100 USD;",
        "Bar 2 is at 2026-01-05T21:00:00Z, which isn't after bar 1",
    );
    stops(
        "use market;
strategy s(bars as list of Bar, position as Position) {
    limit order to 0;
    buy 1;
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1);
d is s(bars, Position with quantity 0, average_price 0 USD, profit 0 USD);",
        "A limit must be above zero, but this is 0.",
    );
}

#[test]
fn ticks() {
    shows(
        "use market;
show round_to_tick(101.13 USD, 0.25 USD), tick_below(101.13 USD, 0.25 USD), tick_above(101.13 USD, 0.25 USD);
show round_to_tick(101.125, 0.25), tick_below(-1.1, 0.25), tick_above(-1.1, 0.25), tick_above(5, 0.25);
show on_tick(101.25 USD, 0.25 USD), on_tick(101.3 USD, 0.25 USD), ticks_between(101.50 USD, 100 USD, 0.25 USD);",
        "101.25 USD 101.00 USD 101.25 USD
101 -1.25 -1 5
yes no -6
",
    );
    stops(
        "use market;\nshow ticks_between(1 USD, 1.30 USD, 0.25 USD);",
        "isn't a whole number of ticks",
    );
    stops(
        "use market;\nshow round_to_tick(1 USD, 0 USD);",
        "A tick must be above zero",
    );
}

#[test]
fn strategy_problems() {
    has_problem(
        "strategy s(bars as list of Bar, position as Position) {\n    buy 1;\n}",
        "`strategy` comes from module `market`.",
    );
    let shape = "A strategy takes two inputs: the bars so far, as a `list of Bar`, and the current `Position`.";
    has_problem(
        "use market;\nstrategy s(bars as list of Bar) {\n    buy 1;\n}",
        shape,
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    x is 1;\n    limit order to 5;\n}",
        "Limits go at the top of a strategy, before anything else.",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    if count of bars > 1 {\n        limit order to 5;\n    }\n}",
        "Limits go at the top of a strategy, not inside a block.",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    limit order to 5;\n    limit order to 6;\n}",
        "The order is already limited above.",
    );
    has_problem(
        "use market;\nn is 5;\nstrategy s(bars as list of Bar, position as Position) {\n    limit order to count of bars;\n}",
        "A limit must be written out",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    limit loss to 5;\n}",
        "The loss limit must be money",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    answer 1;\n}",
        "A strategy can't `answer`",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    buy 1.5 at 3;\n}",
        "The quantity to buy must be a whole number",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    sell 1 at 3;\n}",
        "The price to sell at must be money",
    );
    has_problem(
        "use market;\nformula f(x as whole) {\n    sell 2;\n    answer x;\n}",
        "`sell` can only be used inside a strategy.",
    );
    has_problem(
        "use market;\nlimit position to 4;",
        "`limit` can only be used at the top of a strategy.",
    );
    has_problem(
        "use market;\nstrategy s(bars as list of Bar, position as Position) {\n    buy 1;\n}\nrealtime formula f(bars as list of Bar, p as Position) {\n    d is s(bars, p);\n    answer 1;\n}",
        "`f` is realtime, so it can only use realtime formulas, and `s` isn't one.",
    );
}

#[test]
fn backtest_problems() {
    let start = "use market;
strategy s(bars as list of Bar, position as Position) {
    buy 1;
}
formula f(x as whole) {
    answer x;
}
bars are (Bar with time 2026-01-05 21:00 UTC, open 1 USD, high 1 USD, low 1 USD, close 1 USD, volume 1);
i is Instrument with symbol \"X\", tick 0.01 USD, multiplier 1, commission 0 USD;
";
    has_problem(
        &format!("{start}r is backtest f over bars for i starting with 100 USD;"),
        "`f` is a formula, not a strategy.",
    );
    has_problem(
        &format!("{start}r is backtest t over bars for i starting with 100 USD;"),
        "There's no strategy called `t`.",
    );
    has_problem(
        &format!("{start}r is backtest s over 5 for i starting with 100 USD;"),
        "A backtest runs over a list of `Bar`",
    );
    has_problem(
        &format!("{start}r is backtest s over bars for 5 starting with 100 USD;"),
        "A backtest needs an `Instrument`",
    );
    has_problem(
        &format!("{start}r is backtest s over bars for i starting with 100 EUR;"),
        "must be in one currency",
    );
    // Words that are names elsewhere stay names.
    assert!(problems("buy is 5;\nlimit is buy + 1;\nshow limit;").is_empty());
}
