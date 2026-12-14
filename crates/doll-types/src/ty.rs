//! The kinds of value a Doll program works with.

/// The currency of an amount of money.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Currency {
    /// A currency written in the program, such as `USD`.
    Code(String),
    /// The currency of a formula's `money` inputs or a record's money fields: whatever
    /// the caller or maker passes in.
    Input,
}

impl Currency {
    pub fn name(&self) -> String {
        match self {
            Currency::Code(c) => c.clone(),
            Currency::Input => "the formula's currency".into(),
        }
    }
}

/// The kind of a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ty {
    Decimal,
    Whole,
    Approximate,
    Money(Currency),
    Percent,
    Text,
    YesNo,
    Date,
    /// A moment in time, to the nanosecond.
    Time,
    /// A seeded random number generator, from module `random`.
    Random,
    List(Box<Ty>),
    /// A matrix; every element has this kind.
    Matrix(Box<Ty>),
    /// A record. All its money shares one currency, carried here.
    Record {
        name: String,
        currency: Option<Currency>,
    },
    /// An option of a choice.
    Choice(String),
    /// A value that might be missing.
    Maybe(Box<Ty>),
    /// One group of `grouped by`: the `key` its items share, and those `items`.
    Group {
        key: Box<Ty>,
        item: Box<Ty>,
    },
    /// A lookup: values found by their keys, of the first kind.
    Lookup(Box<Ty>, Box<Ty>),
    /// The answer of a formula that can fail. It must be handled with `or else` or
    /// `or stop` straight away.
    Fallible(Box<Ty>),
    /// Not known: a formula input without a declared kind, or the result of a
    /// calculation that already has a reported problem. Never causes a second report.
    Unknown,
}

impl Ty {
    /// A phrase for messages, such as "an amount in USD".
    pub fn describe(&self) -> String {
        match self {
            Ty::Decimal => "a decimal number".into(),
            Ty::Whole => "a whole number".into(),
            Ty::Approximate => "an approximate number".into(),
            Ty::Money(Currency::Code(c)) => format!("an amount in {c}"),
            Ty::Money(Currency::Input) => "an amount of money".into(),
            Ty::Percent => "a percentage".into(),
            Ty::Text => "text".into(),
            Ty::YesNo => "yes or no".into(),
            Ty::Date => "a date".into(),
            Ty::Time => "a time".into(),
            Ty::Random => "a random generator".into(),
            Ty::List(t) => format!("a list of {}", t.plural()),
            Ty::Matrix(t) => format!("a matrix of {}", t.plural()),
            Ty::Record {
                name,
                currency: Some(Currency::Code(c)),
            } => format!("a `{name}` record in {c}"),
            Ty::Record { name, .. } => format!("a `{name}` record"),
            Ty::Choice(name) => format!("a `{name}` option"),
            Ty::Maybe(t) => format!("{} that might be missing", t.describe()),
            Ty::Group { key, item } => {
                format!("a group of {} by {}", item.plural(), key.describe())
            }
            Ty::Lookup(k, v) => format!("a lookup from {} to {}", k.plural(), v.plural()),
            Ty::Fallible(t) => format!("{} from a formula that can fail", t.describe()),
            Ty::Unknown => "a value".into(),
        }
    }

    /// The plural phrase, such as "amounts in USD".
    pub fn plural(&self) -> String {
        match self {
            Ty::Decimal => "decimal numbers".into(),
            Ty::Whole => "whole numbers".into(),
            Ty::Approximate => "approximate numbers".into(),
            Ty::Money(Currency::Code(c)) => format!("amounts in {c}"),
            Ty::Money(Currency::Input) => "amounts of money".into(),
            Ty::Percent => "percentages".into(),
            Ty::Text => "texts".into(),
            Ty::YesNo => "yes or no values".into(),
            Ty::Date => "dates".into(),
            Ty::Time => "times".into(),
            Ty::Random => "random generators".into(),
            Ty::List(t) => format!("lists of {}", t.plural()),
            Ty::Matrix(t) => format!("matrices of {}", t.plural()),
            Ty::Record { name, .. } => format!("`{name}` records"),
            Ty::Choice(name) => format!("`{name}` options"),
            Ty::Maybe(t) => format!("{} that might be missing", t.plural()),
            Ty::Group { item, .. } => format!("groups of {}", item.plural()),
            Ty::Lookup(k, v) => format!("lookups from {} to {}", k.plural(), v.plural()),
            Ty::Fallible(t) => format!("{} from formulas that can fail", t.plural()),
            Ty::Unknown => "values".into(),
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Ty::Decimal | Ty::Whole | Ty::Approximate)
    }

    /// Replaces the formula-input currency with a real one.
    pub fn with_currency(&self, currency: &Currency) -> Ty {
        match self {
            Ty::Money(Currency::Input) => Ty::Money(currency.clone()),
            Ty::Record {
                name,
                currency: Some(Currency::Input),
            } => Ty::Record {
                name: name.clone(),
                currency: Some(currency.clone()),
            },
            Ty::List(t) => Ty::List(Box::new(t.with_currency(currency))),
            Ty::Matrix(t) => Ty::Matrix(Box::new(t.with_currency(currency))),
            Ty::Maybe(t) => Ty::Maybe(Box::new(t.with_currency(currency))),
            Ty::Group { key, item } => Ty::Group {
                key: Box::new(key.with_currency(currency)),
                item: Box::new(item.with_currency(currency)),
            },
            Ty::Lookup(k, v) => Ty::Lookup(
                Box::new(k.with_currency(currency)),
                Box::new(v.with_currency(currency)),
            ),
            other => other.clone(),
        }
    }

    /// The currency of money, or of a record, list or missing value holding money.
    pub fn currency(&self) -> Option<&Currency> {
        match self {
            Ty::Money(c) => Some(c),
            Ty::Record { currency, .. } => currency.as_ref(),
            Ty::List(t) | Ty::Maybe(t) | Ty::Matrix(t) => t.currency(),
            Ty::Group { key, item } => item.currency().or_else(|| key.currency()),
            Ty::Lookup(k, v) => v.currency().or_else(|| k.currency()),
            _ => None,
        }
    }
}
