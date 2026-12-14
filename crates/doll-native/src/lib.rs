//! Native machine code for Doll formulas (Doll 0.6).
//!
//! Formulas whose inputs are declared `whole`, `approximate` or `yes_no`, and which work
//! only with those kinds, are compiled to the computer's own machine code with
//! Cranelift when a program starts. Everything else stays in the interpreter.
//!
//! Native code gives exactly the interpreter's answers: whole numbers use the same
//! overflow checks, approximate numbers the same IEEE operations and the same `libm`
//! functions, in the same order. Whenever something would stop the program (an
//! overflow, a result that isn't a number, `fail`), native code just says so, and the
//! interpreter works that call out itself, so every message is the interpreter's own.
//! A formula has no side effects, so working it out twice changes nothing.

mod generate;
mod jit;

use doll_syntax::ast::{Block, Expr, ExprKind, Param, Program, Stmt, StmtKind, TypeKind};
use std::collections::{HashMap, HashSet};

/// The kinds native code works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Whole,
    Approx,
    YesNo,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Whole => "whole",
            Kind::Approx => "approximate",
            Kind::YesNo => "yes_no",
        }
    }
}

/// A formula compiled to machine code.
#[derive(Debug, Clone)]
pub struct Compiled {
    pub params: Vec<Kind>,
    pub answer: Kind,
    /// Where its code is. The code lives as long as the program.
    addr: usize,
}

impl Compiled {
    /// Calls the formula with its inputs as raw bits (`f64::to_bits` for approximate
    /// numbers, 0 or 1 for yes/no). `None` means the interpreter must work this call out.
    pub fn call(&self, args: &[u64]) -> Option<u64> {
        if args.len() != self.params.len() {
            return None;
        }
        jit::call(self.addr, args)
    }
}

/// The native code of one program.
#[derive(Debug, Default)]
pub struct Native {
    compiled: HashMap<String, Compiled>,
    /// Formulas that stay in the interpreter, and why.
    pub interpreted: Vec<(String, String)>,
}

impl Native {
    /// Compiles every formula of `program` that can be compiled. `decimal_to_f64` turns
    /// a written number into an approximate number the way the interpreter does.
    pub fn compile(program: &Program, decimal_to_f64: &dyn Fn(&str) -> Option<f64>) -> Native {
        let formulas: Vec<(&str, &[Param], &Block)> = program
            .statements
            .iter()
            .filter_map(|s| match &s.kind {
                StmtKind::Formula {
                    name, params, body, ..
                } => Some((name.text.as_str(), params.as_slice(), body)),
                _ => None,
            })
            .collect();
        if formulas.is_empty() {
            return Native::default();
        }
        let mut jit = match jit::Jit::new() {
            Ok(j) => j,
            Err(why) => {
                return Native {
                    compiled: HashMap::new(),
                    interpreted: formulas
                        .iter()
                        .map(|(n, ..)| (n.to_string(), why.clone()))
                        .collect(),
                };
            }
        };

        // Callees before callers. Formulas never use themselves, so this always ends.
        let by_name: HashMap<&str, usize> =
            formulas.iter().enumerate().map(|(i, f)| (f.0, i)).collect();
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        fn visit(
            i: usize,
            formulas: &[(&str, &[Param], &Block)],
            by_name: &HashMap<&str, usize>,
            seen: &mut HashSet<usize>,
            order: &mut Vec<usize>,
        ) {
            if !seen.insert(i) {
                return;
            }
            let mut called = Vec::new();
            calls_in_block(formulas[i].2, &mut called);
            for c in called {
                if let Some(&j) = by_name.get(c.as_str()) {
                    visit(j, formulas, by_name, seen, order);
                }
            }
            order.push(i);
        }
        for i in 0..formulas.len() {
            visit(i, &formulas, &by_name, &mut seen, &mut order);
        }

        let mut defined: HashMap<String, generate::Callee> = HashMap::new();
        let mut interpreted = Vec::new();
        for i in order {
            let (name, params, body) = formulas[i];
            match generate::formula(&mut jit, name, params, body, &defined, decimal_to_f64) {
                Ok(callee) => {
                    defined.insert(name.to_string(), callee);
                }
                Err(why) => interpreted.push((name.to_string(), why)),
            }
        }
        let addrs = match jit.finish() {
            Ok(a) => a,
            Err(why) => {
                interpreted.extend(defined.into_keys().map(|n| (n, why.clone())));
                return Native {
                    compiled: HashMap::new(),
                    interpreted,
                };
            }
        };
        let compiled = defined
            .into_iter()
            .filter_map(|(name, c)| {
                addrs.get(&c.id).map(|&addr| {
                    (
                        name,
                        Compiled {
                            params: c.params,
                            answer: c.answer,
                            addr,
                        },
                    )
                })
            })
            .collect();
        interpreted.sort();
        Native {
            compiled,
            interpreted,
        }
    }

    pub fn get(&self, name: &str) -> Option<&Compiled> {
        self.compiled.get(name)
    }

    /// The names of the compiled formulas, sorted.
    pub fn compiled_names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.compiled.keys().map(String::as_str).collect();
        names.sort();
        names
    }
}

/// The kind of a formula input, if native code can take it.
pub(crate) fn param_kind(ty: &Option<doll_syntax::ast::Type>) -> Option<Kind> {
    let t = ty.as_ref()?;
    if t.decimals.is_some() {
        return None;
    }
    match t.kind {
        TypeKind::Whole => Some(Kind::Whole),
        TypeKind::Approximate => Some(Kind::Approx),
        TypeKind::YesNo => Some(Kind::YesNo),
        _ => None,
    }
}

fn calls_in_block(b: &Block, out: &mut Vec<String>) {
    for s in &b.statements {
        calls_in_stmt(s, out);
    }
}

fn calls_in_stmt(s: &Stmt, out: &mut Vec<String>) {
    let mut e = |x: &Expr| calls_in_expr(x, out);
    match &s.kind {
        StmtKind::Binding { value, .. }
        | StmtKind::Variable { value, .. }
        | StmtKind::Reassign { value, .. }
        | StmtKind::Answer(value) => e(value),
        StmtKind::Add { amount, .. } | StmtKind::Subtract { amount, .. } => e(amount),
        StmtKind::If {
            branches,
            otherwise,
        } => {
            for (c, b) in branches {
                calls_in_expr(c, out);
                calls_in_block(b, out);
            }
            if let Some(b) = otherwise {
                calls_in_block(b, out);
            }
        }
        StmtKind::Check {
            subject,
            arms,
            otherwise,
        } => {
            calls_in_expr(subject, out);
            for arm in arms {
                for p in &arm.patterns {
                    calls_in_expr(&p.low, out);
                    if let Some(h) = &p.high {
                        calls_in_expr(h, out);
                    }
                }
                calls_in_block(&arm.body, out);
            }
            if let Some(b) = otherwise {
                calls_in_block(b, out);
            }
        }
        StmtKind::Repeat { count, body } => {
            calls_in_expr(count, out);
            calls_in_block(body, out);
        }
        StmtKind::RepeatUntil {
            limit,
            condition,
            body,
            otherwise,
        } => {
            calls_in_expr(limit, out);
            calls_in_expr(condition, out);
            calls_in_block(body, out);
            if let Some(b) = otherwise {
                calls_in_block(b, out);
            }
        }
        StmtKind::ForRange { from, to, body, .. } => {
            calls_in_expr(from, out);
            calls_in_expr(to, out);
            calls_in_block(body, out);
        }
        _ => {}
    }
}

fn calls_in_expr(e: &Expr, out: &mut Vec<String>) {
    match &e.kind {
        ExprKind::Call { callee, args } => {
            out.push(callee.text.clone());
            for a in args {
                calls_in_expr(a, out);
            }
        }
        ExprKind::Unary { operand, .. } => calls_in_expr(operand, out),
        ExprKind::Binary { left, right, .. } => {
            calls_in_expr(left, out);
            calls_in_expr(right, out);
        }
        ExprKind::As { value, .. } => calls_in_expr(value, out),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
