//! Calling a program's formulas from outside Doll (Doll 0.9): `doll serve`, and through
//! it Python and Excel.
//!
//! A [`Session`] checks nothing itself: the program must have passed the type checker,
//! and each value given to a formula must already be of the kind its input declares.

use crate::value::Value;
use crate::{Interp, Options, Slot, Span, coerce, fix, native_for};
use doll_syntax::ast::{Param, Program, StmtKind};
use std::collections::HashMap;
use std::sync::Arc;

/// A formula of the program, as another program sees it.
#[derive(Debug, Clone)]
pub struct FormulaInfo<'p> {
    /// Its name as written, without the mark that tells files apart.
    pub name: String,
    pub params: &'p [Param],
    /// Where it is defined.
    pub span: Span,
}

/// A checked program whose formulas can be called one after another.
pub struct Session<'p> {
    program: &'p Program,
    options: Options,
    native: Option<Arc<doll_native::Native>>,
}

impl<'p> Session<'p> {
    /// Prepares `program`, compiling the formulas that can run as machine code once.
    pub fn new(program: &'p Program, options: Options) -> Session<'p> {
        let native = native_for(program, &options);
        Session {
            program,
            options,
            native,
        }
    }

    /// Every formula of the program, in the order they are written.
    pub fn formulas(&self) -> Vec<FormulaInfo<'p>> {
        self.program
            .statements
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Formula { name, params, .. } => Some(FormulaInfo {
                    name: doll_syntax::display_name(&name.text),
                    params: params.as_slice(),
                    span: name.span,
                }),
                _ => None,
            })
            .collect()
    }

    /// Calls formula `name` (as written, or with its file mark) with `args`. A formula
    /// that fails gives its reason; a problem that would stop a program gives its
    /// message.
    pub fn call(&self, name: &str, args: Vec<Value>) -> Result<Value, String> {
        let mut sink = std::io::sink();
        let mut interp =
            Interp::with_native(self.program, &mut sink, &self.options, self.native.clone());
        let key = interp
            .formulas
            .keys()
            .find(|k| **k == name || doll_syntax::display_name(k) == name)
            .copied()
            .ok_or_else(|| format!("There's no formula called `{name}`."))?;
        let (params, body, strategy) = interp.formulas[key];
        if params.len() != args.len() {
            return Err(format!(
                "`{name}` takes {} input{}, but this gives {}.",
                params.len(),
                if params.len() == 1 { "" } else { "s" },
                args.len()
            ));
        }
        if let Some(v) = interp.call_native(key, params, &args) {
            return Ok(v);
        }
        let mut scope = HashMap::new();
        for (param, v) in params.iter().zip(args) {
            let (v, decimals) = match &param.ty {
                Some(t) => {
                    let v = coerce(v, &t.kind);
                    let v = match t.decimals {
                        Some(n) => fix(v, n, &format!("`{}`", param.name.text), param.name.span)
                            .map_err(|d| d.message)?,
                        None => v,
                    };
                    (v, t.decimals)
                }
                None => (v, None),
            };
            scope.insert(param.name.text.as_str(), Slot { value: v, decimals });
        }
        if strategy {
            let position = params
                .get(1)
                .and_then(|p| scope.get(p.name.text.as_str()))
                .map(|s| s.value.clone())
                .ok_or_else(|| format!("`{name}` is a strategy without a position."))?;
            let span = params[0].name.span;
            return interp
                .run_strategy(body, scope, &position, span)
                .map_err(|d| doll_syntax::untag(&d.message));
        }
        interp.scopes = vec![scope];
        interp.formula_depth = 1;
        match interp.statements(&body.statements).map_err(|d| d.message)? {
            crate::Flow::Answer(Value::Failed(reason)) | crate::Flow::Fail(reason) => {
                Err(reason.to_string())
            }
            crate::Flow::Answer(v) => Ok(v),
            crate::Flow::Next => Err(format!("`{name}` finished without an answer.")),
        }
    }
}
