use super::*;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::Function;
use cranelift_codegen::settings::{self, Configurable};
use cranelift_codegen::{Context, isa};
use std::cell::RefCell;

thread_local! {
    /// Every function generated on this thread, before it became machine code.
    pub(crate) static GENERATED: RefCell<Vec<Function>> = const { RefCell::new(Vec::new()) };
}

/// Formulas that use everything native code can do.
const SOURCE: &str = "
formula spread(bid as whole, ask as whole) { answer ask - bid; }
formula sum_squares(n as whole) {
    total starts at 0 as whole;
    for each i from 1 to n { add i * i to total; }
    answer total;
}
formula grow(x as approximate, rate as approximate, years as whole) {
    v starts at x;
    repeat years times { v becomes v * (1 + rate); }
    answer v;
}
formula band(x as whole) {
    check x {
        when 0 { answer 0 as whole; }
        when 1 to 9 { answer 1 as whole; }
        otherwise { }
    }
    if x < 0 { fail \"negative\"; }
    answer 2 as whole;
}
formula between(x as approximate, low as approximate, high as approximate) {
    answer x >= low and x <= high or not (low < high) or x != low or x == high or x > low;
}
formula curve(x as approximate) {
    answer sqrt(x) + exp(x / 10) - power(x, 1.5) + x ^ 2 + abs(-x) + sin(x) + max(x, 1 as approximate);
}
formula pick(a as whole, b as whole, c as whole) {
    answer max(a, b, c) - min(a, b) + quotient(a, 3) + remainder(b, 4) + abs(c) - -a;
}
formula halve(x as whole) { answer x as approximate / 2; }
formula whole_of(x as approximate) { answer x as whole; }
formula twice(x as whole) { answer spread(0 as whole, x) * 2; }
formula flip(a as yes_no) { answer not a; }
formula root(x as approximate) {
    guess starts at x;
    change starts at x;
    repeat at most 60 times until change < 0.000000000001 {
        next is (guess + x / guess) / 2;
        change becomes abs(next - guess);
        guess becomes next;
    }
    answer guess;
}
formula steps(target as whole, limit as whole) {
    n starts at 0 as whole;
    repeat at most limit times until n >= target {
        add 1 to n;
    } otherwise {
        answer -1 as whole;
    }
    answer n;
}
formula strict(target as whole) {
    n starts at 0 as whole;
    repeat at most 3 times until n >= target {
        add 1 to n;
    }
    answer n;
}
";

#[test]
fn every_formula_compiles_for_every_processor() {
    let parsed = doll_syntax::parse(SOURCE);
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    GENERATED.with(|g| g.borrow_mut().clear());
    let native = Native::compile(&parsed.program, &|n| n.parse().ok());
    assert!(native.interpreted.is_empty(), "{:?}", native.interpreted);
    assert_eq!(native.compiled_names().len(), 14);
    let functions = GENERATED.with(|g| g.borrow().clone());
    assert_eq!(functions.len(), 14);

    for target in [
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-apple-darwin",
        "aarch64-unknown-linux-gnu",
    ] {
        let mut flags = settings::builder();
        flags.set("opt_level", "speed").unwrap();
        let isa = isa::lookup_by_name(target)
            .unwrap()
            .finish(settings::Flags::new(flags))
            .unwrap();
        for f in &functions {
            let mut f = f.clone();
            // Calls use the target's own convention.
            f.signature.call_conv = isa.default_call_conv();
            for (_, sig) in f.dfg.signatures.iter_mut() {
                sig.call_conv = isa.default_call_conv();
            }
            let name = f.name.to_string();
            let mut ctx = Context::for_function(f);
            if let Err(e) = ctx.compile(&*isa, &mut ControlPlane::default()) {
                panic!("{name} doesn't compile for {target}: {e:?}");
            }
        }
    }
}

#[test]
fn compiled_formulas_answer() {
    let parsed = doll_syntax::parse(SOURCE);
    let native = Native::compile(&parsed.program, &|n| n.parse().ok());
    let call = |name: &str, args: &[u64]| native.get(name).unwrap().call(args);
    assert_eq!(call("spread", &[10, 13]), Some(3));
    assert_eq!(call("sum_squares", &[3]), Some(14));
    assert_eq!(call("band", &[5]), Some(1));
    assert_eq!(
        call("band", &[(-5i64) as u64]),
        None,
        "`fail` goes to the interpreter"
    );
    assert_eq!(
        call("spread", &[i64::MIN as u64, 1]),
        None,
        "overflow goes to the interpreter"
    );
    assert_eq!(call("whole_of", &[2.5f64.to_bits()]), None);
    assert_eq!(call("whole_of", &[42.0f64.to_bits()]), Some(42));
    assert_eq!(
        call("curve", &[(-1.0f64).to_bits()]),
        None,
        "sqrt of -1 isn't a number"
    );
    assert_eq!(call("flip", &[1]), Some(0));
    assert_eq!(call("twice", &[21]), Some(42));

    // `repeat at most … until`
    let root = call("root", &[2.0f64.to_bits()])
        .map(f64::from_bits)
        .unwrap();
    assert!((root - std::f64::consts::SQRT_2).abs() < 1e-12, "{root}");
    assert_eq!(call("steps", &[5, 10]), Some(5));
    assert_eq!(
        call("steps", &[0, 0]),
        Some(0),
        "a condition already yes runs no pass"
    );
    assert_eq!(
        call("steps", &[5, 3]),
        Some((-1i64) as u64),
        "`otherwise` at the limit"
    );
    assert_eq!(
        call("strict", &[3]),
        Some(3),
        "the condition is checked after the last pass"
    );
    assert_eq!(
        call("strict", &[4]),
        None,
        "the limit goes to the interpreter, which stops"
    );
    assert_eq!(
        call("steps", &[1, (-1i64) as u64]),
        None,
        "a negative limit too"
    );
}
