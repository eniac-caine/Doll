//! The sum benchmark in Rust.

fn basel(n: i64) -> f64 {
    let mut total = 0.0;
    for i in 1..=n {
        let x = i as f64;
        total += 1.0 / (x * x);
    }
    total
}

fn main() {
    println!("{}", basel(std::hint::black_box(20_000_000)));
}
