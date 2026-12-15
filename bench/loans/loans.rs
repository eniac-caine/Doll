//! The loans benchmark in Rust, exact: whole cents in 64-bit integers.

/// `cents / per`, rounded to a whole cent with halves to even.
fn share(cents: i64, per: i64) -> i64 {
    let q = cents.div_euclid(per);
    let r = cents.rem_euclid(per) * 2;
    if r > per || (r == per && q % 2 != 0) {
        q + 1
    } else {
        q
    }
}

/// `cents * 0.005`, rounded to a cent.
fn interest(cents: i64) -> i64 {
    share(cents, 200)
}

fn interest_paid(amount: i64, months: u32) -> i64 {
    // 0.6% of the amount: amount * 6 / 1000.
    let payment = share(amount * 6, 1000);
    let mut balance = amount;
    let mut paid = 0;
    for _ in 0..months {
        let i = interest(balance);
        paid += i;
        balance = balance + i - payment;
    }
    paid
}

fn main() {
    let mut total: i64 = 0;
    for i in 1..=2000i64 {
        total += interest_paid(10_000_000 + 10_003 * i, std::hint::black_box(360));
    }
    let sign = if total < 0 { "-" } else { "" };
    println!("{sign}{}.{:02} USD", total.abs() / 100, total.abs() % 100);
}
