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
    // `+` joins texts (Doll 0.7).
    ok("x is \"a\" + \"b\";");
    one("x is \"a\" - \"b\";", "You can't subtract text");
    one("x is \"a\" < \"b\";", "Only `==` and `!=` work on texts");
    ok("x is \"a\" == \"b\"; y is yes != no; show x, y;");
}

// ----- 0.2 -----

const ACCOUNT: &str = "record Account {
    id as text;
    balance as money with 2 decimals;
    yearly_rate as percent with 4 decimals;
}
";

#[test]
fn records() {
    ok(&format!(
        "{ACCOUNT}s is Account with id \"SB-1001\", balance 10_000.00 USD, yearly_rate 3.5000%;
        d is round s.balance * s.yearly_rate / 365 to 2 decimals;
        t is d + 1 USD;
        show s, s.id, t;"
    ));
    one(
        &format!("{ACCOUNT}s is Account with id \"A\", balance 5 USD;"),
        "This `Account` is missing `yearly_rate`: every field must be given.",
    );
    one(
        &format!(
            "{ACCOUNT}s is Account with id \"A\", balance 5 USD, yearly_rate 3%, colour \"red\";"
        ),
        "`Account` has no field called `colour`.",
    );
    one(
        &format!("{ACCOUNT}s is Account with id \"A\", balance 5 USD, yearly_rate 3;"),
        "`yearly_rate` should be a percentage, but this is a decimal number. | did you mean `3%`?",
    );
    one(
        &format!(
            "{ACCOUNT}s is Account with id \"A\", balance 5 USD, yearly_rate 3%; x is s.balanc;"
        ),
        "`Account` has no field called `balanc`. | did you mean `balance`?",
    );
    one(
        &format!(
            "{ACCOUNT}s is Account with id \"A\", balance 5 USD, yearly_rate 3%; x is s.balance + 1 EUR;"
        ),
        "You can't add USD and EUR.",
    );
    one(
        &format!("{ACCOUNT}x is Acount with id \"A\";"),
        "There's no record called `Acount`. | did you mean `Account`?",
    );
    one(
        "record Node { next as Node; }",
        "`Node` contains itself (Node → Node)",
    );
    ok("record Node { value as decimal; next as Node or missing; }");
    one(
        "record R { a as dollars; }",
        "`dollars` isn't a kind of value.",
    );
}

#[test]
fn record_money_shares_one_currency() {
    let r = "record Trade { price as money; fee as money; }\n";
    ok(&format!(
        "{r}t is Trade with price 100 USD, fee 1 USD; show t.price + t.fee;"
    ));
    one(
        &format!("{r}t is Trade with price 100 USD, fee 1 EUR;"),
        "All money in one `Trade` must be in the same currency",
    );
    // Records in formulas: the currency follows the record.
    ok(&format!(
        "{r}formula cost(t as Trade) {{ answer t.price + t.fee; }}
        c is cost(Trade with price 100 EUR, fee 2 EUR); show c + 1 EUR;"
    ));
}

#[test]
fn fixed_decimal_places() {
    ok(
        "b starts at 0 USD with 2 decimals; b becomes b + 125.50 USD; b becomes round b * 1.0035 to 2 decimals; show b;",
    );
    one(
        "b starts at 0 USD with 2 decimals; b becomes b * 1.0035;",
        "`b` is declared with 2 decimals, but this value may have more. | round it: `round b * 1.0035 to 2 decimals`",
    );
    one(
        "x is 1.005 USD with 2 decimals;",
        "`x` is declared with 2 decimals",
    );
    ok("r is 3.5000% with 4 decimals; show r;");
    one("r is 3.50001% with 4 decimals;", "declared with 4 decimals");
    one(
        "n is \"a\" with 2 decimals;",
        "Only decimal numbers, money and percentages",
    );
    one(
        "b starts at 10 USD with 2 decimals; add b / 3 to b;",
        "declared with 2 decimals",
    );
}

#[test]
fn choices() {
    let c = "choice LoanStatus is active, closed, defaulted;\n";
    ok(&format!(
        "{c}s is active; check s {{ when active {{ show 1; }} when closed {{ show 2; }} when defaulted {{ show 3; }} }}"
    ));
    one(
        &format!("{c}s is active; check s {{ when active {{ show 1; }} }}"),
        "You haven't said what to do when s is `closed` or `defaulted`. | add `when closed",
    );
    ok(&format!(
        "{c}s is active; check s {{ when active {{ show 1; }} otherwise {{ show 2; }} }}"
    ));
    one(
        &format!(
            "{c}s is active; check s {{ when active, active {{ show 1; }} otherwise {{ show 2; }} }}"
        ),
        "`active` is already handled above.",
    );
    ok(&format!("{c}s is active; x is s == closed; show x;"));
    one(
        &format!("{c}s is active; x is s < closed;"),
        "have no order",
    );
    one(
        &format!("{c}active is 5;"),
        "`active` is already an option of `LoanStatus`.",
    );
    one(
        &format!("{c}choice Other is open, active;"),
        "`active` is already an option of `LoanStatus`",
    );
    one(
        &format!("{c}x is LoanStatus;"),
        "`LoanStatus` is a choice: a kind of value, not a value.",
    );
}

#[test]
fn missing_values() {
    let s = "sales are 12_400 EUR, 15_100 EUR;\n";
    ok(&format!(
        "{s}best is largest of sales or else 0 EUR; show best + 1 EUR;"
    ));
    one(
        &format!("{s}best is largest of sales; x is best + 1 EUR;"),
        "`best` might be missing.",
    );
    ok(&format!(
        "{s}best is largest of sales;
        if best is missing {{ show \"none\"; }} otherwise {{ show best + 1 EUR; }}"
    ));
    ok(&format!(
        "{s}best is largest of sales;
        if best is not missing and best > 10 EUR {{ show best * 2; }}"
    ));
    ok(&format!("{s}best is largest of sales; show best;"));
    one("x is missing;", "Say what kind of value is missing.");
    ok("x starts at missing as money; x becomes 5 USD; x becomes missing; show x;");
    one(
        "x is 5; if x is missing { show 1; }",
        "`x` can never be missing",
    );
    one("x is 5; y is x or else 1;", "so `or else` isn't needed");
    one(
        "x is missing as money; y is x == missing;",
        "write `is missing`",
    );
    one(
        "x is missing as money; y is x or else 5 EUR; z is y + 1 USD;",
        "You can't add EUR and USD.",
    );
    ok(
        "record P { name as text; phone as text or missing; } p is P with name \"A\", phone missing; show p.phone or else \"none\";",
    );
}

#[test]
fn formulas_that_fail() {
    let f = "formula monthly_rate(yearly as percent) {
        if yearly < 0% { fail \"A rate can't be negative\"; }
        answer yearly / 12;
    }\n";
    ok(&format!(
        "{f}r is monthly_rate(6%) or else 0%; s is monthly_rate(5%) or stop; show r, s;"
    ));
    one(
        &format!("{f}r is monthly_rate(6%);"),
        "`monthly_rate` can fail, but nothing here says what to do if it does. | `or stop`",
    );
    one(
        &format!("{f}r is monthly_rate(6%) or else 5;"),
        "The fallback should be a percentage",
    );
    one(
        "formula f(x) { fail 5; }",
        "`fail` needs a reason written as text",
    );
    one(
        "formula f(x) { fail \"no\"; answer 1; }",
        "This line can never run",
    );
    ok(
        "formula f(x) { if x > 1 { answer x; } otherwise { fail \"too small\"; } } y is f(2) or else 0; show y;",
    );
    ok(
        "formula find(x) { if x > 1 { answer x; } answer missing; } y is find(2); show y or else 0;",
    );
}

#[test]
fn missing_money_takes_its_first_currency() {
    one(
        "x starts at missing as money; x becomes 5 USD; x becomes 6 EUR;",
        "`x` holds an amount in USD that might be missing, so it can't become an amount in EUR.",
    );
}

#[test]
fn a_single_list_item_names_that_list() {
    ok(
        "shares are split 100 USD into 3; for each part in shares { show part + 1 USD; } show total of shares;",
    );
    one(
        "shares are split 100 USD into 3; x is shares + 1 USD;",
        "You can't add a list of amounts in USD",
    );
}

// ----- 0.4 -----

#[test]
fn derivatives_follow_units() {
    ok("d is derivative of x ^ 3 + 2 * x by x at 2; show d + 1;");
    ok("d is second derivative of x ^ 3 by x at 2; show d;");
    ok(
        "formula price(r as percent) { answer 1000 USD / (1 + r) ^ 10; }
        d is derivative of price(r) by r at 4%; show d + 1 USD;",
    );
    ok("formula value(s as money) { answer s * 2; }
        d is derivative of value(s) by s at 100 USD; show d + 1;");
    one(
        "d is derivative of x * 2 by x at 1 USD; show d + 1 USD;",
        "You can't add money and a decimal number.",
    );
    one(
        "d is derivative of 5 by x at 1 USD;",
        "A derivative of a decimal number by money",
    );
    one(
        "y is 1; d is derivative of y * 2 by y at 1;",
        "`y` already has a value",
    );
    ok("g are gradient of a * b + a by a, b at 2, 3; show total of g;");
    one(
        "g are gradient of a * b by a, b at 2;",
        "`gradient` has 2 variables but 1 values after `at`.",
    );
}

#[test]
fn integrals_and_solving_must_be_handled() {
    ok("a is integral of x ^ 2 by x from 0 to 3 or stop; show a;");
    one(
        "a is integral of x ^ 2 by x from 0 to 3;",
        "can fail, but nothing here says what to do if it does",
    );
    ok("a is integral of 100 USD by t from 0 to 2 or else 0 USD; show a + 1 USD;");
    one(
        "a is integral of x by x from 1 USD to 2 USD or stop;",
        "Multiplying money by money has no meaning.",
    );
    ok("r is solve x ^ 2 == 2 by x starting at 1 or else 0; show r;");
    ok("r is solve x * 2 == 10 USD by x between 0 USD and 100 USD or stop; show r + 1 USD;");
    one(
        "r is solve x * 2 == 10 USD by x between 0 and 100 or stop;",
        "You can't compare money and a decimal number.",
    );
    ok("m is minimise (x - 1) ^ 2 by x between 0 and 3 or stop; show m;");
}

#[test]
fn matrices() {
    ok("a is matrix { 2, 1; 1, 3; };
        v are 3, 5;
        p is a * a; t is transpose of a; d is determinant of a;
        x are solve a with v or stop;
        inv is inverse of a or stop;
        n is item 2, 1 of a;
        b is a * 2 + identity 2;
        w are a * v;
        show p, t, d + 1, total of x, inv, n + 1, b, w;");
    one(
        "a is matrix { 1, 2; 3; };",
        "Row 2 has 1 items, but row 1 has 2",
    );
    one(
        "a is matrix { 1 USD, 2 USD; 3 USD, 4 USD; }; p is a * a;",
        "Multiplying money by money",
    );
    one(
        "a is matrix { 1, 2; 3, 4; }; d is determinant of (a * 1 USD);",
        "`determinant of` works on numbers",
    );
    ok("a is matrix { 1, 2; 3, 4; } as approximate; b is a * a; show b;");
    one(
        "a is matrix { 1, 2; 3, 4; }; b is a / a;",
        "You can't divide a matrix of decimal numbers and a matrix of decimal numbers.",
    );
    ok("u are 1, 2, 3; v are 4, 5, 6; show dot of u and v, norm of u, cross of u and v;");
    ok("r1 are 1, 2; r2 are 3, 4; m is matrix from rows r1, r2; show m;");
}

#[test]
fn signals() {
    ok("prices are 100 USD, 102 USD, 101 USD; w are 0.25, 0.5, 0.25;
        s are convolve prices with w; m are moving average of prices over 2;
        e are exponential average of prices with weight 10%;
        d are difference of prices; c are cumulative total of prices;
        l are lag prices by 1;
        show total of s, total of m, total of e, total of d, total of c, item 2 of l or else 0 USD;");
    one(
        "prices are 100 USD; l are lag prices by 1; show total of l;",
        "works on numbers, money and percentages, but this is a list of amounts in USD that might be missing",
    );
}

#[test]
fn reading_data() {
    let sale = "choice Status is open, closed;
        record Sale { region as text; amount as money with 2 decimals; rate as percent;
                      due as date; status as Status; note as text or missing; }
";
    ok(&format!(
        "{sale}sales are read from \"sales.csv\" as Sale in USD or stop;
         for each s in sales {{ show s.amount + 1 USD; }}"
    ));
    ok(
        "xs are read from \"x.xlsx\" as decimal column \"a\" sheet \"s\" or stop; show total of xs;",
    );
    ok("ms are read from \"x.db\" as money in EUR table \"t\" or stop; show total of ms;");
    ok("f is \"x.csv\"; ds are read from f as date or stop; show count of ds;");
    one(
        &format!("{sale}s are read from \"sales.csv\" as Sale in USD;"),
        "Reading data can fail, but nothing here says what to do if it does.",
    );
    one(
        &format!("{sale}s are read from \"sales.csv\" as Sale or stop;"),
        "`Sale` holds money, so say which currency it's in. | `as Sale in USD`",
    );
    one(
        "xs are read from \"x.csv\" as money column \"a\" or stop;",
        "Say which currency this money is in.",
    );
    one(
        "xs are read from \"x.csv\" as decimal in USD or stop;",
        "Decimal numbers need no currency.",
    );
    one(
        "xs are read from \"x.json\" as decimal or stop;",
        "Doll can't read \"x.json\": it reads CSV, Excel and SQLite files.",
    );
    one(
        "xs are read from \"x.csv\" as decimal sheet \"a\" or stop;",
        "A .csv file has no sheet.",
    );
    one(
        "xs are read from 5 as decimal or stop;",
        "The file to read must be text",
    );
    one(
        "record R { items as list of decimal; } xs are read from \"x.csv\" as R or stop;",
        "Field `items` of `R` is a list of decimal numbers, which a cell of data can't hold.",
    );
    one(
        "record R { n as decimal; } xs are read from \"x.csv\" as R column \"n\" or stop;",
        "`R` is a record, so each column fills the field with its name",
    );
    one(
        "formula load(f as text) { answer read from f as decimal or stop; }",
        "A formula can't read data",
    );
}

#[test]
fn realtime_formulas() {
    ok("realtime formula spread(bid as whole, ask as whole) { answer ask - bid; }
        realtime formula mid(bid as approximate, ask as approximate) { answer (bid + ask) / 2; }
        realtime formula best(prices as list of whole) { answer largest of prices or else 0 as whole; }
        realtime formula ticks(a as whole, b as whole) { answer quotient(a, b) + spread(a, b); }
        realtime formula curve(x as approximate) { answer sqrt(x) + x ^ 2; }
        show spread(1 as whole, 3 as whole), mid(1 as approximate, 2 as approximate);");
    one(
        "realtime formula f(a as decimal, b as decimal) { answer a / b; }",
        "`f` is realtime, so it can't divide exact numbers | `quotient(…)`",
    );
    one(
        "realtime formula f(a as whole) { xs are a, a; answer count of xs; }",
        "`f` is realtime, so it can't make a new list.",
    );
    one(
        "formula g(a as whole) { answer a; } realtime formula f(a as whole) { answer g(a); }",
        "`f` is realtime, so it can only use realtime formulas, and `g` isn't one. | `realtime formula g(…)`",
    );
    one(
        "realtime formula f(a as decimal) { answer sqrt(a); }",
        "can't work out `sqrt` exactly",
    );
    one(
        "realtime formula f(xs as list of decimal) { answer median of xs; }",
        "`f` is realtime, so it can't use `median of`.",
    );
    one(
        "realtime formula f(a as decimal) { answer a ^ 2; }",
        "can't work out an exact power",
    );
}

#[test]
fn parallel_loops() {
    ok("xs are 1, 2, 3; total starts at 0;
        for each x in xs at the same time { y is x * 2; show y; add y to total; subtract 1 from total; }
        show total;");
    one(
        "xs are 1, 2, 3; total starts at 0;
         for each x in xs at the same time { total becomes total + x; }",
        "Every item of this loop would change `total` at the same time | `add … to total`",
    );
    one(
        "xs are 1, 2, 3; total starts at 0;
         for each x in xs at the same time { add x to total; show total; }",
        "`total` changes inside this loop, so it can't be read inside it",
    );
    one(
        "use random; g starts at random with seed 1; xs are 1, 2;
         for each x in xs at the same time { show next normal from g; }",
        "Every item of this loop would take numbers from `g` at the same time",
    );
    // An inner loop's changes count for the outer loop.
    one(
        "xs are 1, 2; total starts at 0;
         for each x in xs at the same time {
             for each y in xs at the same time { add y to total; }
             show total;
         }",
        "`total` changes inside this loop",
    );
    // Values named inside an item are its own.
    ok(
        "xs are 1, 2; for each x in xs at the same time { n starts at 0; n becomes n + x; show n; }",
    );
}

#[test]
fn facts_say_what_names_are_and_where_they_come_from() {
    let src = "record Loan { amount as money; }\n\
               formula pay(amount as money) { answer amount * 2; }\n\
               price is 19.99 USD;\n\
               total is pay(price);\n\
               loan is Loan with amount 5 USD;\n";
    let parsed = doll_syntax::parse(src);
    let (problems, facts) = super::check_with_facts(&parsed.program, src, &[0]);
    assert!(problems.is_empty(), "{problems:?}");
    let at = |needle: &str, nth: usize| {
        let start = src.match_indices(needle).nth(nth).expect("in the text").0;
        facts
            .iter()
            .find(|f| f.span.start == start)
            .unwrap_or_else(|| panic!("no fact for {needle} #{nth}: {facts:#?}"))
    };
    let price_use = at("price", 1);
    assert_eq!(price_use.description, "an amount in USD");
    assert_eq!(price_use.defined_at.map(|s| s.start), src.find("price"));
    let call = at("pay", 1);
    assert_eq!(call.description, "a formula that gives an amount in USD");
    assert_eq!(call.defined_at.map(|s| s.start), src.find("pay"));
    assert!(at("Loan", 1).description.contains("`amount`"));
    assert_eq!(at("total", 0).description, "an amount in USD");
    assert_eq!(at("pay", 0).description, "formula `pay`");
}

#[test]
fn list_phrases_know_the_fields_of_each_item() {
    let sale = "record Sale { region as text; amount as money; note as text or missing; }\nsales are Sale with region \"EU\", amount 5 USD, note missing;\n";
    ok(&format!(
        "{sale}big are sales where amount > 1 USD and region != \"US\";\nx is total of amount in big;\ny is first of sales sorted by amount descending then region or stop;\nz is y.amount + x;\nfor each g in sales grouped by region {{ t is total of amount in g.items; k is g.key; }}\nnotes are each note or else \"none\" in sales;\nfirst is 1;\nlast is first;\n"
    ));
    // A field and a value outside with the same name.
    one(
        &format!("{sale}amount is 3;\nbig are sales where amount > 1 USD;\n"),
        "could be the field of each item or the value named on line 3 | `it.amount`",
    );
    ok(&format!(
        "{sale}amount is 3;\nbig are sales where it.amount > 1 USD;\n"
    ));
    one(
        &format!("{sale}s are sales sorted by note;\n"),
        "might be missing | `(note or else …)`",
    );
    one(
        &format!("{sale}s are sales sorted;\n"),
        "no single order of their own | `sorted by region`",
    );
    one(&format!("{sale}s are sales where region;\n"), "yes or no");
    one(
        &format!("{sale}g are sales grouped by region;\nx is (item 1 of g).total;\n"),
        "A group has no field called `total`",
    );
    one("x is first of 5;", "`first of` needs a list");
    // `first of` may be missing.
    one(
        &format!("{sale}y is (first of sales).amount;\n"),
        "might be missing",
    );
}

#[test]
fn writing_data_is_checked() {
    let sale = "record Sale { region as text; amount as money; }\nsales are Sale with region \"EU\", amount 5 USD;\n";
    ok(&format!(
        "{sale}write sales to \"out/sales.csv\";\nwrite sales to \"book.xlsx\" sheet \"EU\";\nwrite sales to \"shop.db\" table \"sales\";\nwrite each amount in sales to \"amounts.tsv\" column \"amount\";\n"
    ));
    one(
        &format!("{sale}write sales to \"x.json\";\n"),
        "it writes CSV, Excel and SQLite files",
    );
    one(
        &format!("{sale}write sales to \"x.db\";\n"),
        "Say which table",
    );
    one(
        &format!("{sale}write sales to \"x.csv\" table \"t\";\n"),
        "has no tables",
    );
    one(
        &format!("{sale}write sales to \"x.csv\" column \"c\";\n"),
        "isn't needed",
    );
    one("write 5 to \"x.csv\";", "`write` writes a list");
    one(
        &format!("{sale}for each s in sales at the same time {{ write sales to \"x.csv\"; }}\n"),
        "run at the same time",
    );
    let p = problems(&format!(
        "{sale}formula f(x as decimal) {{ write sales to \"x.csv\"; answer x; }}\n"
    ));
    assert!(
        p.iter().any(|m| m.contains("A formula can't write data")),
        "{p:#?}"
    );
}

#[test]
fn text_is_built_from_values_and_joined() {
    ok("x is \"Total: \" + text of 12.5 USD;\nlabel starts at \"a\";\nadd \"b\" to label;\n");
    one(
        "x is \"a\" + 5;",
        "Only text can be added to text, but this is a decimal number | `text of 5`",
    );
    one("x is \"a\" * 2;", "You can't multiply text");
    one(
        "realtime formula f(n as whole) { answer text of n; }",
        "can't use `text of`",
    );
}

#[test]
fn written_numbers_fit_in_34_digits() {
    one(
        "x is 1.23456789012345678901234567890123456789;",
        "up to 34 significant digits, but this one has 39",
    );
    one(
        "x is 123456789012345678901234567890.123456 USD;",
        "but this one has 36",
    );
    // Zeros at either end don't count.
    ok(
        "x is 1_000_000_000_000_000_000_000_000_000_000_000_000_000; y is 0.000000000000000000000000000000000000001; show x, y;",
    );
    ok("x is 1234567890123456789012345678901234; show x;");
}
