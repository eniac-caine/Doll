//! Doll 0.7 end to end: module `text`, loaded as a program is.

use doll_load::load_text;

fn problems(src: &str) -> Vec<String> {
    load_text("main.doll", src)
        .check()
        .into_iter()
        .map(|d| d.message)
        .collect()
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

#[test]
fn text_functions() {
    shows(
        "use text;\nshow pad_left(thousands(-1234567.5 USD), 18) + \"|\";",
        " -1,234,567.50 USD|\n",
    );
    shows(
        "use text;\nshow length(\"€uro\"), left(\"€uro\", 1), right(\"Doll\", 9), pad_right(\"toolong\", 3);",
        "4 € Doll toolong\n",
    );
    shows(
        "use text;\nshow join(parts(\"a,,b\", \",\"), \"|\"), replace(\"1.000\", \".\", \",\");",
        "a||b 1,000\n",
    );
    shows(
        "use text;\nshow upper(\"eur\"), trim(\"  x \") + \"!\", contains(\"abc\", \"b\"), ends_with(\"abc\", \"bc\");",
        "EUR x! yes yes\n",
    );
    assert!(
        output("use text;\nshow parts(\"ab\", \"\");")
            .unwrap_err()
            .contains("needs a separator")
    );
}

#[test]
fn text_functions_are_checked() {
    let p = problems("use text;\nx is upper(5);");
    assert!(
        p.iter().any(|m| m.contains("`upper` needs text here")),
        "{p:#?}"
    );
    let p = problems("use text;\nrealtime formula f(n as whole) { answer length(\"ab\") + n; }");
    assert!(p.iter().any(|m| m.contains("can't use `length`")), "{p:#?}");
    let p = problems("x is thousands(5);");
    assert!(p.iter().any(|m| m.contains("module `text`")), "{p:#?}");
}
