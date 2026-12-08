//! Doll 0.3 end to end: dates, modules, tests, and the standard library.

use doll_load::{MemoryFiles, load, load_text, normalise};

/// Loads, checks and runs a program, giving what it shows or the problem that stopped it.
fn output(src: &str) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {:#?}", problems);
    let mut out = Vec::new();
    match doll_run::run(&loaded.program, &mut out) {
        Ok(()) => Ok(String::from_utf8(out).expect("utf-8")),
        Err(d) => Err(d.message),
    }
}

fn shows(src: &str, expected: &str) {
    assert_eq!(output(src).as_deref(), Ok(expected), "program: {src}");
}

fn stops(src: &str, needle: &str) {
    match output(src) {
        Ok(out) => panic!("expected a problem, but it showed {out:?}"),
        Err(message) => assert!(message.contains(needle), "{message:?} lacks {needle:?}"),
    }
}

/// The first line of output, as a number.
fn number(src: &str) -> f64 {
    let out = output(src).expect("runs");
    let first = out.lines().next().unwrap_or("");
    let digits: String = first
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches('%')
        .to_string();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("{first:?} isn't a number"))
}

fn close(src: &str, expected: f64, tolerance: f64) {
    let got = number(src);
    assert!(
        (got - expected).abs() <= tolerance,
        "{src}\ngave {got}, expected {expected}"
    );
}

#[test]
fn dates() {
    shows(
        "invoice_date is 2026-12-03;
        due_date is 30 days after invoice_date;
        paid_on is 2027-01-15;
        late is days between due_date and paid_on;
        show due_date, late;
        if late > 0 { show \"Paid\", late, \"days late\"; }",
        "2027-01-02 13\nPaid 13 days late\n",
    );
    shows(
        "d is 2024-01-31; show 1 month after d, 1 year after d, 2 weeks before d;",
        "2024-02-29 2025-01-31 2024-01-17\n",
    );
    shows(
        "d is 2026-12-05; show is business day d, is business day 2026-12-07;
        show year of d, month of d, day of d;",
        "no yes\n2026 12 5\n",
    );
    shows(
        "ds are 2026-03-01, 2025-12-31, 2026-01-15; show largest of ds or else 2000-01-01;
        check 2026-02-10 { when 2026-01-01 to 2026-06-30 { show \"first half\"; } otherwise { show \"second half\"; } }",
        "2026-03-01\nfirst half\n",
    );
    stops(
        "d is 9999-12-31; show 1 day after d;",
        "outside the years 0001 to 9999",
    );
}

#[test]
fn constants_and_basic_maths() {
    shows("show pi;", "3.141592653589793238462643383279503\n");
    shows("show e;", "2.718281828459045235360287471352662\n");
    shows(
        "show sqrt(16), sqrt(2), abs(-5 USD), power(2, 10);",
        "4 1.414213562373095048801688724209698 5.00 USD 1024\n",
    );
    shows("show 2 ^ 0.5;", "1.414213562373095048801688724209698\n");
    shows(
        "show max(3, 7, 5), min(2 USD, 1 USD), max(1 as whole, 2);",
        "7 1.00 USD 2\n",
    );
    shows("show sqrt(-1) or else 0;", "0\n");
    stops("show sqrt(-1);", "`sqrt` needs a number of zero or more");
    stops(
        "show log(0) or stop;",
        "A logarithm needs a number above zero",
    );
    shows(
        "v is 0.25 as approximate; show sqrt(v), exp(0 as approximate);",
        "0.5 1\n",
    );
    shows("e is 5; show e;", "5\n");
}

#[test]
fn maths_module() {
    shows(
        "use maths;
        show sqrt(3 ^ 2 + 4 ^ 2);
        show atan2(1, 1);
        show sin(pi / 6);
        show degrees(atan2(1, 1));",
        "5\n0.7853981633974483096156608458198757\n0.5\n45\n",
    );
    shows(
        "use maths; show factorial(10), choose(10, 3), gcd(12, 18), lcm(4, 6);",
        "3628800 120 6 12\n",
    );
    shows(
        "use maths; show floor(-2.5), ceiling(-2.5), truncate(-2.5), sign(-3), cbrt(27), root(16, 4), log10(1000), log2(8);",
        "-3 -2 -2 -1 3 2 3 3\n",
    );
    close(
        "use maths; show normal_cdf(1.96);",
        0.9750021048517795,
        1e-15,
    );
    close(
        "use maths; show inverse_normal_cdf(0.975);",
        1.959963984540054,
        1e-14,
    );
    close("use maths; show math_gamma(5);", 24.0, 1e-12);
    close(
        "use maths; x is 0.5 as approximate; show sin(x);",
        0.479425538604203,
        1e-15,
    );
    shows("use maths; show asin(2) or else -1;", "-1\n");
    stops(
        "use maths; show acosh(0.5);",
        "`acosh` needs a number of 1 or more",
    );
}

#[test]
fn stats_module() {
    let data = "use stats; xs are 2, 4, 4, 4, 5, 5, 7, 9;\n";
    shows(&format!("{data}show median of xs, range of xs;"), "4.5 7\n");
    close(
        &format!("{data}show standard deviation of xs;"),
        2.138089935299395,
        1e-14,
    );
    close(
        &format!("{data}show variance of xs;"),
        4.571428571428571,
        1e-14,
    );
    shows(&format!("{data}show quartiles of xs;"), "4, 4.5, 5.5\n");
    shows(&format!("{data}show percentile(xs, 90%);"), "7.6\n");
    shows(
        "use stats; sales are 100 EUR, 300 EUR, 200 EUR; show median of sales, standard deviation of sales;",
        "200.00 EUR 100.00 EUR\n",
    );
    shows(
        "use stats;
        xs are 1, 2, 3, 4, 5;
        ys are 2, 4, 6, 8, 10;
        r is regression(xs, ys);
        show r.slope, r.intercept, r.r_squared, correlation(xs, ys), covariance(xs, ys);",
        "2 0 1 1 5\n",
    );
    close("use stats; show t_cdf(2, 10);", 0.963306, 1e-6);
    close("use stats; show chi_square_cdf(3.84, 1);", 0.94996, 1e-5);
    stops(
        "use stats; xs are 1, 1; show zscore(1, xs);",
        "aren't all the same",
    );
}

#[test]
fn random_module() {
    let program = "use random;
        rng starts at random with seed 42;
        a is next normal from rng;
        b is next uniform from rng;
        show a, b;";
    let first = output(program).unwrap();
    let second = output(program).unwrap();
    assert_eq!(first, second, "the same seed gives the same numbers");
    shows(
        "use random;
        formula average_draw(n as whole) {
            rng starts at random with seed 7;
            sum starts at 0 as approximate;
            repeat n times { add next uniform from rng to sum; }
            answer sum / (n as approximate);
        }
        show round average_draw(10_000) as decimal to 1 decimals;",
        "0.5\n",
    );
}

#[test]
fn finance_module() {
    shows(
        "use finance; show round pmt(6% / 12, 360, 200_000 USD) to 2 decimals;",
        "1199.10 USD\n",
    );
    shows(
        "use finance; show round fv(5%, 10, 100 USD) to 2 decimals, round pv(5%, 10, 100 USD) to 2 decimals, compound(1000 USD, 10%, 2);",
        "1257.79 USD 772.17 USD 1210.00 USD
",
    );
    shows(
        "use finance; flows are -1000 USD, 300 USD, 400 USD, 500 USD;
        show round npv(10%, flows) to 2 decimals;
        r is irr(flows) or stop;
        show round r to 2 decimals;",
        "-21.04 USD\n8.9%\n",
    );
    shows(
        "use finance; flows are 100 USD, 200 USD; show irr(flows) or else 0%;",
        "0%\n",
    );
    shows(
        "use finance; show round bond_price(1000 USD, 5%, 5%, 10, 2) to 2 decimals, round bond_price(1000 USD, 5%, 6%, 10, 2) to 2 decimals;",
        "1000.00 USD 925.61 USD\n",
    );
    shows(
        "use finance; y is bond_yield(925.61 USD, 1000 USD, 5%, 10, 2) or stop; show round y to 2 decimals;",
        "6%\n",
    );
    close(
        "use finance; show duration(1000 USD, 5%, 5%, 10, 2);",
        7.9894,
        1e-4,
    );
    shows(
        "use finance; show round black_scholes(call, 100 USD, 100 USD, 5%, 20%, 1) to 2 decimals, round black_scholes(put, 100 USD, 100 USD, 5%, 20%, 1) to 2 decimals;",
        "10.45 USD 5.57 USD\n",
    );
    close(
        "use finance; show delta(call, 100 USD, 100 USD, 5%, 20%, 1);",
        0.636831,
        1e-6,
    );
    shows(
        "use finance; v is implied_volatility(call, 10.45 USD, 100 USD, 100 USD, 5%, 1) or stop; show round v to 1 decimals;",
        "20%\n",
    );
    shows(
        "use finance; prices are 100 USD, 110 USD, 99 USD, 120 USD;
        show returns(prices); show drawdown(prices);",
        "10%, -10%, 21.2121212121212121212121212121212%\n10%\n",
    );
    shows(
        "use finance; d1 is 2026-01-01; d2 is 2026-07-02;
        show round accrued_interest(1000 USD, 5%, d1, d2) to 2 decimals;",
        "24.93 USD\n",
    );
}

#[test]
fn amortisation_adds_up() {
    shows(
        "use finance;
        plan are amortisation(1000 USD, 1%, 3);
        for each row in plan { show row.number, row.payment, row.interest, row.principal, row.balance; }",
        "1 340.02 USD 10.00 USD 330.02 USD 669.98 USD\n\
         2 340.02 USD 6.70 USD 333.32 USD 336.66 USD\n\
         3 340.03 USD 3.37 USD 336.66 USD 0.00 USD\n",
    );
}

#[test]
fn modules_run_together() {
    let mut files = MemoryFiles::default();
    files.files.insert(
        normalise("main.doll"),
        "use \"lib/loans.doll\" as loans;
        home is loans.Loan with amount 200_000 USD, yearly_rate 6%, months 360;
        show loans.monthly_payment(home), loans.max_term, loans.open;"
            .into(),
    );
    files.files.insert(
        normalise("lib/loans.doll"),
        "shared record Loan { amount as money; yearly_rate as percent; months as whole; }
        shared formula monthly_payment(loan as Loan) {
            r is monthly_rate(loan.yearly_rate);
            growth is (1 + r) ^ loan.months;
            answer round loan.amount * r * growth / (growth - 1) to 2 decimals;
        }
        formula monthly_rate(yearly as percent) { answer yearly / 12; }
        shared max_term is 480 as whole;
        shared choice Status is open, closed;"
            .into(),
    );
    let loaded = load("main.doll", &files).unwrap();
    assert!(loaded.check().is_empty(), "{:?}", loaded.check());
    let mut out = Vec::new();
    doll_run::run(&loaded.program, &mut out).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), "1199.10 USD 480 open\n");
}

#[test]
fn tests_run_and_report() {
    let loaded = load_text(
        "loan.doll",
        "formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
            r is yearly_rate / 12;
            growth is (1 + r) ^ months;
            answer round loan * r * growth / (growth - 1) to 2 decimals;
        }
        payment is monthly_payment(200_000 USD, 6%, 360);
        show payment;
        test \"matches the bank's figure\" {
            expect payment == 1199.10 USD;
        }
        test \"a wrong figure is caught\" {
            expect monthly_payment(100_000 USD, 6%, 360) == 600 USD;
        }
        test \"tests start fresh\" {
            x starts at 1;
            x becomes 2;
            expect x == 2;
        }",
    );
    assert!(loaded.check().is_empty(), "{:?}", loaded.check());
    let results = doll_run::run_tests(&loaded.program).unwrap();
    assert_eq!(results.len(), 3);
    assert!(results[0].problem.is_none());
    let failure = results[1].problem.as_ref().expect("fails");
    assert_eq!(
        failure.message,
        "This expectation isn't met: the left side is 599.55 USD and the right side is 600.00 USD."
    );
    assert!(results[2].problem.is_none());
}
