//! `for each … at the same time` (Doll 0.6): the items of a list are worked on by
//! several threads, and the result is exactly what working through them one after
//! another gives.
//!
//! The type checker makes sure each item only changes names outside the loop with `add`
//! and `subtract`, and never reads a name it changes. So each item runs against the
//! values as they were before the loop; its `show` output and its adds are kept, and
//! afterwards they are written and done in list order. A problem in an item stops the
//! program after the output of every item before it, as it would one item at a time.

use crate::value::Value;
use crate::{Flow, Interp, R, Slot, internal};
use doll_syntax::ast::{BinaryOp, Block, Field, Name};
use doll_syntax::{Diagnostic, Span};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// An `add` or `subtract` on a name outside the loop, waiting to be done.
pub(crate) struct Effect<'p> {
    pub(crate) target: &'p Name,
    pub(crate) op: BinaryOp,
    pub(crate) amount: Value,
    pub(crate) literal: bool,
    pub(crate) stmt_span: Span,
    pub(crate) amount_span: Span,
}

/// What one item did.
struct Done<'p> {
    output: Vec<u8>,
    effects: Vec<Effect<'p>>,
    problem: Option<Diagnostic>,
}

impl<'p> Interp<'p, '_> {
    pub(crate) fn for_each_parallel(
        &mut self,
        var: &'p str,
        items: &[Value],
        body: &'p Block,
    ) -> R<Flow> {
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(items.len());
        // Every name visible here, as one scope; inner names hide outer ones.
        let mut visible: HashMap<&'p str, Slot> = HashMap::new();
        for scope in &self.scopes {
            for (name, slot) in scope {
                visible.insert(name, slot.clone());
            }
        }
        let chunk = items.len().div_ceil(threads.max(1));
        let parts = Parts {
            formulas: self.formulas.clone(),
            records: self.records.clone(),
            options: self.options.clone(),
            choices: self.choices.clone(),
            data_dir: self.data_dir.clone(),
            today: self.today,
            now: self.now,
            native: self.native.clone(),
        };
        let parts = &parts;
        let results: Vec<Vec<Done<'p>>> = std::thread::scope(|s| {
            let handles: Vec<_> = items
                .chunks(chunk)
                .map(|part| {
                    let visible = visible.clone();
                    s.spawn(move || work(parts, var, part, body, visible))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });
        let expected = items.len();
        let mut seen = 0;
        for done in results.into_iter().flatten() {
            seen += 1;
            self.out.write_all(&done.output).map_err(|e| {
                crate::problem(format!("Doll couldn't write its output: {e}."), body.span)
            })?;
            if let Some(p) = done.problem {
                return Err(p);
            }
            for e in done.effects {
                let current = self.get(&e.target.text, e.target.span)?;
                let result = self.binary(e.op, current, e.amount, false, e.literal, e.stmt_span)?;
                self.set(&e.target.text, result, e.amount_span)?;
            }
        }
        if seen != expected {
            // A thread stopped without a result: only a bug in Doll can do that.
            return Err(internal(body.span));
        }
        Ok(Flow::Next)
    }
}

/// Works through `part` on this thread, stopping at the first problem.
fn work<'p>(
    parts: &Parts<'p>,
    var: &'p str,
    part: &[Value],
    body: &'p Block,
    visible: HashMap<&'p str, Slot>,
) -> Vec<Done<'p>> {
    let mut scopes = vec![visible];
    let mut out = Vec::new();
    for item in part {
        let mut output = Vec::new();
        let mut worker = Interp {
            formulas: parts.formulas.clone(),
            records: parts.records.clone(),
            options: parts.options.clone(),
            choices: parts.choices.clone(),
            data_dir: parts.data_dir.clone(),
            scopes: std::mem::take(&mut scopes),
            out: &mut output,
            today: parts.today,
            now: parts.now,
            formula_depth: 0,
            capture: Some(1),
            effects: Vec::new(),
            in_worker: true,
            native: parts.native.clone(),
            strategy: None,
            quiet: false,
            charts: Vec::new(),
        };
        let problem = match worker.block(body, Some((var, item.clone()))) {
            Ok(Flow::Next) => None,
            Ok(_) => Some(internal(body.span)),
            Err(p) => Some(p),
        };
        let effects = std::mem::take(&mut worker.effects);
        // The names outside the loop never change inside it, so the next item
        // starts from the same values.
        scopes = std::mem::take(&mut worker.scopes);
        scopes.truncate(1);
        drop(worker);
        let stop = problem.is_some();
        out.push(Done {
            output,
            effects,
            problem,
        });
        if stop {
            break;
        }
    }
    out
}

/// What every item needs from the program, shared by the threads.
struct Parts<'p> {
    formulas: HashMap<&'p str, crate::Callable<'p>>,
    records: HashMap<&'p str, &'p [Field]>,
    options: HashSet<&'p str>,
    choices: HashMap<&'p str, &'p [Name]>,
    data_dir: PathBuf,
    today: i64,
    now: i64,
    native: Option<std::sync::Arc<doll_native::Native>>,
}
