//! Doll 0.8 end to end: module `dates`, loaded as a program is.

use doll_load::load_text;

fn problems(src: &str) -> Vec<String> {
    load_text("main.doll", src)
        .check()
        .into_iter()
        .map(|d| d.message)
        .collect()
}

fn output(src: &str) -> String {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    doll_run::run(&loaded.program, &mut out).expect("runs");
    String::from_utf8(out).expect("utf-8")
}

#[test]
fn day_counts() {
    assert_eq!(
        output(
            "use dates;\nshow year_fraction(2026-01-15, 2026-07-15, act_360), day_count(2026-01-31, 2026-03-31, thirty_360), day_count(2026-01-15, 2026-03-31, thirty_e_360);"
        ),
        "0.5027777777777777777777777777777778 60 75\n"
    );
    // The ISDA example for ACT/ACT: 61/365 + 121/366.
    assert_eq!(
        output("use dates;\nshow year_fraction(2003-11-01, 2004-05-01, act_act);"),
        "0.4977243805674077401003069091997904\n"
    );
}

#[test]
fn calendars_and_rules() {
    assert_eq!(
        output("use dates;\nshow holidays(us_markets, 2026);"),
        "2026-01-01, 2026-01-19, 2026-02-16, 2026-04-03, 2026-05-25, 2026-06-19, 2026-07-03, 2026-09-07, 2026-11-26, 2026-12-25\n"
    );
    assert_eq!(
        output(
            "use dates;\nd is adjust(2026-05-30, euro_target, modified_following);\nshow d, weekday(d), adjust(2026-05-30, euro_target, following);"
        ),
        "2026-05-29 friday 2026-06-01\n"
    );
    assert_eq!(
        output(
            "use dates;\nshow add_business_days(2026-12-24, 3, uk_bank), add_business_days(2026-12-31, -3, uk_bank), business_days_between(2026-12-01, 2027-01-01, us_federal);"
        ),
        "2026-12-31 2026-12-24 22\n"
    );
    // A calendar can be a list of dates: weekends plus those days.
    assert_eq!(
        output(
            "use dates;\noffice are 2026-08-14, 2026-08-17;\nshow is_holiday(2026-08-17, office), add_business_days(2026-08-13, 1, office);"
        ),
        "yes 2026-08-18\n"
    );
}

#[test]
fn schedules_and_months() {
    assert_eq!(
        output("use dates;\nshow schedule(2026-01-31, 2027-01-31, quarterly);"),
        "2026-01-31, 2026-04-30, 2026-07-31, 2026-10-31, 2027-01-31\n"
    );
    assert_eq!(
        output(
            "use dates;\nshow end_of_month(2028-02-10), start_of_month(2026-12-13), easter(2027), weekday(2026-12-13) == sunday;"
        ),
        "2028-02-29 2026-12-01 2027-03-28 yes\n"
    );
}

#[test]
fn wrong_inputs_are_reported() {
    let has = |src: &str, needle: &str| {
        let p = problems(src);
        assert!(
            p.iter().any(|m| m.contains(needle)),
            "{needle:?} not in {p:#?}"
        );
    };
    has(
        "use dates;\nx is year_fraction(2026-01-01, 2026-02-01, 360);",
        "a day count",
    );
    has(
        "use dates;\nx is adjust(2026-01-01, euro_target, act_360);",
        "a rule",
    );
    has(
        "use dates;\nx is is_holiday(2026-01-01, \"TARGET\");",
        "a calendar",
    );
    has("x is easter(2026);", "module `dates`");
}

#[test]
fn times_and_zones() {
    assert_eq!(
        output(
            "use dates;\nopen is 2026-12-14 09:30 in \"America/New_York\";\nclose is at(2026-12-14, \"16:00\", \"America/New_York\");\nshow open, close, seconds between open and close;"
        ),
        "2026-12-14T14:30:00Z 2026-12-14T21:00:00Z 23400\n"
    );
    assert_eq!(
        output(
            "use dates;\nt is 2026-12-14 14:30 UTC;\nshow text_in(t, \"Asia/Kolkata\"), date_in(10 hours after t, \"Asia/Tokyo\"), hour_in(t, \"Europe/London\");"
        ),
        "2026-12-14 20:00:00 +05:30 2026-12-15 14\n"
    );
    // A clock time skipped when the clocks go forward moves forward by the gap.
    assert_eq!(
        output(
            "show 2026-03-08 02:30 in \"America/New_York\", 250 milliseconds after 2026-12-13 14:30:05.000000001 UTC;"
        ),
        "2026-03-08T07:30:00Z 2026-12-13T14:30:05.250000001Z\n"
    );
}

#[test]
fn times_are_checked() {
    let has = |src: &str, needle: &str| {
        let p = problems(src);
        assert!(
            p.iter().any(|m| m.contains(needle)),
            "{needle:?} not in {p:#?}"
        );
    };
    has(
        "x is 2026-12-14 09:30 in \"America/NewYork\";",
        "no time zone called",
    );
    has(
        "x is 2 months after 2026-12-14 09:30 UTC;",
        "no fixed length",
    );
    has("x is 3 hours after 2026-12-14;", "no time of day");
    has(
        "use dates;\nx is at(2026-12-14, \"9:30\", \"UTC\");",
        "isn't a time of day",
    );
    has(
        "formula f(x as whole) { answer seconds between now and now; }",
        "can't use `now`",
    );
}
