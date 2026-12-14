//! The standard library: which modules exist and what each one shares.
//!
//! Functions are built into Doll. Records and choices a module shares are written in
//! Doll, in each module's `prelude`, and loaded like any other file.

/// Formulas every program can use without `use`.
pub const CORE_FUNCTIONS: &[&str] = &[
    "quotient",
    "remainder",
    "sqrt",
    "abs",
    "power",
    "exp",
    "log",
    "min",
    "max",
];

/// Values every program can use without `use`. A program may give these names its own
/// values; its own values win.
pub const CORE_VALUES: &[&str] = &["pi", "e", "today", "now"];

pub struct Module {
    pub name: &'static str,
    /// Each function, and the module whose copy it is. `normal_cdf` is shared by `maths`
    /// and `stats`; both names lead to the same function, so using both modules is fine.
    pub functions: &'static [(&'static str, &'static str)],
    /// Records and choices the module shares, in Doll.
    pub prelude: &'static str,
}

const fn own(name: &'static str, module: &'static str) -> (&'static str, &'static str) {
    (name, module)
}

pub const MODULES: &[Module] = &[
    Module {
        name: "maths",
        functions: &[
            own("sin", "maths"),
            own("cos", "maths"),
            own("tan", "maths"),
            own("asin", "maths"),
            own("acos", "maths"),
            own("atan", "maths"),
            own("atan2", "maths"),
            own("sinh", "maths"),
            own("cosh", "maths"),
            own("tanh", "maths"),
            own("asinh", "maths"),
            own("acosh", "maths"),
            own("atanh", "maths"),
            own("degrees", "maths"),
            own("radians", "maths"),
            own("cbrt", "maths"),
            own("root", "maths"),
            own("ln", "maths"),
            own("log10", "maths"),
            own("log2", "maths"),
            own("factorial", "maths"),
            own("choose", "maths"),
            own("gcd", "maths"),
            own("lcm", "maths"),
            own("floor", "maths"),
            own("ceiling", "maths"),
            own("truncate", "maths"),
            own("sign", "maths"),
            own("erf", "maths"),
            own("erfc", "maths"),
            own("math_gamma", "maths"),
            own("beta", "maths"),
            own("normal_cdf", "maths"),
            own("normal_pdf", "maths"),
            own("inverse_normal_cdf", "maths"),
        ],
        prelude: "",
    },
    Module {
        name: "stats",
        functions: &[
            own("percentile", "stats"),
            own("zscore", "stats"),
            own("correlation", "stats"),
            own("covariance", "stats"),
            own("regression", "stats"),
            own("normal_cdf", "maths"),
            own("normal_pdf", "maths"),
            own("inverse_normal_cdf", "maths"),
            own("t_cdf", "stats"),
            own("chi_square_cdf", "stats"),
        ],
        prelude: "shared record Regression {
    intercept as decimal;
    slope as decimal;
    r_squared as decimal;
}
",
    },
    Module {
        name: "random",
        functions: &[],
        prelude: "",
    },
    Module {
        name: "matrix",
        functions: &[
            own("cholesky", "matrix"),
            own("lu", "matrix"),
            own("qr", "matrix"),
            own("eigenvalues", "matrix"),
            own("eigenvectors", "matrix"),
            own("svd", "matrix"),
        ],
        prelude: "",
    },
    Module {
        name: "signal",
        functions: &[],
        prelude: "",
    },
    Module {
        name: "dates",
        functions: &[
            own("year_fraction", "dates"),
            own("day_count", "dates"),
            own("is_holiday", "dates"),
            own("is_business_day", "dates"),
            own("adjust", "dates"),
            own("add_business_days", "dates"),
            own("business_days_between", "dates"),
            own("holidays", "dates"),
            own("schedule", "dates"),
            own("end_of_month", "dates"),
            own("start_of_month", "dates"),
            own("weekday", "dates"),
            own("easter", "dates"),
            own("date_in", "dates"),
            own("hour_in", "dates"),
            own("minute_in", "dates"),
            own("text_in", "dates"),
            own("at", "dates"),
        ],
        prelude: "shared choice DayCount is act_360, act_365, act_act, thirty_360, thirty_e_360;

shared choice Calendar is weekends_only, euro_target, us_federal, us_markets, uk_bank;

shared choice BusinessDayRule is following, modified_following, preceding, modified_preceding;

shared choice Frequency is weekly, monthly, quarterly, half_yearly, yearly;

shared choice Weekday is monday, tuesday, wednesday, thursday, friday, saturday, sunday;
",
    },
    Module {
        name: "text",
        functions: &[
            own("length", "text"),
            own("upper", "text"),
            own("lower", "text"),
            own("trim", "text"),
            own("contains", "text"),
            own("starts_with", "text"),
            own("ends_with", "text"),
            own("replace", "text"),
            own("left", "text"),
            own("right", "text"),
            own("pad_left", "text"),
            own("pad_right", "text"),
            own("join", "text"),
            own("parts", "text"),
            own("thousands", "text"),
        ],
        prelude: "",
    },
    Module {
        name: "finance",
        functions: &[
            own("pmt", "finance"),
            own("pv", "finance"),
            own("fv", "finance"),
            own("compound", "finance"),
            own("npv", "finance"),
            own("irr", "finance"),
            own("xnpv", "finance"),
            own("xirr", "finance"),
            own("amortisation", "finance"),
            own("bond_price", "finance"),
            own("bond_yield", "finance"),
            own("duration", "finance"),
            own("convexity", "finance"),
            own("accrued_interest", "finance"),
            own("black_scholes", "finance"),
            own("delta", "finance"),
            own("finance_gamma", "finance"),
            own("vega", "finance"),
            own("theta", "finance"),
            own("rho", "finance"),
            own("implied_volatility", "finance"),
            own("returns", "finance"),
            own("volatility", "finance"),
            own("drawdown", "finance"),
            own("sharpe", "finance"),
            own("value_at_risk", "finance"),
        ],
        prelude: "shared choice OptionKind is call, put;

shared record Installment {
    number as whole;
    payment as money;
    interest as money;
    principal as money;
    balance as money;
}
",
    },
    Module {
        name: "market",
        functions: &[
            own("round_to_tick", "market"),
            own("tick_below", "market"),
            own("tick_above", "market"),
            own("on_tick", "market"),
            own("ticks_between", "market"),
        ],
        prelude: "shared choice Side is buying, selling;

shared record Bar {
    time as time;
    open as money;
    high as money;
    low as money;
    close as money;
    volume as whole;
}

shared record Instrument {
    symbol as text;
    tick as money;
    multiplier as decimal;
    commission as money;
}

shared record Position {
    quantity as whole;
    average_price as money;
    profit as money;
}

shared record Order {
    side as Side;
    quantity as whole;
    price as money or missing;
}

shared record Refusal {
    order as Order;
    reason as text;
}

shared record Decision {
    orders as list of Order;
    refused as list of Refusal;
}

shared record Fill {
    time as time;
    side as Side;
    quantity as whole;
    price as money;
    commission as money;
}

shared record Backtest {
    start as money;
    finish as money;
    profit as money;
    growth as percent;
    drawdown as percent;
    fills as list of Fill;
    equity as list of money;
    refused as whole;
}
",
    },
];

/// Standard modules that later versions add.
pub const LATER_MODULES: &[(&str, &str)] = &[];

pub fn module(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}

/// The name a library function is known by inside a program: its name, the tag
/// separator, and the module whose copy it is.
pub fn tagged(name: &str, module: &str) -> String {
    format!("{name}{}{module}", crate::TAG)
}

/// The module and function of a tagged library name, if it is one.
pub fn split_tagged(name: &str) -> Option<(&str, &str)> {
    let (base, module) = name.split_once(crate::TAG)?;
    let m = self::module(module)?;
    m.functions
        .iter()
        .any(|(f, owner)| *f == base && *owner == module)
        .then_some((module, base))
}
