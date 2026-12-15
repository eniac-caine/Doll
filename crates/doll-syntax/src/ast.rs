//! The syntax tree produced by the parser. See `docs/grammar.md` §3–5.

use crate::span::Span;
use std::fmt::Write;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub statements: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
    /// Marked `shared`: other files may use it.
    pub shared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtKind {
    /// `name is value [with N decimals];`
    Binding {
        name: Name,
        value: Expr,
        decimals: Option<u32>,
    },
    /// `name are a, b, c;`
    ListBinding { name: Name, items: Vec<Expr> },
    /// `name starts at value [with N decimals];`
    Variable {
        name: Name,
        value: Expr,
        decimals: Option<u32>,
    },
    /// `name becomes value;`
    Reassign { name: Name, value: Expr },
    /// `add amount to name;`
    Add { amount: Expr, target: Name },
    /// `subtract amount from name;`
    Subtract { amount: Expr, target: Name },
    /// `if c { } otherwise if c { } otherwise { }`
    If {
        branches: Vec<(Expr, Block)>,
        otherwise: Option<Block>,
    },
    /// `check subject { when … { } otherwise { } }`
    Check {
        subject: Expr,
        arms: Vec<WhenArm>,
        otherwise: Option<Block>,
    },
    /// `repeat count times { }`
    Repeat { count: Expr, body: Block },
    /// `repeat at most limit times until condition { } [otherwise { }]`: the body runs
    /// until the condition is `yes`, checked before each pass, but never more than
    /// `limit` times. If the limit is reached first, `otherwise` runs, or the program
    /// stops.
    RepeatUntil {
        limit: Expr,
        condition: Expr,
        body: Block,
        otherwise: Option<Block>,
    },
    /// `for each var from a to b { }`
    ForRange {
        var: Name,
        from: Expr,
        to: Expr,
        body: Block,
    },
    /// `for each var in list { }`, or `… at the same time { }` when `parallel`.
    ForIn {
        var: Name,
        list: Expr,
        body: Block,
        parallel: bool,
    },
    /// `formula name(params) { }`, or `realtime formula …`, or `strategy name(bars,
    /// position) { }`, which decides with `buy` and `sell` instead of answering.
    Formula {
        name: Name,
        params: Vec<Param>,
        body: Block,
        realtime: bool,
        strategy: bool,
    },
    /// `buy quantity [at price];` or `sell …`, inside a strategy.
    Order {
        side: Side,
        quantity: Expr,
        price: Option<Expr>,
    },
    /// `limit position to 100;`, at the top of a strategy.
    Limit { what: Name, value: Expr },
    /// `record Name { field as kind; … }`
    Record { name: Name, fields: Vec<Field> },
    /// `choice Name is a, b, c;`
    Choice { name: Name, options: Vec<Name> },
    /// `answer value;`
    Answer(Expr),
    /// `fail "reason";`
    Fail(Expr),
    /// `use …;`
    Use(Use),
    /// `test "name" { … }`
    Test { name: String, body: Block },
    /// `expect condition;`
    Expect(Expr),
    /// `show a, b;`
    Show(Vec<Expr>),
    /// `write sales to "out.csv" [sheet "…" | table "…"] [column "…"];`
    Write(Box<WriteData>),
    /// `chart line of a, b against x titled "…" to "out.svg";` (Doll 0.12)
    Chart(Box<ChartData>),
}

/// The side of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Side::Buy => "buy",
            Side::Sell => "sell",
        }
    }
}

/// How a chart draws its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartStyle {
    Line,
    Bars,
    Points,
}

impl ChartStyle {
    pub const WORDS: &[&str] = &["line", "bars", "points"];

    pub fn from_word(word: &str) -> Option<ChartStyle> {
        match word {
            "line" => Some(ChartStyle::Line),
            "bars" => Some(ChartStyle::Bars),
            "points" => Some(ChartStyle::Points),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            ChartStyle::Line => "line",
            ChartStyle::Bars => "bars",
            ChartStyle::Points => "points",
        }
    }
}

/// One series of a chart: its values, and the name its legend shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartSeries {
    pub values: Expr,
    /// From `named "…"`, or else the calculation as written.
    pub label: String,
}

/// What `chart … to` draws, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChartData {
    pub style: ChartStyle,
    pub series: Vec<ChartSeries>,
    /// `against …`: where each value goes along the bottom; 1, 2, 3, … without it.
    pub against: Option<Expr>,
    /// `titled "…"`
    pub title: Option<Expr>,
    /// The .svg file, relative to the file that contains the statement.
    pub path: Expr,
    /// The folder of the file that contains the statement; filled in by the loader.
    pub folder: String,
}

/// The limits a strategy can declare.
pub const LIMITS: &[&str] = &["position", "order", "loss"];

/// What `write … to` writes, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteData {
    /// The list to write: records (one row each) or single values (one column).
    pub value: Expr,
    /// The file: text, relative to the file that contains the statement.
    pub path: Expr,
    /// `sheet "…"` or `table "…"`.
    pub place: Option<(ReadPlace, String)>,
    /// `column "…"`: the column name for a list of single values.
    pub column: Option<String>,
    /// The folder of the file that contains the statement, with `/` separators; empty
    /// for the current folder. Filled in by the loader.
    pub folder: String,
    /// The kind of each item, filled in by the type checker, so that even an empty list
    /// is written with the right columns.
    pub item_kind: std::sync::OnceLock<TypeKind>,
}

/// One key of `sorted by`: a calculation on each item, or the item itself when `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortKey {
    pub key: Option<Box<Expr>>,
    pub descending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhenArm {
    pub patterns: Vec<Pattern>,
    pub body: Block,
}

/// A single value, or a range `low to high`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    pub low: Expr,
    pub high: Option<Expr>,
}

/// What a `use` brings in, and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// The names listed before `from`, each with its optional `as` name. Empty means
    /// everything the file or module shares.
    pub names: Vec<(Name, Option<Name>)>,
    pub source: UseSource,
    /// `use "file.doll" as x;`
    pub alias: Option<Name>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UseSource {
    /// `"loans.doll"`: a path relative to the file with the `use`.
    File { path: String, span: Span },
    /// `maths`: a standard library module.
    Module(Name),
}

/// A field of a record: `balance as money with 2 decimals;`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: Name,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: Name,
    pub ty: Option<Type>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Type {
    pub kind: TypeKind,
    /// `with N decimals`, allowed on record fields and formula inputs.
    pub decimals: Option<u32>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeKind {
    Decimal,
    Whole,
    Approximate,
    Money,
    Percent,
    Text,
    YesNo,
    List(Box<Type>),
    Date,
    /// A moment in time, to the nanosecond.
    Time,
    /// A random number generator, from module `random`.
    Random,
    /// `matrix` (of decimals) or `matrix of approximate`.
    Matrix(Box<Type>),
    /// A record or choice, by name.
    Named(String),
    /// `kind or missing`
    Maybe(Box<Type>),
    /// `lookup from text to money`: values found by their keys.
    Lookup(Box<Type>, Box<Type>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// Digits without underscores, such as `1000.50`.
    Number(String),
    /// `19.99 USD`
    Money {
        amount: String,
        currency: String,
    },
    /// `8%`: the number before `%`.
    Percent(String),
    Text(String),
    YesNo(bool),
    Name(String),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `value as type`
    As {
        value: Box<Expr>,
        ty: Type,
    },
    /// `name(args)`
    Call {
        callee: Name,
        args: Vec<Expr>,
    },
    /// `round [mode] value to places decimals`
    Round {
        mode: RoundMode,
        value: Box<Expr>,
        places: u32,
    },
    /// `convert value to CUR at rate`
    Convert {
        value: Box<Expr>,
        currency: String,
        rate: Box<Expr>,
    },
    /// `split value into parts`
    Split {
        value: Box<Expr>,
        parts: Box<Expr>,
    },
    /// `item index of list`
    Item {
        index: Box<Expr>,
        list: Box<Expr>,
    },
    /// `total of list`, `average of list`, …
    Aggregate {
        kind: Aggregate,
        list: Box<Expr>,
    },
    /// `value of money`
    ValueOf(Box<Expr>),
    /// `text of x`: the value written as `show` writes it.
    TextOf(Box<Expr>),
    /// `record.field`
    Field {
        value: Box<Expr>,
        field: Name,
    },
    /// `Account with id "A-1", balance 10 USD`
    Construct {
        record: Name,
        fields: Vec<(Name, Expr)>,
    },
    /// `missing`
    Missing,
    /// `value is missing`, or `value is not missing` when `negated`.
    IsMissing {
        value: Box<Expr>,
        negated: bool,
    },
    /// `value or else fallback`
    OrElse {
        value: Box<Expr>,
        fallback: Box<Expr>,
    },
    /// `value or stop`
    OrStop(Box<Expr>),
    /// `2026-12-03`
    Date {
        year: i32,
        month: u32,
        day: u32,
    },
    /// `30 days after d`, `2 months before d`
    DateShift {
        amount: Box<Expr>,
        unit: DateUnit,
        later: bool,
        date: Box<Expr>,
    },
    /// `days between a and b`
    DaysBetween {
        from: Box<Expr>,
        to: Box<Expr>,
    },
    /// `2026-12-13 14:30 UTC` or `2026-12-13 09:30 in "America/New_York"`: a moment.
    Time {
        year: i32,
        month: u32,
        day: u32,
        /// Nanoseconds after midnight, on the clock of the zone.
        nanos: u64,
        /// The time zone; `None` is UTC.
        zone: Option<String>,
    },
    /// `seconds between a and b`, for two times.
    SecondsBetween {
        from: Box<Expr>,
        to: Box<Expr>,
    },
    /// `is business day d`
    BusinessDay(Box<Expr>),
    /// `year of d`, `month of d`, `day of d`
    DatePart {
        part: DatePart,
        date: Box<Expr>,
    },
    /// `random with seed 42`
    NewRandom(Box<Expr>),
    /// `next normal from rng`, `next uniform from rng`
    NextRandom {
        distribution: Distribution,
        generator: Name,
    },
    /// `derivative of E by x at v`, `second derivative of E by x at v`
    Derivative {
        second: bool,
        expr: Box<Expr>,
        var: Name,
        at: Box<Expr>,
    },
    /// `gradient of E by x, y at a, b`
    Gradient {
        expr: Box<Expr>,
        vars: Vec<Name>,
        at: Vec<Expr>,
    },
    /// `integral of E by x from a to b [with tolerance t]`
    Integral {
        expr: Box<Expr>,
        var: Name,
        from: Bound,
        to: Bound,
        tolerance: Option<Box<Expr>>,
    },
    /// `solve E1 == E2 by x between a and b`, `… starting at v`
    Solve {
        left: Box<Expr>,
        right: Box<Expr>,
        var: Name,
        search: Search,
    },
    /// `minimise E by x between a and b`, `maximise …`
    Optimise {
        maximise: bool,
        expr: Box<Expr>,
        var: Name,
        low: Box<Expr>,
        high: Box<Expr>,
    },
    /// `matrix { 2, 1; 1, 3; }`
    Matrix(Vec<Vec<Expr>>),
    /// Matrix and vector phrases, such as `transpose of m` or `solve m with v`.
    MatrixOp {
        op: MatrixOp,
        args: Vec<Expr>,
    },
    /// Phrases of module `signal`, such as `convolve a with b`.
    Signal {
        op: SignalOp,
        args: Vec<Expr>,
    },
    /// `read from "sales.csv" as Sale [in USD] [sheet "…" | table "…" | query "…"]
    /// [column "…"]`
    Read(Box<ReadData>),
    /// `sales where amount > 100 USD`: the items for which the condition is `yes`.
    Where {
        list: Box<Expr>,
        condition: Box<Expr>,
    },
    /// `sales sorted by amount descending then region`, or `prices sorted`.
    Sorted {
        list: Box<Expr>,
        keys: Vec<SortKey>,
    },
    /// `sales grouped by region`: a list of groups, each with a `key` and its `items`.
    Grouped {
        list: Box<Expr>,
        key: Box<Expr>,
    },
    /// `each amount * 2 in sales`: the calculation worked out for every item.
    Each {
        value: Box<Expr>,
        list: Box<Expr>,
    },
    /// `lookup { "EUR" to 1.08; "GBP" to 1.27; }`: keys and their values.
    Lookup(Vec<(Expr, Expr)>),
    /// `accounts keyed by id`: a lookup from each item's key to the item.
    Keyed {
        list: Box<Expr>,
        key: Box<Expr>,
    },
    /// `lookup key in table`: the value for a key, or missing.
    LookupKey {
        key: Box<Expr>,
        table: Box<Expr>,
    },
    /// `keys of table`, `values of table`
    LookupPart {
        part: LookupPart,
        table: Box<Expr>,
    },
    /// `backtest strategy over bars for instrument starting with cash`
    Backtest {
        strategy: Name,
        bars: Box<Expr>,
        instrument: Box<Expr>,
        cash: Box<Expr>,
    },
}

/// `keys of` or `values of` a lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookupPart {
    Keys,
    Values,
}

impl ExprKind {
    /// The list a list phrase works through, and the calculations worked out for each
    /// of its items, where a record's fields and `it` name the item.
    pub fn per_item(&self) -> Option<(&Expr, Vec<&Expr>)> {
        match self {
            ExprKind::Where { list, condition } => Some((list, vec![condition])),
            ExprKind::Sorted { list, keys } => {
                Some((list, keys.iter().filter_map(|k| k.key.as_deref()).collect()))
            }
            ExprKind::Grouped { list, key } => Some((list, vec![key])),
            ExprKind::Keyed { list, key } => Some((list, vec![key])),
            ExprKind::Each { value, list } => Some((list, vec![value])),
            _ => None,
        }
    }
}

/// What `read from` reads, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadData {
    /// The file: text, relative to the file that contains the phrase.
    pub path: Expr,
    /// A record (one per row) or a single kind (one per cell of one column).
    pub ty: Type,
    /// `in USD`: the currency of the money it reads.
    pub currency: Option<String>,
    /// `sheet "…"`, `table "…"` or `query "…"`.
    pub place: Option<(ReadPlace, String)>,
    /// `column "…"`, for a single kind.
    pub column: Option<String>,
    /// The folder of the file that contains the phrase, with `/` separators; empty for
    /// the current folder. Filled in by the loader.
    pub folder: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadPlace {
    Sheet,
    Table,
    Query,
}

impl ReadPlace {
    pub fn word(self) -> &'static str {
        match self {
            ReadPlace::Sheet => "sheet",
            ReadPlace::Table => "table",
            ReadPlace::Query => "query",
        }
    }
}

/// A limit of an integral.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    Value(Box<Expr>),
    Infinity,
    MinusInfinity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Search {
    /// Brent's method within `[low, high]`.
    Between(Box<Expr>, Box<Expr>),
    /// Newton's method from a starting value.
    StartingAt(Box<Expr>),
}

/// The arguments each phrase takes are listed with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixOp {
    /// `identity n`
    Identity,
    /// `zeros r by c`
    Zeros,
    /// `matrix from rows r1, r2, …`
    FromRows,
    /// `rows of m`
    Rows,
    /// `columns of m`
    Columns,
    /// `transpose of m`
    Transpose,
    /// `row i of m`
    Row,
    /// `column j of m`
    Column,
    /// `item r, c of m`
    Element,
    /// `determinant of m`
    Determinant,
    /// `inverse of m`
    Inverse,
    /// `solve m with v`
    LinearSolve,
    /// `dot of u and v`
    Dot,
    /// `norm of v`
    Norm,
    /// `cross of u and v`
    Cross,
    /// `elementwise product of a and b`
    ElementwiseProduct,
    /// `elementwise quotient of a and b`
    ElementwiseQuotient,
    /// `covariance matrix of m` (module `stats`)
    CovarianceMatrix,
    /// `correlation matrix of m` (module `stats`)
    CorrelationMatrix,
}

impl MatrixOp {
    pub fn word(self) -> &'static str {
        match self {
            MatrixOp::Identity => "identity",
            MatrixOp::Zeros => "zeros",
            MatrixOp::FromRows => "matrix from rows",
            MatrixOp::Rows => "rows of",
            MatrixOp::Columns => "columns of",
            MatrixOp::Transpose => "transpose of",
            MatrixOp::Row => "row … of",
            MatrixOp::Column => "column … of",
            MatrixOp::Element => "item … of",
            MatrixOp::Determinant => "determinant of",
            MatrixOp::Inverse => "inverse of",
            MatrixOp::LinearSolve => "solve … with",
            MatrixOp::Dot => "dot of",
            MatrixOp::Norm => "norm of",
            MatrixOp::Cross => "cross of",
            MatrixOp::ElementwiseProduct => "elementwise product of",
            MatrixOp::ElementwiseQuotient => "elementwise quotient of",
            MatrixOp::CovarianceMatrix => "covariance matrix of",
            MatrixOp::CorrelationMatrix => "correlation matrix of",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalOp {
    /// `convolve a with b`
    Convolve,
    /// `convolve a with b keeping size`
    ConvolveSame,
    /// `correlate a with b`
    Correlate,
    /// `moving average of x over n`
    MovingAverage,
    /// `exponential average of x with weight w`
    ExponentialAverage,
    /// `difference of x`
    Difference,
    /// `cumulative total of x`
    CumulativeTotal,
    /// `lag x by n`
    Lag,
}

impl SignalOp {
    pub fn word(self) -> &'static str {
        match self {
            SignalOp::Convolve | SignalOp::ConvolveSame => "convolve",
            SignalOp::Correlate => "correlate",
            SignalOp::MovingAverage => "moving average of",
            SignalOp::ExponentialAverage => "exponential average of",
            SignalOp::Difference => "difference of",
            SignalOp::CumulativeTotal => "cumulative total of",
            SignalOp::Lag => "lag",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateUnit {
    Days,
    Weeks,
    Months,
    Years,
    /// The units below are for times only.
    Hours,
    Minutes,
    Seconds,
    Milliseconds,
}

impl DateUnit {
    pub fn from_word(word: &str) -> Option<DateUnit> {
        Some(match word {
            "day" | "days" => DateUnit::Days,
            "week" | "weeks" => DateUnit::Weeks,
            "month" | "months" => DateUnit::Months,
            "year" | "years" => DateUnit::Years,
            "hour" | "hours" => DateUnit::Hours,
            "minute" | "minutes" => DateUnit::Minutes,
            "second" | "seconds" => DateUnit::Seconds,
            "millisecond" | "milliseconds" => DateUnit::Milliseconds,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            DateUnit::Days => "days",
            DateUnit::Weeks => "weeks",
            DateUnit::Months => "months",
            DateUnit::Years => "years",
            DateUnit::Hours => "hours",
            DateUnit::Minutes => "minutes",
            DateUnit::Seconds => "seconds",
            DateUnit::Milliseconds => "milliseconds",
        }
    }

    /// Nanoseconds in one unit, for units of fixed length (not months or years).
    pub fn nanos(self) -> Option<i64> {
        Some(match self {
            DateUnit::Milliseconds => 1_000_000,
            DateUnit::Seconds => 1_000_000_000,
            DateUnit::Minutes => 60_000_000_000,
            DateUnit::Hours => 3_600_000_000_000,
            DateUnit::Days => 86_400_000_000_000,
            DateUnit::Weeks => 604_800_000_000_000,
            DateUnit::Months | DateUnit::Years => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatePart {
    Year,
    Month,
    Day,
}

impl DatePart {
    pub fn word(self) -> &'static str {
        match self {
            DatePart::Year => "year",
            DatePart::Month => "month",
            DatePart::Day => "day",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Distribution {
    /// Standard normal: mean 0, standard deviation 1.
    Normal,
    /// Uniform between 0 (included) and 1 (not included).
    Uniform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Negate,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Or => "or",
            BinaryOp::And => "and",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::Greater => ">",
            BinaryOp::LessEqual => "<=",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Power => "^",
        }
    }
}

/// How `round` treats a value exactly halfway between two results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundMode {
    /// Banker's rounding: halves go to the even digit. The default.
    HalfEven,
    HalfUp,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    Total,
    Average,
    Largest,
    Smallest,
    Count,
    Median,
    /// Module `stats`.
    StandardDeviation,
    /// Module `stats`.
    Variance,
    /// Module `stats`.
    Range,
    /// Module `stats`: the three quartiles as a list.
    Quartiles,
    /// The first item, or missing for an empty list.
    First,
    /// The last item, or missing for an empty list.
    Last,
}

impl Aggregate {
    pub fn from_word(word: &str) -> Option<Aggregate> {
        Some(match word {
            "total" => Aggregate::Total,
            "average" => Aggregate::Average,
            "largest" => Aggregate::Largest,
            "smallest" => Aggregate::Smallest,
            "count" => Aggregate::Count,
            "median" => Aggregate::Median,
            "variance" => Aggregate::Variance,
            "range" => Aggregate::Range,
            "quartiles" => Aggregate::Quartiles,
            "first" => Aggregate::First,
            "last" => Aggregate::Last,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Aggregate::Total => "total",
            Aggregate::Average => "average",
            Aggregate::Largest => "largest",
            Aggregate::Smallest => "smallest",
            Aggregate::Count => "count",
            Aggregate::Median => "median",
            Aggregate::StandardDeviation => "standard deviation",
            Aggregate::Variance => "variance",
            Aggregate::Range => "range",
            Aggregate::Quartiles => "quartiles",
            Aggregate::First => "first",
            Aggregate::Last => "last",
        }
    }

    /// Whether the phrase comes from module `stats`.
    pub fn needs_stats(self) -> bool {
        matches!(
            self,
            Aggregate::StandardDeviation
                | Aggregate::Variance
                | Aggregate::Range
                | Aggregate::Quartiles
        )
    }
}

// ----- compact text form, used by tests and `doll parse` -----

impl Type {
    pub fn to_text(&self) -> String {
        match &self.kind {
            TypeKind::Decimal => "decimal".into(),
            TypeKind::Whole => "whole".into(),
            TypeKind::Approximate => "approximate".into(),
            TypeKind::Money => "money".into(),
            TypeKind::Percent => "percent".into(),
            TypeKind::Text => "text".into(),
            TypeKind::YesNo => "yes_no".into(),
            TypeKind::List(inner) => format!("list of {}", inner.to_text()),
            TypeKind::Date => "date".into(),
            TypeKind::Time => "time".into(),
            TypeKind::Matrix(inner) => format!("matrix of {}", inner.to_text()),
            TypeKind::Random => "random".into(),
            TypeKind::Named(n) => crate::display_name(n),
            TypeKind::Maybe(inner) => format!("{} or missing", inner.to_text()),
            TypeKind::Lookup(k, v) => format!("lookup from {} to {}", k.to_text(), v.to_text()),
        }
    }
}

impl Expr {
    /// A fully bracketed form that shows how the expression was grouped, such as
    /// `(+ 1 (* 2 3))`.
    pub fn to_sexpr(&self) -> String {
        match &self.kind {
            ExprKind::Number(n) => n.clone(),
            ExprKind::Money { amount, currency } => format!("{amount} {currency}"),
            ExprKind::Percent(p) => format!("{p}%"),
            ExprKind::Text(t) => format!("{t:?}"),
            ExprKind::YesNo(b) => if *b { "yes" } else { "no" }.into(),
            ExprKind::Name(n) => n.clone(),
            ExprKind::Unary { op, operand } => {
                let op = match op {
                    UnaryOp::Negate => "-",
                    UnaryOp::Not => "not",
                };
                format!("({op} {})", operand.to_sexpr())
            }
            ExprKind::Binary { op, left, right } => {
                format!("({} {} {})", op.symbol(), left.to_sexpr(), right.to_sexpr())
            }
            ExprKind::As { value, ty } => format!("(as {} {})", value.to_sexpr(), ty.to_text()),
            ExprKind::Call { callee, args } => {
                let mut s = format!("(call {}", callee.text);
                for a in args {
                    let _ = write!(s, " {}", a.to_sexpr());
                }
                s.push(')');
                s
            }
            ExprKind::Round {
                mode,
                value,
                places,
            } => {
                let mode = match mode {
                    RoundMode::HalfEven => "round",
                    RoundMode::HalfUp => "round-half-up",
                    RoundMode::Up => "round-up",
                    RoundMode::Down => "round-down",
                };
                format!("({mode} {} {places})", value.to_sexpr())
            }
            ExprKind::Convert {
                value,
                currency,
                rate,
            } => format!(
                "(convert {} {currency} {})",
                value.to_sexpr(),
                rate.to_sexpr()
            ),
            ExprKind::Split { value, parts } => {
                format!("(split {} {})", value.to_sexpr(), parts.to_sexpr())
            }
            ExprKind::Item { index, list } => {
                format!("(item {} {})", index.to_sexpr(), list.to_sexpr())
            }
            ExprKind::Aggregate { kind, list } => {
                format!("({} {})", kind.word(), list.to_sexpr())
            }
            ExprKind::ValueOf(e) => format!("(value {})", e.to_sexpr()),
            ExprKind::TextOf(e) => format!("(text {})", e.to_sexpr()),
            ExprKind::Field { value, field } => format!("(. {} {})", value.to_sexpr(), field.text),
            ExprKind::Construct { record, fields } => {
                let mut s = format!("(new {}", record.text);
                for (name, value) in fields {
                    let _ = write!(s, " ({} {})", name.text, value.to_sexpr());
                }
                s.push(')');
                s
            }
            ExprKind::Missing => "missing".into(),
            ExprKind::IsMissing { value, negated } => format!(
                "({} {})",
                if *negated { "present" } else { "missing?" },
                value.to_sexpr()
            ),
            ExprKind::OrElse { value, fallback } => {
                format!("(or-else {} {})", value.to_sexpr(), fallback.to_sexpr())
            }
            ExprKind::OrStop(value) => format!("(or-stop {})", value.to_sexpr()),
            ExprKind::Date { year, month, day } => format!("{year:04}-{month:02}-{day:02}"),
            ExprKind::DateShift {
                amount,
                unit,
                later,
                date,
            } => format!(
                "({} {} {} {})",
                if *later { "after" } else { "before" },
                amount.to_sexpr(),
                unit.word(),
                date.to_sexpr()
            ),
            ExprKind::DaysBetween { from, to } => {
                format!("(days-between {} {})", from.to_sexpr(), to.to_sexpr())
            }
            ExprKind::SecondsBetween { from, to } => {
                format!("(seconds-between {} {})", from.to_sexpr(), to.to_sexpr())
            }
            ExprKind::Time {
                year,
                month,
                day,
                nanos,
                zone,
            } => {
                let secs = nanos / 1_000_000_000;
                let frac = nanos % 1_000_000_000;
                let mut s = format!(
                    "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
                    secs / 3600,
                    secs / 60 % 60,
                    secs % 60
                );
                if frac > 0 {
                    let _ = write!(s, ".{frac:09}");
                }
                match zone {
                    Some(z) => {
                        let _ = write!(s, "[{z}]");
                    }
                    None => s.push('Z'),
                }
                s
            }
            ExprKind::BusinessDay(d) => format!("(business-day {})", d.to_sexpr()),
            ExprKind::DatePart { part, date } => format!("({} {})", part.word(), date.to_sexpr()),
            ExprKind::NewRandom(seed) => format!("(random {})", seed.to_sexpr()),
            ExprKind::Derivative {
                second,
                expr,
                var,
                at,
            } => format!(
                "({} {} {} {})",
                if *second { "d2" } else { "d" },
                expr.to_sexpr(),
                var.text,
                at.to_sexpr()
            ),
            ExprKind::Gradient { expr, vars, at } => format!(
                "(gradient {} [{}] [{}])",
                expr.to_sexpr(),
                vars.iter()
                    .map(|v| v.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                at.iter()
                    .map(|e| e.to_sexpr())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            ExprKind::Integral {
                expr,
                var,
                from,
                to,
                tolerance,
            } => {
                let bound = |b: &Bound| match b {
                    Bound::Value(e) => e.to_sexpr(),
                    Bound::Infinity => "inf".into(),
                    Bound::MinusInfinity => "-inf".into(),
                };
                let mut s = format!(
                    "(integral {} {} {} {}",
                    expr.to_sexpr(),
                    var.text,
                    bound(from),
                    bound(to)
                );
                if let Some(t) = tolerance {
                    let _ = write!(s, " tol {}", t.to_sexpr());
                }
                s.push(')');
                s
            }
            ExprKind::Solve {
                left,
                right,
                var,
                search,
            } => match search {
                Search::Between(a, b) => format!(
                    "(solve {} {} {} between {} {})",
                    left.to_sexpr(),
                    right.to_sexpr(),
                    var.text,
                    a.to_sexpr(),
                    b.to_sexpr()
                ),
                Search::StartingAt(v) => format!(
                    "(solve {} {} {} from {})",
                    left.to_sexpr(),
                    right.to_sexpr(),
                    var.text,
                    v.to_sexpr()
                ),
            },
            ExprKind::Optimise {
                maximise,
                expr,
                var,
                low,
                high,
            } => format!(
                "({} {} {} {} {})",
                if *maximise { "max" } else { "min" },
                expr.to_sexpr(),
                var.text,
                low.to_sexpr(),
                high.to_sexpr()
            ),
            ExprKind::Matrix(rows) => format!(
                "(matrix {})",
                rows.iter()
                    .map(|r| r.iter().map(|e| e.to_sexpr()).collect::<Vec<_>>().join(" "))
                    .collect::<Vec<_>>()
                    .join(" ; ")
            ),
            ExprKind::MatrixOp { op, args } => format!(
                "({} {})",
                op.word(),
                args.iter()
                    .map(|e| e.to_sexpr())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            ExprKind::Signal { op, args } => format!(
                "({}{} {})",
                op.word(),
                if *op == SignalOp::ConvolveSame {
                    " same"
                } else {
                    ""
                },
                args.iter()
                    .map(|e| e.to_sexpr())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
            ExprKind::Read(r) => {
                let mut s = format!("(read {} {}", r.path.to_sexpr(), r.ty.to_text());
                if let Some(c) = &r.currency {
                    let _ = write!(s, " in {c}");
                }
                if let Some((place, name)) = &r.place {
                    let _ = write!(s, " {} {name:?}", place.word());
                }
                if let Some(c) = &r.column {
                    let _ = write!(s, " column {c:?}");
                }
                s.push(')');
                s
            }
            ExprKind::Where { list, condition } => {
                format!("(where {} {})", list.to_sexpr(), condition.to_sexpr())
            }
            ExprKind::Sorted { list, keys } => {
                let mut s = format!("(sorted {}", list.to_sexpr());
                for k in keys {
                    let key = k.key.as_ref().map_or("it".into(), |e| e.to_sexpr());
                    let _ = write!(s, " {key}{}", if k.descending { " desc" } else { "" });
                }
                s.push(')');
                s
            }
            ExprKind::Grouped { list, key } => {
                format!("(grouped {} {})", list.to_sexpr(), key.to_sexpr())
            }
            ExprKind::Keyed { list, key } => {
                format!("(keyed {} {})", list.to_sexpr(), key.to_sexpr())
            }
            ExprKind::Lookup(entries) => {
                let mut s = "(lookup".to_string();
                for (k, v) in entries {
                    let _ = write!(s, " ({} {})", k.to_sexpr(), v.to_sexpr());
                }
                s.push(')');
                s
            }
            ExprKind::LookupKey { key, table } => {
                format!("(lookup-key {} {})", key.to_sexpr(), table.to_sexpr())
            }
            ExprKind::LookupPart { part, table } => format!(
                "({} {})",
                match part {
                    LookupPart::Keys => "keys",
                    LookupPart::Values => "values",
                },
                table.to_sexpr()
            ),
            ExprKind::Each { value, list } => {
                format!("(each {} {})", value.to_sexpr(), list.to_sexpr())
            }
            ExprKind::Backtest {
                strategy,
                bars,
                instrument,
                cash,
            } => format!(
                "(backtest {} {} {} {})",
                strategy.text,
                bars.to_sexpr(),
                instrument.to_sexpr(),
                cash.to_sexpr()
            ),
            ExprKind::NextRandom {
                distribution,
                generator,
            } => format!(
                "(next {} {})",
                match distribution {
                    Distribution::Normal => "normal",
                    Distribution::Uniform => "uniform",
                },
                generator.text
            ),
        }
    }
}
