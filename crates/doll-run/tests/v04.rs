//! Doll 0.4 end to end: calculus, solving, matrices and signals.

use doll_load::load_text;

fn output(src: &str) -> Result<String, String> {
    let loaded = load_text("main.doll", src);
    let problems = loaded.check();
    assert!(problems.is_empty(), "check: {:#?}", problems);
    let mut out = Vec::new();
    match doll_run::run(&loaded.program, &mut out) {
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

/// Each number shown, in order.
fn numbers(src: &str) -> Vec<f64> {
    output(src)
        .expect("runs")
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|w| w.trim_end_matches('%').parse::<f64>().ok())
        .collect()
}

fn close(src: &str, expected: &[f64], tolerance: f64) {
    let got = numbers(src);
    assert_eq!(got.len(), expected.len(), "{src}\ngave {got:?}");
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (g - e).abs() <= tolerance * e.abs().max(1.0),
            "{src}\ngave {got:?}, expected {expected:?}"
        );
    }
}

#[test]
fn derivatives_are_exact() {
    shows(
        "slope is derivative of x ^ 3 + 2 * x by x at 2;
        curve is second derivative of x ^ 3 by x at 2;
        show slope, curve;",
        "14 12\n",
    );
    shows(
        "show derivative of exp(x) by x at 1;",
        "2.718281828459045235360287471352662\n",
    );
    shows(
        "use maths; show derivative of sin(x) by x at 0, derivative of ln(x) by x at 4;",
        "1 0.25\n",
    );
    shows(
        "show derivative of 1 / x by x at 4, second derivative of 1 / x by x at 1;",
        "-0.0625 2\n",
    );
    shows(
        "show derivative of 2 ^ x by x at 0;",
        "0.6931471805599453094172321214581766\n",
    );
    shows(
        "formula value(s as money) { answer s * 3; }
        show derivative of value(s) by s at 50 USD;",
        "3\n",
    );
    // Units divide: money by a percentage is money.
    shows(
        "formula price(r as percent) { answer 1000 USD / (1 + r) ^ 2; }
        show round derivative of price(r) by r at 5% to 2 decimals;",
        "-1727.68 USD\n",
    );
    shows(
        "g are gradient of a * b + a by a, b at 2, 3; show g;",
        "4, 2\n",
    );
    close(
        "x is 0.5 as approximate; show derivative of y * y * y by y at x;",
        &[0.75],
        1e-15,
    );
}

#[test]
fn derivatives_through_library_functions() {
    // Option delta two ways: the library's formula, and differentiating the price.
    close(
        "use finance;
        show delta(call, 100 USD, 100 USD, 5%, 20%, 1);
        show derivative of black_scholes(call, s, 100 USD, 5%, 20%, 1) by s at 100 USD;",
        &[0.636830651175619, 0.636830651175619],
        1e-14,
    );
    close(
        "use maths; show derivative of normal_cdf(x) by x at 0;",
        &[0.398942280401433],
        1e-14,
    );
}

#[test]
fn integrals() {
    shows(
        "area is integral of x ^ 2 by x from 0 to 3 or stop; show area;",
        "9\n",
    );
    shows(
        "show integral of exp(-x) by x from 0 to infinity or stop;",
        "1\n",
    );
    shows(
        "show integral of 1 / (1 + x ^ 2) by x from -infinity to infinity or stop;",
        "3.141592653589793238462643\n",
    );
    shows(
        "show integral of sqrt(x) by x from 0 to 1 or stop;",
        "0.666666666666666666666667\n",
    );
    shows(
        "show integral of 100 USD by t from 0 to 2 or stop;",
        "200.00 USD\n",
    );
    shows("show integral of x by x from 3 to 1 or stop;", "-4\n");
    close(
        "show integral of x * x by x from 0 to 1 as approximate or stop;",
        &[1.0 / 3.0],
        1e-12,
    );
    shows(
        "show integral of 1 / x by x from 0 to 1 or else -1;",
        "-1\n",
    );
}

#[test]
fn solving_and_optimising() {
    shows(
        "root is solve x ^ 2 == 2 by x starting at 1 or else 0; show root;",
        "1.414213562373095048801688724209698\n",
    );
    shows(
        "root is solve x ^ 2 == 2 by x between 0 and 2 or stop; show round root to 30 decimals;",
        "1.41421356237309504880168872421\n",
    );
    shows(
        "use finance;
        flows are -1000 USD, 300 USD, 400 USD, 500 USD;
        rate is solve npv(r, flows) == 0 USD by r between -99% and 100% or stop;
        show round rate to 4 decimals;",
        "8.8963%\n",
    );
    shows(
        "show solve x ^ 2 == -1 by x between 0 and 5 or else 0;",
        "0\n",
    );
    shows(
        "show minimise (x - 1) ^ 2 by x between 0 and 3 or stop;",
        "1\n",
    );
    shows(
        "show maximise x * (4 - x) by x between 0 and 4 or stop;",
        "2\n",
    );
    shows("show minimise x by x between 2 and 5 or stop;", "2\n");
    stops(
        "x is solve y ^ 2 == -1 by y between 0 and 5 or stop;",
        "`solve` failed",
    );
}

#[test]
fn matrices() {
    shows(
        "a is matrix {
            2, 1;
            1, 3;
        }
        v are 3, 5;
        show a * a;
        show transpose of a, determinant of a;
        x are solve a with v or stop;
        show x;
        show inverse of a or stop;
        show item 2, 1 of a, rows of a, columns of a;
        show a * v, a * 2, identity 2 + a;",
        "matrix { 5, 5; 5, 10; }\n\
         matrix { 2, 1; 1, 3; } 5\n\
         0.8, 1.4\n\
         matrix { 0.6, -0.2; -0.2, 0.4; }\n\
         1 2 2\n\
         11, 18 matrix { 4, 2; 2, 6; } matrix { 3, 1; 1, 4; }\n",
    );
    shows(
        "a is matrix { 1, 2; 2, 4; }; show inverse of a or else identity 2;",
        "matrix { 1, 0; 0, 1; }\n",
    );
    stops(
        "a is matrix { 1, 2; 3, 4; }; b is matrix { 1, 2, 3; }; show a * b;",
        "A 2 by 2 matrix can't be multiplied by a 1 by 3 matrix",
    );
    shows(
        "prices is matrix { 10 USD, 20 USD; 30 USD, 40 USD; }; show prices * 2, row 1 of prices;",
        "matrix { 20.00 USD, 40.00 USD; 60.00 USD, 80.00 USD; } 10.00 USD, 20.00 USD\n",
    );
    shows(
        "u are 1, 2, 3; w are 4, 5, 6; show dot of u and w, cross of u and w, norm of (3, 4);"
            .replace("norm of (3, 4)", "norm of t")
            .replace("show dot", "t are 3, 4; show dot")
            .as_str(),
        "32 -3, 6, -3 5\n",
    );
    shows(
        "r1 are 1, 2; r2 are 3, 4; m is matrix from rows r1, r2;
        show elementwise product of m and m;",
        "matrix { 1, 4; 9, 16; }\n",
    );
}

#[test]
fn matrix_module() {
    shows(
        "use matrix;
        l is cholesky(matrix { 4, 2; 2, 3; }) or stop;
        show l;",
        "matrix { 2, 0; 1, 1.414213562373095048801688724209698; }\n",
    );
    shows(
        "use matrix; show eigenvalues(matrix { 2, 1; 1, 2; }) or stop;",
        "3, 1\n",
    );
    shows(
        "use matrix;
        a is matrix { 4, 3; 6, 3; };
        parts are lu(a);
        p is item 3 of parts; l is item 1 of parts; u is item 2 of parts;
        show l * u, p * a;",
        "matrix { 6, 3; 4, 3; } matrix { 6, 3; 4, 3; }\n",
    );
    close(
        "use matrix;
        parts are svd(matrix { 3, 0; 0, 4; });
        s is item 2 of parts;
        show item 1, 1 of s, item 2, 2 of s;",
        &[4.0, 3.0],
        1e-30,
    );
    close(
        "use matrix;
        a is matrix { 1, 2; 3, 4; } as approximate;
        parts are qr(a);
        q is item 1 of parts; r is item 2 of parts;
        b is q * r;
        show item 1, 1 of b, item 1, 2 of b, item 2, 1 of b, item 2, 2 of b;",
        &[1.0, 2.0, 3.0, 4.0],
        1e-14,
    );
    shows(
        "use matrix; show cholesky(matrix { 1, 2; 2, 1; }) or else identity 2;",
        "matrix { 1, 0; 0, 1; }\n",
    );
    shows(
        "use matrix; use random;
        corr is matrix { 1.0, 0.6; 0.6, 1.0; } as approximate;
        l is cholesky(corr) or stop;
        gen starts at random with seed 42;
        shocks are next normal from gen, next normal from gen;
        correlated are l * shocks;
        show count of correlated;",
        "2\n",
    );
    shows(
        "use stats;
        data is matrix { 1, 2; 2, 4; 3, 6; };
        show covariance matrix of data, correlation matrix of data;",
        "matrix { 1, 2; 2, 4; } matrix { 1, 1; 1, 1; }\n",
    );
}

#[test]
fn signals() {
    shows(
        "use signal;
        xs are 1, 2, 3;
        w are 0.25, 0.5, 0.25;
        show convolve xs with w;
        show convolve xs with w keeping size;
        show correlate xs with w;",
        "0.25, 1, 2, 2, 0.75\n1, 2, 2\n0.25, 1, 2, 2, 0.75\n",
    );
    shows(
        "use signal;
        prices are 10 USD, 12 USD, 11 USD, 15 USD;
        show moving average of prices over 2;
        show exponential average of prices with weight 50%;
        show difference of prices;
        show cumulative total of prices;
        show lag prices by 1;",
        "11.00 USD, 11.50 USD, 13.00 USD\n\
         10.00 USD, 11.00 USD, 11.00 USD, 13.00 USD\n\
         2.00 USD, -1.00 USD, 4.00 USD\n\
         10.00 USD, 22.00 USD, 33.00 USD, 48.00 USD\n\
         missing, 10.00 USD, 12.00 USD, 11.00 USD\n",
    );
}
