//! The kinds of value a Doll program works with.

use doll_syntax::ast::{Type, TypeKind};

/// The currency of an amount of money.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Currency {
    /// A currency written in the program, such as `USD`.
    Code(String),
    /// The currency of a formula's `money` inputs: whatever the caller passes in.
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
    List(Box<Ty>),
    /// Not known: a formula input without a declared kind, or the result of a
    /// calculation that already has a reported problem. Never causes a second report.
    Unknown,
}

impl Ty {
    /// The kind written in a program, such as `money` or `list of percent`.
    pub fn from_type(ty: &Type, currency: &Currency) -> Ty {
        match &ty.kind {
            TypeKind::Decimal => Ty::Decimal,
            TypeKind::Whole => Ty::Whole,
            TypeKind::Approximate => Ty::Approximate,
            TypeKind::Money => Ty::Money(currency.clone()),
            TypeKind::Percent => Ty::Percent,
            TypeKind::Text => Ty::Text,
            TypeKind::YesNo => Ty::YesNo,
            TypeKind::List(inner) => Ty::List(Box::new(Ty::from_type(inner, currency))),
        }
    }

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
            Ty::List(t) => format!("a list of {}", t.plural()),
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
            Ty::List(t) => format!("lists of {}", t.plural()),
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
            Ty::List(t) => Ty::List(Box::new(t.with_currency(currency))),
            other => other.clone(),
        }
    }

    /// The currency of money, or of a list of money.
    pub fn currency(&self) -> Option<&Currency> {
        match self {
            Ty::Money(c) => Some(c),
            Ty::List(t) => t.currency(),
            _ => None,
        }
    }
}
