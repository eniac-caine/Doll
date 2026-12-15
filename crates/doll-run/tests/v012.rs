//! Doll 0.12 end to end: `chart … to "file.svg"`, and the quiet replay `doll repl`
//! uses.

use doll_load::load_text;
use std::path::PathBuf;

fn problems(src: &str) -> Vec<String> {
    let loaded = load_text("main.doll", src);
    let mut all: Vec<String> = loaded.problems.iter().map(|d| d.message.clone()).collect();
    all.extend(loaded.check().into_iter().map(|d| d.message));
    all
}

fn has_problem(src: &str, part: &str) {
    let p = problems(src);
    assert!(
        p.iter().any(|m| m.contains(part)),
        "wanted {part:?} for {src}\ngot {p:#?}"
    );
}

/// A folder of its own for one test, written with `/` so it can go in Doll text.
fn scratch(name: &str) -> String {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("doll-v012-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().replace('\\', "/")
}

fn run(src: &str, options: &doll_run::Options) -> Result<(String, doll_run::Ran), String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    doll_run::run_collecting(&loaded.program, &mut out, options)
        .map(|ran| (String::from_utf8(out).unwrap(), ran))
        .map_err(|d| d.message)
}

#[test]
fn charts_are_drawn_the_same_every_time() {
    let dir = scratch("draw");
    let src = format!(
        r#"use dates;
prices are 101.50 USD, 103.25 USD, 102.00 USD, 104.75 USD;
days are 2026-03-02, 2026-03-03, 2026-03-04, 2026-03-05;
averages are 102.25 USD, 103.33 USD;
chart line of prices named "ACME", averages against days titled "Prices & <more>" to "{dir}/line.svg";
rates are 5%, -2.5%, 7%;
names are "North", "South", "East";
chart bars of rates against names to "{dir}/bars.svg";
counts are 3, 1, 4, 1, 5;
chart points of counts to "{dir}/points.svg";
show "drawn";
"#
    );
    let (out, ran) = run(&src, &doll_run::Options::default()).unwrap();
    assert_eq!(out, "drawn\n");
    assert_eq!(ran.charts.len(), 3);
    let line = &ran.charts[0].svg;
    assert_eq!(
        std::fs::read_to_string(format!("{dir}/line.svg")).unwrap(),
        *line
    );
    assert!(line.contains("Prices &amp; &lt;more&gt;"), "{line}");
    assert!(
        line.contains(">USD</text>"),
        "the currency labels the scale"
    );
    assert!(line.contains(">2026-03-02</text>"));
    assert!(
        line.contains(">ACME</text>") && line.contains(">averages</text>"),
        "legend"
    );
    assert_eq!(line.matches("<polyline").count(), 2);
    let bars = &ran.charts[1].svg;
    assert!(
        bars.contains(">-2.5%</text>") || bars.contains(">-4%</text>"),
        "{bars}"
    );
    assert!(bars.contains(">South</text>"));
    assert_eq!(bars.matches("<rect x=").count(), 3, "three bars");
    assert_eq!(ran.charts[2].svg.matches("<circle").count(), 5);

    // The same program draws the same bytes.
    let (_, again) = run(&src, &doll_run::Options::default()).unwrap();
    assert_eq!(again.charts, ran.charts);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quiet_statements_show_write_and_draw_nothing() {
    let dir = scratch("quiet");
    let src = format!(
        "values are 1, 2, 3;\nshow \"first\";\nchart line of values to \"{dir}/q.svg\";\nwrite values to \"{dir}/q.csv\";\nshow \"second\";\n"
    );
    // Everything before the last line runs quietly.
    let quiet_before = src.find("show \"second\"").unwrap();
    let options = doll_run::Options {
        quiet_before,
        ..Default::default()
    };
    let (out, ran) = run(&src, &options).unwrap();
    assert_eq!(out, "second\n");
    assert!(ran.charts.is_empty());
    assert!(!std::path::Path::new(&format!("{dir}/q.svg")).exists());
    assert!(!std::path::Path::new(&format!("{dir}/q.csv")).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chart_problems() {
    has_problem(
        "a are 1, 2;\nchart pie of a to \"a.svg\";",
        "drawn as a `line`, `bars` or `points`, not `pie`",
    );
    has_problem(
        "a are 1 USD, 2 USD;\nb are 5%, 6%;\nchart line of a, b to \"a.svg\";",
        "can't share the scale up the side",
    );
    has_problem(
        "a are 1 USD, 2 USD;\nb are 1 EUR, 2 EUR;\nchart line of a, b to \"a.svg\";",
        "can't share the scale up the side",
    );
    has_problem(
        "a is 5;\nchart line of a to \"a.svg\";",
        "draws a list of values",
    );
    has_problem(
        "a are \"x\", \"y\";\nchart bars of a to \"a.svg\";",
        "can't draw texts",
    );
    has_problem(
        "a are 1, 2;\nchart line of a to \"a.png\";",
        "draws charts as .svg files",
    );
    has_problem(
        "a are 1, 2;\nb are yes, no;\nchart line of a against b to \"a.svg\";",
        "can't place its values along yes or no values",
    );
    has_problem(
        "a are 1, 2;\nchart line of a titled 5 to \"a.svg\";",
        "title must be text",
    );
    has_problem(
        "a are 1, 2;\nchart line of a named title to \"a.svg\";",
        "`named` needs the series' name in quotes",
    );
    has_problem(
        "formula f(x as whole) {\n    a are 1, 2;\n    chart line of a to \"a.svg\";\n    answer x;\n}",
        "A formula can't draw a chart",
    );
    // `chart` is still an ordinary name.
    assert!(problems("chart is 5;\nshow chart;").is_empty());
}

#[test]
fn chart_problems_when_running() {
    let dir = scratch("stops");
    let src = format!("a are 1, 2, 3;\nb are 1, 2;\nchart line of a against b to \"{dir}/a.svg\";");
    let err = run(&src, &doll_run::Options::default()).unwrap_err();
    assert!(err.contains("3 values but 2 places"), "{err}");

    // An empty list draws an empty chart.
    let src =
        format!("a are 1, 2;\nnone are a where it > 5;\nchart line of none to \"{dir}/e.svg\";");
    let (_, ran) = run(&src, &doll_run::Options::default()).unwrap();
    assert!(ran.charts[0].svg.contains("No values to draw"));
    let _ = std::fs::remove_dir_all(&dir);
}
