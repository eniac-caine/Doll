//! Lookups (Doll 0.10): `lookup { k to v; … }`, `lookup key in table`, `keys of` and
//! `values of`. `keyed by` is with the other list phrases, in `tables.rs`.

use crate::value::{Lookup, LookupError, Value};
use crate::{Interp, R, internal, problem};
use doll_syntax::ast::{Expr, ExprKind, LookupPart};
use std::sync::Arc;

/// A key as a program writes it: text in quotes.
pub(crate) fn shown_key(k: &Value) -> String {
    match k {
        Value::Text(t) => format!("{t:?}"),
        other => other.to_string(),
    }
}

impl<'p> Interp<'p, '_> {
    fn lookup_of(&mut self, e: &'p Expr) -> R<Arc<Lookup>> {
        match self.expr(e)? {
            Value::Lookup(l) => Ok(l),
            _ => Err(internal(e.span)),
        }
    }

    pub(crate) fn lookup_expr(&mut self, e: &'p Expr) -> R<Value> {
        Ok(match &e.kind {
            ExprKind::Lookup(written) => {
                let mut entries = Vec::with_capacity(written.len());
                for (k, v) in written {
                    entries.push((self.expr(k)?, self.expr(v)?));
                }
                match Lookup::new(entries) {
                    Ok(l) => Value::Lookup(Arc::new(l)),
                    Err(LookupError::Twice(k)) => {
                        return Err(problem(
                            format!("The key {} is in this lookup twice.", shown_key(&k)),
                            e.span,
                        )
                        .with_help("each key can have only one value"));
                    }
                    Err(LookupError::NotAKey) => return Err(internal(e.span)),
                }
            }
            ExprKind::LookupKey { key, table } => {
                let l = self.lookup_of(table)?;
                let k = self.expr(key)?;
                l.get(&k).cloned().unwrap_or(Value::Missing)
            }
            ExprKind::LookupPart { part, table } => {
                let l = self.lookup_of(table)?;
                let pick = |(k, v): &(Value, Value)| match part {
                    LookupPart::Keys => k.clone(),
                    LookupPart::Values => v.clone(),
                };
                Value::List(Arc::new(l.entries().iter().map(pick).collect()))
            }
            _ => return Err(internal(e.span)),
        })
    }
}
