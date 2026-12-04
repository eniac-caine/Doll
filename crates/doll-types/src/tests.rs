use super::check;

/// The problems in a program, as "message | help" strings.
fn problems(src: &str) -> Vec<String> {
    let parsed = doll_syntax::parse(src);
    assert!(
        parsed.diagnostics.is_empty(),
        "test program doesn't parse: {:?}",
        parsed.diagnostics
    );
    check(&parsed.program, src)
        .into_iter()
        .map(|d| match d.help {
            Some(h) => format!("{} | {h}", d.message),
            None => d.message,
        })
        .collect()
}

fn ok(src: &str) {
    let p = problems(src);
    assert!(p.is_empty(), "expected no problems, got {p:#?}");
}

/// Asserts there is exactly one problem and that it contains each `|`-separated part
/// of `needle`.
fn one(src: &str, needle: &str) {
    let p = problems(src);
    assert_eq!(p.len(), 1, "expected one problem, got {p:#?}");
    for part in needle.split(" | ") {
        assert!(p[0].contains(part), "expected {part:?} in {:?}", p[0]);
    }
}

#[test]
fn money_follows_its_currency() {
    ok("a is 10 USD + 5 USD; b is a * 3; c is a / 4; d is a / b; e is a * 8%; show a, b, c, d, e;");
    one("x is 10 USD + 5 EUR;", "You can't add USD and EUR.");
    one("x is 10 USD - 5 EUR;", "You can't subtract EUR from USD.");
    one("x is 10 USD / 5 EUR;", "You can't divide USD by EUR.");
    one(
        "x is 10 USD * 5 USD;",
        "Multiplying money by money has no meaning.",
    );
    one(
        "x is 10 USD + 5;",
        "Is 5 an amount of money? | write `5 USD`",
    );
    one("x is 10 USD > 5;", "Is 5 an amount of money?");
    one(
        "x is 5 / 10 USD;",
        "You can't divide a decimal number by money.",
    );
    one("x is 10 USD + 8%;", "You can't add money and a percentage.");
}

#[test]
fn money_and_percent_stay_exact() {
    one(
        "price is 5 USD; x is price as approximate;",
        "Money must stay exact | use `value of price as approximate`",
    );
    one(
        "r is 8%; x is r as approximate;",
        "A percentage must stay exact",
    );
    one(
        "v is 0.2 as approximate; x is 5 USD * v;",
        "can't be multiplied by an approximate number",
    );
    ok("price is 5 USD; x is value of price as approximate; show x;");
}

#[test]
fn percentages() {
    ok("t is 8%; a is 1 + t; b is t + 2%; c is t / 12; d is 50 * t; show a, b, c, d;");
    one(
        "t is 8%; x is t > 5;",
        "compare a percentage with a plain number | did you mean `5%`?",
    );
    one(
        "t is 8%; x is t ^ 2;",
        "raise a percentage | for growth, write `(1 + t) ^ 2`",
    );
    one("x is 8 as percent;", "multiply it by `1%`");
}

#[test]
fn number_kinds() {
    ok("a is 3 as whole; b is a + 1; c is a * a; d is a / 2; e is a + 0.5; show b, c, d, e;");
    ok("v is 0.2 as approximate; x is v * v + 2.5; show x;");
    one(
        "v is 0.2 as approximate; r is 2.5; x is v + r;",
        "mix approximate and exact | write `(r as approximate)`",
    );
    ok("v is 0.2 as approximate; r is 2.5; x is v + (r as approximate); show x;");
}

#[test]
fn whole_stays_whole_with_written_numbers() {
    // `count + 1` stays whole, so it can go back into `count`.
    ok("count starts at 0 as whole; count becomes count + 1; add 2 to count; show count;");
    one(
        "count starts at 0 as whole; count becomes count + 0.5;",
        "`count` holds a whole number, so it can't become a decimal number.",
    );
}

#[test]
fn values_that_change() {
    one(
        "price is 5 USD; price becomes 6 USD;",
        "`price` was named with `is`, so it can't change.",
    );
    one(
        "balance starts at 5 USD; balance becomes 6 EUR;",
        "holds an amount in USD, so it can't become an amount in EUR",
    );
    one(
        "balance starts at 5 USD; add 5 EUR to balance;",
        "You can't add USD and EUR.",
    );
    one(
        "for each n from 1 to 3 { n becomes 2; }",
        "`n` counts the loop, so it can't be changed.",
    );
    one(
        "price is 5 USD; price is 6 USD;",
        "`price` already has a value, named on line 1.",
    );
}

#[test]
fn unknown_names() {
    one(
        "price is 5 USD; x is prcie * 2;",
        "I don't know what `prcie` is. | did you mean `price`?",
    );
    one(
        "x is total * 2; total is 5;",
        "`total` is used before it is named. | move this after line 1",
    );
}

#[test]
fn conditions_and_check() {
    ok("x is 5; if x > 2 and not (x == 3) { show x; } otherwise { show 0; }");
    one(
        "x is 5; if x { show x; }",
        "A condition must be yes or no, but this is a decimal number.",
    );
    one(
        "b is 5 USD; check b { when 0 USD to 10 USD { show 1; } }",
        "doesn't handle every possible value of `b` | add `otherwise",
    );
    ok("m is yes; check m { when yes { show 1; } when no { show 2; } }");
    one(
        "b is 5 USD; check b { when 0 to 10 USD { show 1; } otherwise { show 2; } }",
        "Is 0 an amount of money?",
    );
    one(
        "t is \"a\"; check t { when \"a\" to \"b\" { show 1; } otherwise { show 2; } }",
        "A range like `a to b` needs numbers",
    );
}

#[test]
fn lists() {
    ok(
        "p are 1 USD, 2 USD; a is total of p; b is average of p; n is count of p; i is item n of p; show a, b, i;",
    );
    one(
        "p are 1 USD, 2 EUR;",
        "Every item of a list must be the same kind",
    );
    one("p is 5; x is total of p;", "`total of` needs a list");
    one(
        "p are \"a\", \"b\"; x is total of p;",
        "works on numbers, money and percentages",
    );
    ok("s are split 100 USD into 3; for each part in s { show part; }");
    one(
        "s are split 100 into 3;",
        "`split` shares out an amount of money",
    );
}

#[test]
fn convert_and_round() {
    ok("e is convert 100 USD to EUR at 0.92; f is e + 1 EUR; show f;");
    one("e is convert 100 USD to USD at 1;", "already in USD");
    one(
        "e is convert 100 USD to EUR at 92%;",
        "An exchange rate must be an exact plain number",
    );
    one(
        "v is 0.2 as approximate; x is round v to 2 decimals;",
        "write `round v as decimal to 2 decimals`",
    );
    ok("v is 0.2 as approximate; x is round v as decimal to 2 decimals; show x;");
}

#[test]
fn formulas_check_their_inputs() {
    let interest = "formula simple_interest(amount as money, rate as percent, years as decimal) {
        answer amount * rate * years;
    }\n";
    ok(&format!(
        "{interest}x is simple_interest(10_000 USD, 6%, 3); y is x + 1 USD; show y;"
    ));
    one(
        &format!("{interest}x is simple_interest(10_000 USD, 6, 3);"),
        "`rate` should be a percentage, but this is a decimal number. | did you mean `6%`?",
    );
    one(
        &format!("{interest}x is simple_interest(10_000 USD, 6%, 3); y is x + 1 EUR;"),
        "You can't add USD and EUR.",
    );
    one(
        &format!("{interest}x is simple_interest(10_000 USD, 6%);"),
        "`simple_interest` takes 3 inputs, but this gives 2.",
    );
}

#[test]
fn formulas_without_declared_kinds_are_checked_where_used() {
    let f = "formula add_fee(amount) { answer amount + 5; }\n";
    ok(&format!("{f}x is add_fee(10); show x;"));
    one(
        &format!("{f}x is add_fee(10 USD);"),
        "Is 5 an amount of money?",
    );
}

#[test]
fn formula_rules() {
    one(
        "formula f(x) { answer f(x); }",
        "A formula can't use itself, so `f` can't be used here.",
    );
    one(
        "formula f(x) { answer g(x); }\nformula g(x) { answer f(x); }",
        "it would end up using itself (f → g → f)",
    );
    one(
        "formula f(x) { if x > 1 { answer 1; } }",
        "`f` doesn't always give an answer.",
    );
    ok("formula f(x) { if x > 1 { answer 1; } otherwise { answer 2; } } y is f(3); show y;");
    one(
        "formula f(x) { answer 1; y is x; }",
        "This line can never run",
    );
    one(
        "tax is 8%;\nformula f(x) { answer x * tax; }",
        "named outside `f`. | add `tax` as an input of `f`",
    );
    one(
        "formula f(x) { show x; answer 1; }",
        "A formula can't show anything",
    );
    one(
        "formula f(x) { x becomes 2; answer x; }",
        "`x` is an input to the formula",
    );
    one(
        "formula f(x) { if x > 1 { answer 1 USD; } otherwise { answer \"no\"; } }",
        "This answer is text, but an earlier answer is an amount in USD.",
    );
    one("x is nope(1);", "There's no formula called `nope`.");
    one("y is 2; x is y(1);", "`y` is a value, not a formula.");
}

#[test]
fn money_inputs_share_a_currency() {
    let profit = "formula profit(revenue as money, cost as money) { answer revenue - cost; }\n";
    ok(&format!("{profit}p is profit(10 USD, 4 USD); show p;"));
    one(
        &format!("{profit}p is profit(10 USD, 4 EUR);"),
        "All money inputs to `profit` must be in the same currency",
    );
}

#[test]
fn builtins() {
    ok("q is quotient(7, 2); r is remainder(7, 2); show q, r;");
    one(
        "formula quotient(a, b) { answer a; }",
        "`quotient` is already a built-in formula.",
    );
}

#[test]
fn text_and_yes_no() {
    one(
        "x is \"a\" + \"b\";",
        "You can't add text | separate them with commas",
    );
    one("x is \"a\" < \"b\";", "Only `==` and `!=` work on texts");
    ok("x is \"a\" == \"b\"; y is yes != no; show x, y;");
}
