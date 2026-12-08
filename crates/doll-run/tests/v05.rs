//! Doll 0.5 end to end: reading CSV, TSV, Excel and SQLite data.

use doll_load::load_text;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A new empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "doll-v05-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs `src` with `read from` paths starting in `dir`.
fn output(src: &str, dir: &Path) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {problems:#?}");
    let mut out = Vec::new();
    let options = doll_run::Options {
        data_dir: dir.to_path_buf(),
        ..Default::default()
    };
    match doll_run::run_with(&loaded.program, &mut out, &options) {
        Ok(()) => Ok(String::from_utf8(out).expect("utf-8")),
        Err(d) => Err(d.message),
    }
}

fn shows(src: &str, dir: &Path, expected: &str) {
    assert_eq!(output(src, dir).as_deref(), Ok(expected), "program: {src}");
}

fn stops(src: &str, dir: &Path, needles: &[&str]) {
    match output(src, dir) {
        Ok(out) => panic!("expected a problem, but it showed {out:?}"),
        Err(message) => {
            for n in needles {
                assert!(message.contains(n), "{message:?} lacks {n:?}");
            }
        }
    }
}

const SALE: &str = "choice Status is active, closed, defaulted;
record Sale {
    region as text;
    customer as text;
    amount as money with 2 decimals;
    rate as percent;
    paid as yes_no;
    due as date;
    status as Status;
    note as text or missing;
}
";

#[test]
fn csv_files() {
    let dir = scratch("csv");
    std::fs::write(
        dir.join("sales.csv"),
        "Region,Customer,Amount,Rate,Paid,Due,Status,Note\r\n\
         North,\"Rivera, A.\",\"1,200.50\",5%,yes,2026-12-01,active,\r\n\
         South,Chen,$300,0.04,FALSE,2026-11-15,Defaulted,\"late, twice\"\r\n",
    )
    .unwrap();
    shows(
        &format!(
            "{SALE}sales are read from \"sales.csv\" as Sale in USD or stop;
            show count of sales;
            for each s in sales {{ show s; }}
            amounts are read from \"sales.csv\" as money in USD column \"amount\" or stop;
            show total of amounts;"
        ),
        &dir,
        "2\n\
         Sale with region \"North\", customer \"Rivera, A.\", amount 1200.50 USD, rate 5%, paid yes, due 2026-12-01, status active, note missing\n\
         Sale with region \"South\", customer \"Chen\", amount 300.00 USD, rate 4%, paid no, due 2026-11-15, status defaulted, note \"late, twice\"\n\
         1500.50 USD\n",
    );
    // Exact decimals: no binary rounding on the way in.
    std::fs::write(dir.join("rates.csv"), "rate\n0.1\n0.2\n").unwrap();
    shows(
        "rs are read from \"rates.csv\" as decimal or stop; show total of rs;",
        &dir,
        "0.3\n",
    );
    // Problems name the file, the row and the column.
    std::fs::write(dir.join("bad.csv"), "amount\n12\n12x\n").unwrap();
    stops(
        "xs are read from \"bad.csv\" as money in USD or stop;",
        &dir,
        &[
            "The data can't be read.",
            "bad.csv, row 3, column `amount`: \"12x\" isn't an amount.",
        ],
    );
    std::fs::write(dir.join("eur.csv"), "amount\n12 EUR\n").unwrap();
    stops(
        "xs are read from \"eur.csv\" as money in USD or stop;",
        &dir,
        &["\"12 EUR\" is in EUR, not USD"],
    );
    std::fs::write(dir.join("cents.csv"), "amount\n12.345\n").unwrap();
    stops(
        "record P { amount as money with 2 decimals; }
         xs are read from \"cents.csv\" as P in USD or stop;",
        &dir,
        &["12.345 USD has more than 2 decimals"],
    );
    stops(
        &format!("{SALE}xs are read from \"rates.csv\" as Sale in USD or stop;"),
        &dir,
        &["has no column for field `region` of `Sale`; its columns are \"rate\""],
    );
    stops(
        "xs are read from \"sales.csv\" as text or stop;",
        &dir,
        &["has 8 columns, so say which to read: `column \"Region\"`"],
    );
    stops(
        "xs are read from \"nowhere.csv\" as text or stop;",
        &dir,
        &["There is no file", "nowhere.csv"],
    );
    std::fs::write(dir.join("empty.csv"), "amount\n\n5\n\"\"\n").unwrap();
    stops(
        "xs are read from \"empty.csv\" as decimal or stop;",
        &dir,
        &["row 4", "the cell is empty"],
    );
    shows(
        "xs are read from \"empty.csv\" as decimal or missing or stop; show xs;
         zero are 0, 0;
         ys are read from \"bad.csv\" as decimal or else zero; show ys;",
        &dir,
        "5, missing\n0, 0\n",
    );
}

#[test]
fn tab_separated_and_folders() {
    let dir = scratch("tsv");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::write(
        dir.join("data/prices.tsv"),
        "day\tclose\n2026-12-01\t101.25\n2026-12-02\t99.75\n",
    )
    .unwrap();
    shows(
        "closes are read from \"data/prices.tsv\" as decimal column \"close\" or stop;
         days are read from \"data/prices.tsv\" as date column \"Day\" or stop;
         show average of closes, item 2 of days;",
        &dir,
        "100.5 2026-12-02\n",
    );
    // A path can be worked out while the program runs.
    let absolute = dir
        .join("data/prices.tsv")
        .to_string_lossy()
        .replace('\\', "/");
    shows(
        &format!(
            "f is \"{absolute}\"; xs are read from f as decimal column \"close\" or stop; show count of xs;"
        ),
        Path::new(""),
        "2\n",
    );
}

/// Region, customer, amount, rate, paid, due (year, month, day) and status.
type SheetRow<'a> = (&'a str, &'a str, f64, f64, bool, (u16, u8, u8), &'a str);

#[test]
fn excel_files() {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
    let dir = scratch("xlsx");
    let mut book = Workbook::new();
    let date = Format::new().set_num_format("yyyy-mm-dd");
    let sheet = book.add_worksheet().set_name("Summary").unwrap();
    sheet.write_string(0, 0, "not this one").unwrap();
    let sheet = book.add_worksheet().set_name("Q4").unwrap();
    for (c, h) in [
        "Region", "Customer", "Amount", "Rate", "Paid", "Due", "Status",
    ]
    .iter()
    .enumerate()
    {
        sheet.write_string(0, c as u16, *h).unwrap();
    }
    let rows: [SheetRow; 2] = [
        (
            "North",
            "Rivera",
            1200.5,
            0.05,
            true,
            (2026, 12, 1),
            "active",
        ),
        (
            "South",
            "Chen",
            0.1 + 0.2,
            0.0425,
            false,
            (2026, 11, 15),
            "closed",
        ),
    ];
    for (i, r) in rows.iter().enumerate() {
        let row = i as u32 + 1;
        sheet.write_string(row, 0, r.0).unwrap();
        sheet.write_string(row, 1, r.1).unwrap();
        sheet.write_number(row, 2, r.2).unwrap();
        sheet.write_number(row, 3, r.3).unwrap();
        sheet.write_boolean(row, 4, r.4).unwrap();
        let d = ExcelDateTime::from_ymd(r.5.0, r.5.1, r.5.2).unwrap();
        sheet.write_datetime_with_format(row, 5, &d, &date).unwrap();
        sheet.write_string(row, 6, r.6).unwrap();
    }
    book.save(dir.join("book.xlsx")).unwrap();
    shows(
        &format!(
            "{SALE}sales are read from \"book.xlsx\" as Sale in USD sheet \"Q4\" or stop;
            for each s in sales {{ show s.amount, s.rate, s.paid, s.due, s.status, s.note; }}"
        ),
        &dir,
        "1200.50 USD 5% yes 2026-12-01 active missing\n0.30 USD 4.25% no 2026-11-15 closed missing\n",
    );
    shows(
        "xs are read from \"book.xlsx\" as text or stop; show xs;",
        &dir,
        "\n",
    );
    stops(
        "xs are read from \"book.xlsx\" as text sheet \"Q5\" or stop;",
        &dir,
        &["has no sheet called \"Q5\"; its sheets are \"Summary\", \"Q4\""],
    );
}

#[test]
fn sqlite_databases() {
    let dir = scratch("db");
    let path = dir.join("shop.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE sales (region TEXT, customer TEXT, amount NUMERIC, rate REAL, paid INTEGER, due TEXT, status TEXT, note TEXT);
             INSERT INTO sales VALUES ('North', 'Rivera', 1200.5, 0.05, 1, '2026-12-01', 'active', NULL);
             INSERT INTO sales VALUES ('South', 'Chen', 300, 0.04, 0, '2026-11-15', 'closed', 'ok');
             CREATE TABLE other (x INTEGER);",
        )
        .unwrap();
    }
    shows(
        &format!(
            "{SALE}sales are read from \"shop.db\" as Sale in USD table \"sales\" or stop;
            for each s in sales {{ show s.customer, s.amount, s.rate, s.paid, s.status, s.note; }}
            big are read from \"shop.db\" as money in USD query \"SELECT amount FROM sales WHERE amount > 500\" or stop;
            show big;"
        ),
        &dir,
        "Rivera 1200.50 USD 5% yes active missing\nChen 300.00 USD 4% no closed ok\n1200.50 USD\n",
    );
    stops(
        "xs are read from \"shop.db\" as decimal or stop;",
        &dir,
        &["has 2 tables, so say which"],
    );
    stops(
        "xs are read from \"shop.db\" as decimal table \"nope\" or stop;",
        &dir,
        &["has no table called \"nope\"; its tables are \"other\", \"sales\""],
    );
    stops(
        "xs are read from \"shop.db\" as decimal query \"DELETE FROM sales\" or stop;",
        &dir,
        &["A query can only read data"],
    );
    // Nothing was changed.
    let conn = rusqlite::Connection::open(&path).unwrap();
    let n: i64 = conn
        .query_row("SELECT count(*) FROM sales", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}
