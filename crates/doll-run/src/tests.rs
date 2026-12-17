use super::run;

/// Runs a program that must parse and type-check, returning what it shows or the
/// message of the problem that stopped it.
fn output(src: &str) -> Result<String, String> {
    let parsed = doll_syntax::parse(src);
    assert!(
        parsed.diagnostics.is_empty(),
        "parse: {:?}",
        parsed.diagnostics
    );
    let problems = doll_types::check(&parsed.program, src);
    assert!(problems.is_empty(), "check: {problems:?}");
    let mut out = Vec::new();
    match run(&parsed.program, &mut out) {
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

#[test]
fn exact_decimals() {
    shows("show 0.1 + 0.2;", "0.3\n");
    shows("show 7 / 2;", "3.5\n");
    shows("show 1 / 3;", "0.3333333333333333333333333333333333\n");
    shows("show 1.10 * 3;", "3.3\n");
}

#[test]
fn money() {
    shows("show 10 USD + 5 USD;", "15.00 USD\n");
    shows("show 100 USD * 8%;", "8.00 USD\n");
    shows("show 100 USD / 4;", "25.00 USD\n");
    shows("show 50 USD / 200 USD;", "0.25\n");
    shows("show 1000 JPY, 1.5 KWD;", "1000 JPY 1.500 KWD\n");
    shows("show convert 100 USD to EUR at 0.92;", "92.00 EUR\n");
    shows("show value of 19.99 USD;", "19.99\n");
}

#[test]
fn percentages() {
    shows("show 8%, 1 + 8%, 8% * 50, 6% / 12;", "8% 1.08 4 0.5%\n");
    shows("show round 3.456% to 2 decimals;", "3.46%\n");
    shows("show 8% as decimal;", "0.08\n");
}

#[test]
fn rounding() {
    shows(
        "x is 2.345; show round x to 2 decimals, round half up x to 2 decimals, round up x to 2 decimals, round down x to 2 decimals;",
        "2.34 2.35 2.35 2.34\n",
    );
    shows(
        "show round 2.5 to 0 decimals, round 3.5 to 0 decimals;",
        "2 4\n",
    );
}

#[test]
fn whole_numbers() {
    shows("n is 7 as whole; show n + 1, n * n, n / 2;", "8 49 3.5\n");
    shows("show quotient(7, 2), remainder(7, 2);", "3 1\n");
    stops(
        "n is 10_000_000_000_000_000_000 as whole;",
        "can't become a whole number",
    );
    stops(
        "n is 9_000_000_000_000_000_00 as whole; show n * n;",
        "too large for a whole number",
    );
    stops("show 2.5 as whole;", "can't become a whole number");
}

#[test]
fn approximate_numbers() {
    shows(
        "v is 0.2 as approximate; show v * v;",
        "0.04000000000000001\n",
    );
    shows("v is 0.1 as approximate; show v as decimal;", "0.1\n");
    stops(
        "v is 0 as approximate; show v / v;",
        "no valid approximate result",
    );
}

#[test]
fn split_never_loses_a_cent() {
    shows(
        "show split 100 USD into 3;",
        "33.34 USD, 33.33 USD, 33.33 USD\n",
    );
    shows("show total of split 100 USD into 7;", "100.00 USD\n");
    shows("show split 10 JPY into 3;", "4 JPY, 3 JPY, 3 JPY\n");
    stops("show split 100.005 USD into 3;", "has a smaller fraction");
}

#[test]
fn lists() {
    let p = "p are 120 EUR, 95 EUR, 143 EUR;";
    shows(
        &format!("{p} show total of p, average of p, largest of p, smallest of p, count of p;"),
        "358.00 EUR 119.3333333333333333333333333333333 EUR 143.00 EUR 95.00 EUR 3\n",
    );
    shows(&format!("{p} show item 2 of p;"), "95.00 EUR\n");
    stops(
        &format!("{p} show item 4 of p;"),
        "There's no item 4: the list has 3 items",
    );
    shows("n are 1 as whole, 2 as whole; show average of n;", "1.5\n");
}

#[test]
fn values_that_change() {
    shows(
        "b starts at 1000 EUR; add 250 EUR to b; subtract 20 EUR to b; show b;"
            .replace("subtract 20 EUR to b", "subtract 20 EUR from b")
            .as_str(),
        "1230.00 EUR\n",
    );
    shows(
        "c starts at 0 as whole; repeat 3 times { c becomes c + 1; } show c;",
        "3\n",
    );
}

#[test]
fn decisions_and_loops() {
    shows(
        "s is 700; if s >= 750 { show \"Excellent\"; } otherwise if s >= 650 { show \"Good\"; } otherwise { show \"Review\"; }",
        "Good\n",
    );
    shows(
        "s is 720; check s { when 750 to 900 { show 1; } when 650 to 749 { show 2; } otherwise { show 3; } }",
        "2\n",
    );
    shows(
        "for each m from 1 to 3 { show \"Month\", m; }",
        "Month 1\nMonth 2\nMonth 3\n",
    );
    shows("repeat 0 times { show 1; }", "");
    stops("repeat 2.5 times { show 1; }", "needs a whole number");
}

#[test]
fn formulas() {
    shows(
        "formula simple_interest(amount as money, rate as percent, years as decimal) {
            answer amount * rate * years;
        }
        show simple_interest(10_000 USD, 6%, 3);",
        "1800.00 USD\n",
    );
    shows(
        "formula sign(x) { if x < 0 { answer -1; } otherwise { answer 1; } }
        show sign(-5), sign(5);",
        "-1 1\n",
    );
    shows(
        "formula ticks(bid as whole, ask as whole) { answer ask - bid; }
        show ticks(18_240, 18_245);",
        "5\n",
    );
}

#[test]
fn runtime_problems() {
    stops("x is 0; show 5 / x;", "You can't divide by zero.");
    stops("show 10 ^ 7000;", "too large to hold exactly");
    shows(
        "show 2 ^ 0.5;",
        "1.414213562373095048801688724209698
",
    );
    stops(
        "x is -8; show x ^ 0.5;",
        "A negative number can't be raised to a power with a fraction",
    );
}

// ----- 0.2 -----

const ACCOUNT: &str = "record Account {
    id as text;
    balance as money with 2 decimals;
    yearly_rate as percent with 4 decimals;
}
savings is Account with id \"SB-1001\", balance 10_000 USD, yearly_rate 3.5%;
";

#[test]
fn records() {
    shows(
        &format!("{ACCOUNT}show savings.balance; show savings.yearly_rate; show savings.id;"),
        "10000.00 USD\n3.5000%\nSB-1001\n",
    );
    shows(
        &format!("{ACCOUNT}show round savings.balance * savings.yearly_rate / 365 to 2 decimals;"),
        "0.96 USD\n",
    );
    shows(
        &format!("{ACCOUNT}show savings;"),
        "Account with id \"SB-1001\", balance 10000.00 USD, yearly_rate 3.5000%\n",
    );
    shows(
        "record Pos { qty as whole; } p is Pos with qty 3; show p.qty + 1;",
        "4\n",
    );
}

#[test]
fn fixed_decimals_show_every_place() {
    shows("r is 3.5% with 4 decimals; show r;", "3.5000%\n");
    shows("x is 2.5 with 3 decimals; show x, x + 1;", "2.500 3.5\n");
    shows(
        "b starts at 0 USD with 2 decimals; b becomes b + 125.5 USD; b becomes round b * 1.0035 to 2 decimals; show b;",
        "125.94 USD\n",
    );
}

#[test]
fn choices() {
    shows(
        "choice LoanStatus is active, closed, defaulted;
        s is defaulted;
        check s { when active { show \"pay\"; } when closed { show \"done\"; } when defaulted { show \"recover\"; } }
        show s, s == defaulted, s != closed;",
        "recover\ndefaulted yes yes\n",
    );
}

#[test]
fn loan_book() {
    shows(
        "choice LoanStatus is active, closed, defaulted;
        record Loan { customer as text; amount as money; status as LoanStatus; }
        rivera is Loan with customer \"A. Rivera\", amount 50_000 USD, status active;
        chen is Loan with customer \"B. Chen\", amount 20_000 USD, status defaulted;
        loans are rivera, chen;
        at_risk starts at 0 USD;
        for each loan in loans {
            check loan.status {
                when active { show loan.customer, \"is paying\"; }
                when closed { show loan.customer, \"has finished\"; }
                when defaulted { add loan.amount to at_risk; }
            }
        }
        show \"Money at risk:\", at_risk;",
        "A. Rivera is paying\nMoney at risk: 20000.00 USD\n",
    );
}

#[test]
fn missing_values() {
    let s = "sales are 12_400 EUR, 17_250 EUR, 9_800 EUR;\n";
    shows(
        &format!("{s}show largest of sales or else 0 EUR;"),
        "17250.00 EUR\n",
    );
    shows(
        &format!(
            "{s}best is smallest of sales; if best is missing {{ show \"none\"; }} otherwise {{ show best; }}"
        ),
        "9800.00 EUR\n",
    );
    shows(
        "x starts at missing as money; show x; show x is missing; x becomes 5 USD; show x or else 0 USD, x is not missing;",
        "missing\nyes\n5.00 USD no\n"
            .replace("no\n", "yes\n")
            .as_str(),
    );
    shows(
        "record P { name as text; phone as text or missing; }
        p is P with name \"A\", phone missing;
        show p.phone or else \"no phone\"; show p;",
        "no phone\nP with name \"A\", phone missing\n",
    );
    stops(
        "x is missing as money; y is x or stop;",
        "`x` is missing, so the program stops here.",
    );
}

#[test]
fn formulas_that_fail() {
    let f = "formula monthly_rate(yearly as percent) {
        if yearly < 0% { fail \"A rate can't be negative\"; }
        answer yearly / 12;
    }\n";
    shows(&format!("{f}show monthly_rate(6%) or else 0%;"), "0.5%\n");
    shows(&format!("{f}show monthly_rate(-6%) or else 0%;"), "0%\n");
    stops(
        &format!("{f}r is monthly_rate(-6%) or stop;"),
        "`monthly_rate` failed: A rate can't be negative",
    );
    shows(
        "formula find(x) { if x > 1 { answer x; } answer missing; } show find(5) or else 0, find(0) or else 0;",
        "5 0\n",
    );
}

#[test]
fn money_never_silently_loses_a_cent() {
    stops(
        "x is 1_000_000_000_000_000_000_000_000_000_000_000 USD; show x + 0.01 USD;",
        "more than 34 significant digits",
    );
    // Exact numbers never lose digits: a result that doesn't fit stops the program.
    stops(
        "show 123456789012345678.123456789 * 987654321098765432.987654321;",
        "more than 34 significant digits, so Doll can't keep it exact",
    );
    stops(
        "x is 1234567890123456789012345678901234; show x + 0.5;",
        "more than 34 significant digits",
    );
    // Division may round at the 34th digit, and `round` makes the result exact again.
    shows(
        "show (1 / 3) * 3;",
        "0.9999999999999999999999999999999999\n",
    );
    shows("show round (1 / 3) * 3 to 2 decimals;", "1\n");
    shows(
        "show 100 USD / 3;",
        "33.33333333333333333333333333333333 USD\n",
    );
}

#[test]
fn list_phrases() {
    let data = "choice Level is low, high;\nrecord Row { name as text; amount as decimal; level as Level; }\nrows are (Row with name \"b\", amount 1.50, level high), (Row with name \"a\", amount 2, level low), (Row with name \"c\", amount 1.5, level high);\n";
    let shown = |body: &str| output(&format!("{data}{body}")).expect("runs");
    assert_eq!(shown("show count of rows where amount > 1.6;"), "1\n");
    // Stable: equal keys keep their order. Choices sort in the order they are written.
    assert_eq!(
        shown("show each name in rows sorted by amount;"),
        "b, c, a\n"
    );
    assert_eq!(
        shown("show each name in rows sorted by level descending then name;"),
        "b, c, a\n"
    );
    assert_eq!(
        shown("show each name in rows sorted by name descending;"),
        "c, b, a\n"
    );
    // 1.50 and 1.5 are the same number, so they share a group.
    assert_eq!(
        shown("for each g in rows grouped by amount { show g.key, count of g.items; }"),
        "1.5 2\n2 1\n"
    );
    assert_eq!(shown("show first of rows where amount > 5;"), "missing\n");
    assert_eq!(shown("show (last of rows or stop).name;"), "c\n");
    assert_eq!(shown("show total of amount * 2 in rows;"), "10\n");
    assert_eq!(
        shown("xs are 1, 3, 2;\nshow xs sorted descending;"),
        "3, 2, 1\n"
    );
    assert_eq!(
        shown("names are each name in rows;\nshow names where it != \"a\" sorted;"),
        "b, c\n"
    );
    // Nested phrases: the inner one works on its own items.
    assert_eq!(
        shown("show count of rows where amount > (average of amount in rows);"),
        "1\n"
    );
}
