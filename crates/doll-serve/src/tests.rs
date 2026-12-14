use super::serve;
use serde_json::{Value as Json, json};

const LOANS: &str = r#"
choice Status is active, closed;

record Loan {
    customer as text;
    amount as money with 2 decimals;
    status as Status;
    note as text or missing;
}

formula monthly_payment(loan as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    growth is (1 + r) ^ months;
    answer round loan * r * growth / (growth - 1) to 2 decimals;
}

formula owed(loans as list of Loan) {
    answer total of amount in loans where status == active;
}

formula safe_rate(rate as percent) {
    if rate < 0% {
        fail "A rate can't be negative";
    }
    answer rate / 12;
}

formula when_due(start as date, at_time as time) {
    answer 30 days after start;
}

formula untyped(x) {
    answer x;
}
"#;

/// Runs the server on `requests` (one JSON value per line) and gives every line it
/// writes, the offer first.
fn session(src: &str, requests: &[Json]) -> Vec<Json> {
    let loaded = doll_load::load_text("main.doll", src);
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut out = Vec::new();
    serve(&loaded, input.as_bytes(), &mut out).expect("serve");
    String::from_utf8(out)
        .expect("utf-8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect()
}

#[test]
fn offers_the_typed_formulas() {
    let out = session(LOANS, &[]);
    let offer = &out[0];
    assert_eq!(offer["protocol"], 1);
    let names: Vec<&str> = offer["formulas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["monthly_payment", "owed", "safe_rate", "when_due"]);
    assert_eq!(
        offer["formulas"][0]["inputs"][0],
        json!({ "name": "loan", "kind": "money" })
    );
    assert_eq!(offer["skipped"][0]["name"], "untyped");
    let src = "choice Side is buy, sell;\nformula sign(side as Side) {\n    check side {\n        when buy { answer 1; }\n        when sell { answer -1; }\n    }\n}\n";
    let offer = &session(src, &[])[0];
    assert_eq!(
        offer["formulas"][0]["inputs"][0],
        json!({ "name": "side", "kind": "Side", "options": ["buy", "sell"] })
    );
}

#[test]
fn calls_with_exact_values() {
    let out = session(
        LOANS,
        &[
            json!({ "id": 1, "call": "monthly_payment", "args": ["200000 USD", "6%", 360] }),
            json!({ "id": 2, "call": "monthly_payment", "args": [{ "money": "200000", "currency": "EUR" }, { "percent": "6" }, "360"] }),
            json!({ "id": 3, "call": "safe_rate", "args": ["-1%"] }),
            json!({ "id": 4, "call": "safe_rate", "args": ["6%"] }),
            json!({ "id": 5, "call": "when_due", "args": ["2026-12-14", "2026-12-14T09:30:00-05:00"] }),
        ],
    );
    assert_eq!(
        out[1],
        json!({ "id": 1, "value": { "money": "1199.10", "currency": "USD" } })
    );
    assert_eq!(out[2]["value"]["currency"], "EUR");
    assert_eq!(
        out[3],
        json!({ "id": 3, "error": "A rate can't be negative" })
    );
    assert_eq!(out[4]["value"], json!({ "percent": "0.5" }));
    assert_eq!(out[5]["value"], json!({ "date": "2027-01-13" }));
}

#[test]
fn records_lists_and_choices() {
    let loans = json!([
        { "customer": "A. Shah", "amount": "25000 USD", "status": "active", "note": null },
        { "customer": "B. Rivera", "amount": "1000.50 USD", "status": "closed" },
        { "customer": "C. Chen", "amount": "0.10 USD", "status": "active", "note": "new" },
    ]);
    let out = session(
        LOANS,
        &[json!({ "id": "x", "call": "owed", "args": [loans] })],
    );
    assert_eq!(
        out[1],
        json!({ "id": "x", "value": { "money": "25000.10", "currency": "USD" } })
    );
}

#[test]
fn lookups_in_and_out() {
    let src = "formula fee(region as text, fees as lookup from text to percent) {\n    answer lookup region in fees or else 1%;\n}\nformula days(year as whole) {\n    answer lookup { 2026-12-25 to \"Christmas\"; };\n}\n";
    let out = session(
        src,
        &[
            json!({ "id": 1, "call": "fee", "args": ["EU", { "EU": "2%", "US": "3%" }] }),
            json!({ "id": 2, "call": "fee", "args": ["US", [["US", "3%"]]] }),
            json!({ "id": 3, "call": "fee", "args": ["XX", { "lookup": [["EU", "2%"]] }] }),
            json!({ "id": 4, "call": "days", "args": [2026] }),
            json!({ "id": 5, "call": "fee", "args": ["US", [["US", "3%"], ["US", "4%"]]] }),
        ],
    );
    assert_eq!(
        out[0]["formulas"][0]["inputs"][1]["kind"],
        "lookup from text to percent"
    );
    assert_eq!(out[1], json!({ "id": 1, "value": { "percent": "2" } }));
    assert_eq!(out[2], json!({ "id": 2, "value": { "percent": "3" } }));
    assert_eq!(out[3], json!({ "id": 3, "value": { "percent": "1" } }));
    assert_eq!(
        out[4],
        json!({ "id": 4, "value": { "lookup": [[{ "date": "2026-12-25" }, { "text": "Christmas" }]] } })
    );
    assert_eq!(
        out[5],
        json!({ "id": 5, "error": "`fees` has the key \"US\" twice." })
    );
}

#[test]
fn strategies_decide_live_with_their_limits() {
    let src = "use market;
strategy s(bars as list of Bar, position as Position) {
    limit position to 10;
    latest is last of bars or stop;
    if latest.close > latest.open {
        buy 6 at latest.close;
    }
}
";
    let bar = json!({ "time": "2026-01-05T21:00:00Z", "open": "100 USD", "high": "102 USD",
        "low": "99 USD", "close": "101.25 USD", "volume": 10 });
    let position = |q: i64| json!({ "quantity": q, "average_price": "100 USD", "profit": "0 USD" });
    let out = session(
        src,
        &[
            json!({ "id": 1, "call": "s", "args": [[bar], position(0)] }),
            json!({ "id": 2, "call": "s", "args": [[bar], position(5)] }),
        ],
    );
    assert_eq!(out[0]["formulas"][0]["inputs"][0]["kind"], "list of Bar");
    let order = json!({ "record": "Order", "fields": {
        "side": { "choice": "buying" }, "quantity": { "whole": 6 },
        "price": { "money": "101.25", "currency": "USD" } } });
    assert_eq!(
        out[1]["value"],
        json!({ "record": "Decision", "fields": { "orders": { "list": [order] }, "refused": { "list": [] } } })
    );
    assert_eq!(
        out[2]["value"]["fields"]["refused"]["list"][0]["fields"]["reason"],
        json!({ "text": "This order would make the position 11, beyond the position limit of 10." })
    );
}

#[test]
fn many_rows_in_one_request() {
    let out = session(
        LOANS,
        &[json!({ "id": 7, "call": "safe_rate", "rows": [["12%"], ["-5%"], ["1.2%"]] })],
    );
    assert_eq!(
        out[1],
        json!({ "id": 7, "values": [{ "percent": "1" }, { "error": "A rate can't be negative" }, { "percent": "0.1" }] })
    );
}

#[test]
fn mistakes_are_explained() {
    let out = session(
        LOANS,
        &[
            json!({ "id": 1, "call": "monthly_payment", "args": [200000, "6%", 360] }),
            json!({ "id": 2, "call": "monthly_payment", "args": ["1 USD"] }),
            json!({ "id": 3, "call": "nope", "args": [] }),
            json!({ "id": 4, "call": "owed", "args": [[{ "customer": "A", "amount": "1 USD", "status": "lost" }]] }),
            json!({ "id": 5, "call": "owed", "args": [[{ "customer": "A", "amount": "1 USD", "status": "active", "colour": "red" }]] }),
            json!({ "id": 6, "call": "untyped", "args": [1] }),
            json!({ "id": 7 }),
        ],
    );
    let err = |i: usize| out[i]["error"].as_str().unwrap_or("").to_string();
    assert!(err(1).contains("an amount with its currency"), "{}", err(1));
    assert!(err(2).contains("takes 3 inputs"), "{}", err(2));
    assert!(err(3).contains("no formula called `nope`"), "{}", err(3));
    assert!(
        err(4).contains("an option of `Status` (active, closed)"),
        "{}",
        err(4)
    );
    assert!(err(5).contains("a field `colour`"), "{}", err(5));
    assert!(err(6).contains("no formula called `untyped`"), "{}", err(6));
    assert!(err(7).contains("A request is"), "{}", err(7));
}

#[test]
fn a_program_with_problems_says_so_and_stops() {
    let out = session(
        "x is 10 USD + 5 EUR;\n",
        &[json!({ "id": 1, "call": "f", "args": [] })],
    );
    assert_eq!(out.len(), 1);
    assert!(
        out[0]["error"]
            .as_str()
            .unwrap()
            .contains("You can't add USD and EUR")
    );
}
