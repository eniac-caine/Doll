//! Turns one formula into Cranelift IR, or says why it must stay in the interpreter.

use crate::jit::{self, Jit};
use crate::{Kind, param_kind};
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{
    Block as IrBlock, InstBuilder, MemFlags, StackSlotData, StackSlotKind, Value, types,
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{FuncId, Linkage, Module};
use doll_syntax::ast::{BinaryOp, Block, Expr, ExprKind, Param, Stmt, StmtKind, TypeKind, UnaryOp};
use std::collections::HashMap;

/// A formula already compiled, that others may call.
#[derive(Debug, Clone)]
pub(crate) struct Callee {
    pub(crate) id: FuncId,
    pub(crate) params: Vec<Kind>,
    pub(crate) answer: Kind,
}

type G<T> = Result<T, String>;

fn ir_type(k: Kind) -> types::Type {
    match k {
        Kind::Whole => types::I64,
        Kind::Approx => types::F64,
        Kind::YesNo => types::I8,
    }
}

/// Library functions native code can do, by the name the program uses.
enum Library {
    /// One approximate number, through a `libm` function.
    Unary(&'static str),
    Power,
    Abs,
    Min,
    Max,
    Quotient,
    Remainder,
}

fn library(name: &str) -> Option<Library> {
    let base = match doll_syntax::library::split_tagged(name) {
        Some(("maths", base)) => base,
        Some(_) => return None,
        None => name,
    };
    Some(match base {
        "power" => Library::Power,
        "abs" => Library::Abs,
        "min" => Library::Min,
        "max" => Library::Max,
        "quotient" => Library::Quotient,
        "remainder" => Library::Remainder,
        other => Library::Unary(jit::UNARY.iter().find(|(n, _)| *n == other)?.0),
    })
}

/// Names and their kinds, innermost last; used both to work out kinds and to generate.
struct Scopes {
    scopes: Vec<HashMap<String, (Variable, Kind)>>,
    next_var: u32,
}

impl Scopes {
    fn get(&self, name: &str) -> Option<(Variable, Kind)> {
        self.scopes.iter().rev().find_map(|s| s.get(name)).copied()
    }
}

/// Works out the kind of `e`, where `expected` is the kind the place it is used needs.
/// Errors say why the formula stays in the interpreter.
fn kind_of(
    e: &Expr,
    expected: Option<Kind>,
    scopes: &Scopes,
    callees: &HashMap<String, Callee>,
) -> G<Kind> {
    let k = |e: &Expr, x: Option<Kind>| kind_of(e, x, scopes, callees);
    match &e.kind {
        ExprKind::Number(n) => match expected {
            Some(Kind::Whole) if !n.contains('.') => Ok(Kind::Whole),
            Some(Kind::Approx) => Ok(Kind::Approx),
            _ => Err("it works with decimal numbers".into()),
        },
        ExprKind::YesNo(_) => Ok(Kind::YesNo),
        ExprKind::Name(n) => scopes.get(n).map(|(_, kind)| kind).ok_or_else(|| {
            format!(
                "it uses `{}`, which isn't a whole, approximate or yes/no value",
                doll_syntax::display_name(n)
            )
        }),
        ExprKind::Unary { op, operand } => match op {
            UnaryOp::Not => {
                expect(k(operand, Some(Kind::YesNo))?, Kind::YesNo)?;
                Ok(Kind::YesNo)
            }
            UnaryOp::Negate => match k(operand, expected)? {
                Kind::YesNo => Err("it negates yes/no".into()),
                kind => Ok(kind),
            },
        },
        ExprKind::Binary { op, left, right } => {
            match op {
                BinaryOp::And | BinaryOp::Or => {
                    expect(k(left, Some(Kind::YesNo))?, Kind::YesNo)?;
                    expect(k(right, Some(Kind::YesNo))?, Kind::YesNo)?;
                    return Ok(Kind::YesNo);
                }
                _ => {}
            }
            let comparison = matches!(
                op,
                BinaryOp::Equal
                    | BinaryOp::NotEqual
                    | BinaryOp::Less
                    | BinaryOp::Greater
                    | BinaryOp::LessEqual
                    | BinaryOp::GreaterEqual
            );
            let operands = pair(
                left,
                right,
                if comparison { None } else { expected },
                scopes,
                callees,
            )?;
            if comparison {
                return Ok(Kind::YesNo);
            }
            match (op, operands) {
                (_, Kind::YesNo) => Err("it calculates with yes/no".into()),
                (BinaryOp::Divide, Kind::Whole) => {
                    Err("it divides whole numbers, which gives a decimal".into())
                }
                (BinaryOp::Power, Kind::Whole) => {
                    Err("it raises a whole number to a power, which gives a decimal".into())
                }
                (_, kind) => Ok(kind),
            }
        }
        ExprKind::As { value, ty } => {
            let to = match ty.kind {
                TypeKind::Whole => Kind::Whole,
                TypeKind::Approximate => Kind::Approx,
                _ => return Err("it converts to a kind native code doesn't hold".into()),
            };
            match k(value, None) {
                Ok(Kind::YesNo) => Err("it converts yes/no".into()),
                Ok(_) => Ok(to),
                // A written number takes the kind it is converted to.
                Err(_) => {
                    k(value, Some(to))?;
                    Ok(to)
                }
            }
        }
        ExprKind::Call { callee, args } => {
            if let Some(c) = callees.get(&callee.text) {
                for (a, p) in args.iter().zip(&c.params) {
                    expect(k(a, Some(*p))?, *p)?;
                }
                return Ok(c.answer);
            }
            let name = doll_syntax::display_name(&callee.text);
            match library(&callee.text) {
                Some(Library::Unary(_)) => {
                    expect(k(&args[0], Some(Kind::Approx))?, Kind::Approx)?;
                    Ok(Kind::Approx)
                }
                Some(Library::Power) => {
                    for a in args {
                        expect(k(a, Some(Kind::Approx))?, Kind::Approx)?;
                    }
                    Ok(Kind::Approx)
                }
                Some(Library::Quotient | Library::Remainder) => {
                    for a in args {
                        expect(k(a, Some(Kind::Whole))?, Kind::Whole)?;
                    }
                    Ok(Kind::Whole)
                }
                Some(Library::Abs) => match k(&args[0], expected)? {
                    Kind::YesNo => Err("it uses `abs` on yes/no".into()),
                    kind => Ok(kind),
                },
                Some(Library::Min | Library::Max) => {
                    let kind = args
                        .iter()
                        .find_map(|a| k(a, None).ok())
                        .or(expected)
                        .ok_or_else(|| format!("it uses `{name}` on written numbers"))?;
                    if kind == Kind::YesNo {
                        return Err(format!("it uses `{name}` on yes/no"));
                    }
                    for a in args {
                        expect(k(a, Some(kind))?, kind)?;
                    }
                    Ok(kind)
                }
                None => Err(format!("it uses `{name}`, which runs in the interpreter")),
            }
        }
        _ => Err("it uses a phrase that runs in the interpreter".into()),
    }
}

/// The kind both sides of a calculation share; a written number takes the other side's.
fn pair(
    l: &Expr,
    r: &Expr,
    expected: Option<Kind>,
    scopes: &Scopes,
    callees: &HashMap<String, Callee>,
) -> G<Kind> {
    let a = kind_of(l, None, scopes, callees);
    let b = kind_of(r, None, scopes, callees);
    match (a, b) {
        (Ok(x), Ok(y)) if x == y => Ok(x),
        (Ok(_), Ok(_)) => Err("it mixes kinds".into()),
        (Ok(x), Err(_)) => expect(kind_of(r, Some(x), scopes, callees)?, x),
        (Err(_), Ok(y)) => expect(kind_of(l, Some(y), scopes, callees)?, y),
        (Err(e), Err(_)) => {
            // Two written numbers make a decimal.
            let _ = expected;
            Err(e)
        }
    }
}

fn expect(got: Kind, want: Kind) -> G<Kind> {
    if got == want {
        Ok(got)
    } else {
        Err(format!(
            "it uses {} where {} is needed",
            got.word(),
            want.word()
        ))
    }
}

struct Gen<'a, 'f> {
    b: FunctionBuilder<'f>,
    jit: &'a mut Jit,
    scopes: Scopes,
    callees: &'a HashMap<String, Callee>,
    decimal_to_f64: &'a dyn Fn(&str) -> Option<f64>,
    answer_kind: Kind,
    answer_ptr: Value,
    /// Returns "work it out in the interpreter".
    fail: IrBlock,
    /// The current block already ends (with `answer`, `fail` or a jump).
    done: bool,
}

/// Compiles one formula.
pub(crate) fn formula(
    jit: &mut Jit,
    name: &str,
    params: &[Param],
    body: &Block,
    callees: &HashMap<String, Callee>,
    decimal_to_f64: &dyn Fn(&str) -> Option<f64>,
) -> G<Callee> {
    let mut kinds = Vec::new();
    for p in params {
        kinds.push(param_kind(&p.ty).ok_or_else(|| {
            format!(
                "its input `{}` isn't declared `whole`, `approximate` or `yes_no`",
                p.name.text
            )
        })?);
    }
    let answer = answer_kind(params, &kinds, body, callees)?;

    let sig = jit.formula_signature();
    let mut ctx = jit.module.make_context();
    ctx.func.signature = sig.clone();
    let mut fctx = FunctionBuilderContext::new();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        let args_ptr = b.block_params(entry)[0];
        let answer_ptr = b.block_params(entry)[1];
        let fail = b.create_block();
        let mut g = Gen {
            b,
            jit,
            scopes: Scopes {
                scopes: vec![HashMap::new()],
                next_var: 0,
            },
            callees,
            decimal_to_f64,
            answer_kind: answer,
            answer_ptr,
            fail,
            done: false,
        };
        for (i, (p, kind)) in params.iter().zip(&kinds).enumerate() {
            let raw =
                g.b.ins()
                    .load(types::I64, MemFlags::trusted(), args_ptr, (i * 8) as i32);
            let v = match kind {
                Kind::Whole => raw,
                Kind::Approx => g.b.ins().bitcast(types::F64, MemFlags::new(), raw),
                Kind::YesNo => g.b.ins().icmp_imm(IntCC::NotEqual, raw, 0),
            };
            g.declare(&p.name.text, *kind, v);
        }
        g.statements(&body.statements)?;
        // Every way through a formula answers or fails (the type checker makes sure);
        // falling off the end goes to the interpreter all the same.
        if !g.done {
            g.b.ins().jump(g.fail, &[]);
        }
        g.b.switch_to_block(g.fail);
        let one = g.b.ins().iconst(types::I32, 1);
        g.b.ins().return_(&[one]);
        g.b.seal_all_blocks();
        g.b.finalize();
    }
    #[cfg(test)]
    crate::tests::GENERATED.with(|g| g.borrow_mut().push(ctx.func.clone()));
    let id = jit
        .module
        .declare_function(&format!("doll_formula_{name}"), Linkage::Local, &sig)
        .map_err(|e| format!("native code failed: {e}"))?;
    jit.module
        .define_function(id, &mut ctx)
        .map_err(|e| format!("native code failed: {e}"))?;
    jit.module.clear_context(&mut ctx);
    jit.defined(id);
    Ok(Callee {
        id,
        params: kinds,
        answer,
    })
}

/// The kind of a formula's answers, worked out from the answers that don't depend on
/// it; written numbers then take that kind.
fn answer_kind(
    params: &[Param],
    kinds: &[Kind],
    body: &Block,
    callees: &HashMap<String, Callee>,
) -> G<Kind> {
    let mut scopes = Scopes {
        scopes: vec![
            params
                .iter()
                .zip(kinds)
                .map(|(p, k)| (p.name.text.clone(), (Variable::from_u32(0), *k)))
                .collect(),
        ],
        next_var: 0,
    };
    let mut found: Option<Kind> = None;
    walk_answers(&body.statements, &mut scopes, callees, &mut found)?;
    found.ok_or_else(|| "its answers are written numbers, which are decimals".into())
}

fn walk_answers(
    stmts: &[Stmt],
    scopes: &mut Scopes,
    callees: &HashMap<String, Callee>,
    found: &mut Option<Kind>,
) -> G<()> {
    scopes.scopes.push(HashMap::new());
    for s in stmts {
        match &s.kind {
            StmtKind::Binding { name, value, .. } | StmtKind::Variable { name, value, .. } => {
                if let Ok(k) = kind_of(value, None, scopes, callees) {
                    scopes
                        .scopes
                        .last_mut()
                        .expect("a scope")
                        .insert(name.text.clone(), (Variable::from_u32(0), k));
                }
            }
            StmtKind::Answer(value) => {
                if let Ok(k) = kind_of(value, None, scopes, callees) {
                    match found {
                        None => *found = Some(k),
                        Some(f) if *f == k => {}
                        Some(_) => return Err("its answers have different kinds".into()),
                    }
                }
            }
            StmtKind::If {
                branches,
                otherwise,
            } => {
                for (_, b) in branches {
                    walk_answers(&b.statements, scopes, callees, found)?;
                }
                if let Some(b) = otherwise {
                    walk_answers(&b.statements, scopes, callees, found)?;
                }
            }
            StmtKind::Check {
                arms, otherwise, ..
            } => {
                for arm in arms {
                    walk_answers(&arm.body.statements, scopes, callees, found)?;
                }
                if let Some(b) = otherwise {
                    walk_answers(&b.statements, scopes, callees, found)?;
                }
            }
            StmtKind::Repeat { body, .. } => {
                walk_answers(&body.statements, scopes, callees, found)?;
            }
            StmtKind::RepeatUntil {
                body, otherwise, ..
            } => {
                walk_answers(&body.statements, scopes, callees, found)?;
                if let Some(b) = otherwise {
                    walk_answers(&b.statements, scopes, callees, found)?;
                }
            }
            StmtKind::ForRange { var, body, .. } => {
                scopes.scopes.push(
                    [(var.text.clone(), (Variable::from_u32(0), Kind::Whole))]
                        .into_iter()
                        .collect(),
                );
                walk_answers(&body.statements, scopes, callees, found)?;
                scopes.scopes.pop();
            }
            _ => {}
        }
    }
    scopes.scopes.pop();
    Ok(())
}

impl Gen<'_, '_> {
    /// Continues in `block`.
    fn switch(&mut self, block: IrBlock) {
        self.b.switch_to_block(block);
        self.done = false;
    }

    fn declare(&mut self, name: &str, kind: Kind, v: Value) {
        let var = Variable::from_u32(self.scopes.next_var);
        self.scopes.next_var += 1;
        self.b.declare_var(var, ir_type(kind));
        self.b.def_var(var, v);
        self.scopes
            .scopes
            .last_mut()
            .expect("a scope")
            .insert(name.to_string(), (var, kind));
    }

    fn kind(&self, e: &Expr, expected: Option<Kind>) -> G<Kind> {
        kind_of(e, expected, &self.scopes, self.callees)
    }

    /// Goes to the interpreter if `bad` is true.
    fn fail_if(&mut self, bad: Value) {
        let ok = self.b.create_block();
        self.b.ins().brif(bad, self.fail, &[], ok, &[]);
        self.done = true;
        self.switch(ok);
    }

    /// Goes to the interpreter unless `x` is a finite number, as the interpreter stops
    /// the program on results that aren't numbers or are infinite.
    fn finite(&mut self, x: Value) {
        // |x| < infinity is false for infinities and for "not a number". (Only ordered
        // comparisons: every processor Cranelift supports has them.)
        let abs = self.b.ins().fabs(x);
        let inf = self.b.ins().f64const(f64::INFINITY);
        let ok = self.b.ins().fcmp(FloatCC::LessThan, abs, inf);
        let next = self.b.create_block();
        self.b.ins().brif(ok, next, &[], self.fail, &[]);
        self.switch(next);
    }

    fn block(&mut self, b: &Block) -> G<()> {
        self.scopes.scopes.push(HashMap::new());
        let r = self.statements(&b.statements);
        self.scopes.scopes.pop();
        r
    }

    fn statements(&mut self, stmts: &[Stmt]) -> G<()> {
        for s in stmts {
            if self.done {
                // Lines after `answer` or `fail`: the type checker reports them.
                break;
            }
            self.stmt(s)?;
        }
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> G<()> {
        match &s.kind {
            StmtKind::Binding {
                name,
                value,
                decimals,
            }
            | StmtKind::Variable {
                name,
                value,
                decimals,
            } => {
                if decimals.is_some() {
                    return Err("it uses `with N decimals`".into());
                }
                let kind = self.kind(value, None)?;
                let v = self.expr(value, kind)?;
                self.declare(&name.text, kind, v);
            }
            StmtKind::Reassign { name, value } => {
                let (var, kind) = self
                    .scopes
                    .get(&name.text)
                    .ok_or("it changes an unknown name")?;
                expect(self.kind(value, Some(kind))?, kind)?;
                let v = self.expr(value, kind)?;
                self.b.def_var(var, v);
            }
            StmtKind::Add { amount, target } | StmtKind::Subtract { amount, target } => {
                let (var, kind) = self
                    .scopes
                    .get(&target.text)
                    .ok_or("it changes an unknown name")?;
                expect(self.kind(amount, Some(kind))?, kind)?;
                let a = self.expr(amount, kind)?;
                let current = self.b.use_var(var);
                let op = if matches!(s.kind, StmtKind::Add { .. }) {
                    BinaryOp::Add
                } else {
                    BinaryOp::Subtract
                };
                let v = self.arith(op, kind, current, a)?;
                self.b.def_var(var, v);
            }
            StmtKind::If {
                branches,
                otherwise,
            } => {
                let end = self.b.create_block();
                for (condition, body) in branches {
                    expect(self.kind(condition, Some(Kind::YesNo))?, Kind::YesNo)?;
                    let c = self.expr(condition, Kind::YesNo)?;
                    let then = self.b.create_block();
                    let next = self.b.create_block();
                    self.b.ins().brif(c, then, &[], next, &[]);
                    self.done = true;
                    self.switch(then);
                    self.block(body)?;
                    if !self.done {
                        self.b.ins().jump(end, &[]);
                        self.done = true;
                    }
                    self.switch(next);
                }
                if let Some(body) = otherwise {
                    self.block(body)?;
                }
                if !self.done {
                    self.b.ins().jump(end, &[]);
                    self.done = true;
                }
                self.switch(end);
            }
            StmtKind::Check {
                subject,
                arms,
                otherwise,
            } => {
                let kind = self.kind(subject, None)?;
                let s_val = self.expr(subject, kind)?;
                let end = self.b.create_block();
                for arm in arms {
                    let then = self.b.create_block();
                    for pattern in &arm.patterns {
                        expect(self.kind(&pattern.low, Some(kind))?, kind)?;
                        let low = self.expr(&pattern.low, kind)?;
                        let hit = match &pattern.high {
                            None => self.compare(BinaryOp::Equal, kind, s_val, low),
                            Some(high) => {
                                expect(self.kind(high, Some(kind))?, kind)?;
                                let h = self.expr(high, kind)?;
                                let a = self.compare(BinaryOp::GreaterEqual, kind, s_val, low);
                                let b = self.compare(BinaryOp::LessEqual, kind, s_val, h);
                                self.b.ins().band(a, b)
                            }
                        };
                        let next = self.b.create_block();
                        self.b.ins().brif(hit, then, &[], next, &[]);
                        self.done = true;
                        self.switch(next);
                    }
                    let after = self.b.create_block();
                    self.b.ins().jump(after, &[]);
                    self.done = true;
                    self.switch(then);
                    self.block(&arm.body)?;
                    if !self.done {
                        self.b.ins().jump(end, &[]);
                        self.done = true;
                    }
                    self.switch(after);
                }
                if let Some(body) = otherwise {
                    self.block(body)?;
                }
                if !self.done {
                    self.b.ins().jump(end, &[]);
                    self.done = true;
                }
                self.switch(end);
            }
            StmtKind::Repeat { count, body } => {
                expect(self.kind(count, Some(Kind::Whole))?, Kind::Whole)?;
                let n = self.expr(count, Kind::Whole)?;
                // A negative count stops the program: the interpreter says so.
                let negative = self.b.ins().icmp_imm(IntCC::SignedLessThan, n, 0);
                self.fail_if(negative);
                let left = Variable::from_u32(self.scopes.next_var);
                self.scopes.next_var += 1;
                self.b.declare_var(left, types::I64);
                self.b.def_var(left, n);
                let head = self.b.create_block();
                let inside = self.b.create_block();
                let end = self.b.create_block();
                self.b.ins().jump(head, &[]);
                self.done = true;
                self.switch(head);
                let l = self.b.use_var(left);
                let more = self.b.ins().icmp_imm(IntCC::SignedGreaterThan, l, 0);
                self.b.ins().brif(more, inside, &[], end, &[]);
                self.done = true;
                self.switch(inside);
                let l = self.b.use_var(left);
                let l = self.b.ins().iadd_imm(l, -1);
                self.b.def_var(left, l);
                self.block(body)?;
                if !self.done {
                    self.b.ins().jump(head, &[]);
                    self.done = true;
                }
                self.switch(end);
            }
            StmtKind::RepeatUntil {
                limit,
                condition,
                body,
                otherwise,
            } => {
                expect(self.kind(limit, Some(Kind::Whole))?, Kind::Whole)?;
                expect(self.kind(condition, Some(Kind::YesNo))?, Kind::YesNo)?;
                let n = self.expr(limit, Kind::Whole)?;
                // A negative limit stops the program: the interpreter says so.
                let negative = self.b.ins().icmp_imm(IntCC::SignedLessThan, n, 0);
                self.fail_if(negative);
                let left = Variable::from_u32(self.scopes.next_var);
                self.scopes.next_var += 1;
                self.b.declare_var(left, types::I64);
                self.b.def_var(left, n);
                let head = self.b.create_block();
                let check = self.b.create_block();
                let inside = self.b.create_block();
                let limit_reached = self.b.create_block();
                let end = self.b.create_block();
                self.b.ins().jump(head, &[]);
                self.done = true;
                // The condition comes first: when it is yes, the loop is over.
                self.switch(head);
                let c = self.expr(condition, Kind::YesNo)?;
                self.b.ins().brif(c, end, &[], check, &[]);
                self.done = true;
                self.switch(check);
                let l = self.b.use_var(left);
                let more = self.b.ins().icmp_imm(IntCC::SignedGreaterThan, l, 0);
                self.b.ins().brif(more, inside, &[], limit_reached, &[]);
                self.done = true;
                self.switch(inside);
                let l = self.b.use_var(left);
                let l = self.b.ins().iadd_imm(l, -1);
                self.b.def_var(left, l);
                self.block(body)?;
                if !self.done {
                    self.b.ins().jump(head, &[]);
                    self.done = true;
                }
                // Out of passes: `otherwise`, or the interpreter stops the program.
                self.switch(limit_reached);
                match otherwise {
                    Some(b) => self.block(b)?,
                    None => {
                        self.b.ins().jump(self.fail, &[]);
                        self.done = true;
                    }
                }
                if !self.done {
                    self.b.ins().jump(end, &[]);
                    self.done = true;
                }
                self.switch(end);
            }
            StmtKind::ForRange {
                var,
                from,
                to,
                body,
            } => {
                expect(self.kind(from, Some(Kind::Whole))?, Kind::Whole)?;
                expect(self.kind(to, Some(Kind::Whole))?, Kind::Whole)?;
                let a = self.expr(from, Kind::Whole)?;
                let z = self.expr(to, Kind::Whole)?;
                let counter = Variable::from_u32(self.scopes.next_var);
                self.scopes.next_var += 1;
                self.b.declare_var(counter, types::I64);
                self.b.def_var(counter, a);
                let inside = self.b.create_block();
                let step = self.b.create_block();
                let end = self.b.create_block();
                let empty = self.b.ins().icmp(IntCC::SignedGreaterThan, a, z);
                self.b.ins().brif(empty, end, &[], inside, &[]);
                self.done = true;
                self.switch(inside);
                let i = self.b.use_var(counter);
                self.scopes.scopes.push(HashMap::new());
                self.declare(&var.text, Kind::Whole, i);
                let r = self.statements(&body.statements);
                self.scopes.scopes.pop();
                r?;
                if !self.done {
                    self.b.ins().jump(step, &[]);
                    self.done = true;
                }
                self.switch(step);
                // Stop after the last value, without going past it.
                let i = self.b.use_var(counter);
                let last = self.b.ins().icmp(IntCC::Equal, i, z);
                let next = self.b.create_block();
                self.b.ins().brif(last, end, &[], next, &[]);
                self.done = true;
                self.switch(next);
                let i = self.b.ins().iadd_imm(i, 1);
                self.b.def_var(counter, i);
                self.b.ins().jump(inside, &[]);
                self.done = true;
                self.switch(end);
            }
            StmtKind::Answer(value) => {
                let kind = self.answer_kind;
                expect(self.kind(value, Some(kind))?, kind)?;
                let v = self.expr(value, kind)?;
                let raw = match kind {
                    Kind::Whole => v,
                    Kind::Approx => self.b.ins().bitcast(types::I64, MemFlags::new(), v),
                    Kind::YesNo => self.b.ins().uextend(types::I64, v),
                };
                self.b
                    .ins()
                    .store(MemFlags::trusted(), raw, self.answer_ptr, 0);
                let zero = self.b.ins().iconst(types::I32, 0);
                self.b.ins().return_(&[zero]);
                self.done = true;
            }
            // The interpreter works out the reason.
            StmtKind::Fail(_) => {
                self.b.ins().jump(self.fail, &[]);
                self.done = true;
            }
            _ => return Err("it has a statement that runs in the interpreter".into()),
        }
        Ok(())
    }

    /// `l op r` with the interpreter's checks.
    fn arith(&mut self, op: BinaryOp, kind: Kind, l: Value, r: Value) -> G<Value> {
        Ok(match kind {
            Kind::Whole => {
                let (v, overflow) = match op {
                    BinaryOp::Add => self.b.ins().sadd_overflow(l, r),
                    BinaryOp::Subtract => self.b.ins().ssub_overflow(l, r),
                    BinaryOp::Multiply => self.b.ins().smul_overflow(l, r),
                    _ => return Err("it divides whole numbers".into()),
                };
                self.fail_if(overflow);
                v
            }
            Kind::Approx => {
                let v = match op {
                    BinaryOp::Add => self.b.ins().fadd(l, r),
                    BinaryOp::Subtract => self.b.ins().fsub(l, r),
                    BinaryOp::Multiply => self.b.ins().fmul(l, r),
                    BinaryOp::Divide => self.b.ins().fdiv(l, r),
                    _ => self.call_maths(jit::POWF, &[l, r])?,
                };
                self.finite(v);
                v
            }
            Kind::YesNo => return Err("it calculates with yes/no".into()),
        })
    }

    fn compare(&mut self, op: BinaryOp, kind: Kind, l: Value, r: Value) -> Value {
        match kind {
            Kind::Approx => {
                let cc = match op {
                    BinaryOp::Equal => FloatCC::Equal,
                    BinaryOp::NotEqual => FloatCC::NotEqual,
                    BinaryOp::Less => FloatCC::LessThan,
                    BinaryOp::Greater => FloatCC::GreaterThan,
                    BinaryOp::LessEqual => FloatCC::LessThanOrEqual,
                    _ => FloatCC::GreaterThanOrEqual,
                };
                self.b.ins().fcmp(cc, l, r)
            }
            Kind::Whole | Kind::YesNo => {
                let signed = kind == Kind::Whole;
                let cc = match (op, signed) {
                    (BinaryOp::Equal, _) => IntCC::Equal,
                    (BinaryOp::NotEqual, _) => IntCC::NotEqual,
                    (BinaryOp::Less, true) => IntCC::SignedLessThan,
                    (BinaryOp::Less, false) => IntCC::UnsignedLessThan,
                    (BinaryOp::Greater, true) => IntCC::SignedGreaterThan,
                    (BinaryOp::Greater, false) => IntCC::UnsignedGreaterThan,
                    (BinaryOp::LessEqual, true) => IntCC::SignedLessThanOrEqual,
                    (BinaryOp::LessEqual, false) => IntCC::UnsignedLessThanOrEqual,
                    (_, true) => IntCC::SignedGreaterThanOrEqual,
                    (_, false) => IntCC::UnsignedGreaterThanOrEqual,
                };
                self.b.ins().icmp(cc, l, r)
            }
        }
    }

    fn call_maths(&mut self, symbol: &str, args: &[Value]) -> G<Value> {
        let id = self.jit.maths(symbol, args.len())?;
        let f = self.jit.module.declare_func_in_func(id, self.b.func);
        let call = self.b.ins().call(f, args);
        Ok(self.b.inst_results(call)[0])
    }

    /// Generates `e`, whose kind is `kind`.
    fn expr(&mut self, e: &Expr, kind: Kind) -> G<Value> {
        Ok(match &e.kind {
            ExprKind::Number(n) => match kind {
                Kind::Whole => {
                    let v: i64 = n.parse().map_err(|_| "a written number is too large")?;
                    self.b.ins().iconst(types::I64, v)
                }
                Kind::Approx => {
                    let x =
                        (self.decimal_to_f64)(n).ok_or("a written number can't be approximate")?;
                    self.b.ins().f64const(x)
                }
                Kind::YesNo => return Err("a number where yes/no is needed".into()),
            },
            ExprKind::YesNo(v) => self.b.ins().iconst(types::I8, i64::from(*v)),
            ExprKind::Name(n) => {
                let (var, _) = self.scopes.get(n).ok_or("it uses an unknown name")?;
                self.b.use_var(var)
            }
            ExprKind::Unary { op, operand } => {
                let v = self.expr(operand, kind)?;
                match (op, kind) {
                    (UnaryOp::Not, _) => self.b.ins().bxor_imm(v, 1),
                    (UnaryOp::Negate, Kind::Whole) => {
                        let zero = self.b.ins().iconst(types::I64, 0);
                        let (r, overflow) = self.b.ins().ssub_overflow(zero, v);
                        self.fail_if(overflow);
                        r
                    }
                    (UnaryOp::Negate, _) => self.b.ins().fneg(v),
                }
            }
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::And | BinaryOp::Or => {
                    // Only as far as needed, like the interpreter.
                    let result = Variable::from_u32(self.scopes.next_var);
                    self.scopes.next_var += 1;
                    self.b.declare_var(result, types::I8);
                    let l = self.expr(left, Kind::YesNo)?;
                    self.b.def_var(result, l);
                    let rhs = self.b.create_block();
                    let end = self.b.create_block();
                    if *op == BinaryOp::And {
                        self.b.ins().brif(l, rhs, &[], end, &[]);
                        self.done = true;
                    } else {
                        self.b.ins().brif(l, end, &[], rhs, &[]);
                        self.done = true;
                    }
                    self.switch(rhs);
                    let r = self.expr(right, Kind::YesNo)?;
                    self.b.def_var(result, r);
                    self.b.ins().jump(end, &[]);
                    self.done = true;
                    self.switch(end);
                    self.b.use_var(result)
                }
                BinaryOp::Equal
                | BinaryOp::NotEqual
                | BinaryOp::Less
                | BinaryOp::Greater
                | BinaryOp::LessEqual
                | BinaryOp::GreaterEqual => {
                    let k = pair(left, right, None, &self.scopes, self.callees)?;
                    let l = self.expr(left, k)?;
                    let r = self.expr(right, k)?;
                    self.compare(*op, k, l, r)
                }
                _ => {
                    let l = self.expr(left, kind)?;
                    let r = self.expr(right, kind)?;
                    self.arith(*op, kind, l, r)?
                }
            },
            ExprKind::As { value, .. } => {
                let from = self.kind(value, None).unwrap_or(kind);
                let v = self.expr(value, from)?;
                match (from, kind) {
                    (a, b) if a == b => v,
                    (Kind::Whole, Kind::Approx) => self.b.ins().fcvt_from_sint(types::F64, v),
                    (Kind::Approx, Kind::Whole) => {
                        // Only an approximate number that is exactly a whole number in
                        // range; the interpreter says what is wrong with any other.
                        let t = self.b.ins().trunc(v);
                        let fraction = self.b.ins().fcmp(FloatCC::NotEqual, t, v);
                        self.fail_if(fraction);
                        let low = self.b.ins().f64const(-9_223_372_036_854_775_808.0);
                        let high = self.b.ins().f64const(9_223_372_036_854_775_808.0);
                        let below = self.b.ins().fcmp(FloatCC::LessThan, v, low);
                        self.fail_if(below);
                        let above = self.b.ins().fcmp(FloatCC::GreaterThanOrEqual, v, high);
                        self.fail_if(above);
                        self.b.ins().fcvt_to_sint(types::I64, v)
                    }
                    _ => return Err("it converts between kinds native code can't".into()),
                }
            }
            ExprKind::Call { callee, args } => {
                if let Some(c) = self.callees.get(&callee.text).cloned() {
                    return self.call_formula(&c, args);
                }
                match library(&callee.text).ok_or("it uses a library function")? {
                    Library::Unary(name) => {
                        let x = self.expr(&args[0], Kind::Approx)?;
                        let v = self.call_maths(&format!("doll_{name}"), &[x])?;
                        self.finite(v);
                        v
                    }
                    Library::Power => {
                        let x = self.expr(&args[0], Kind::Approx)?;
                        let y = self.expr(&args[1], Kind::Approx)?;
                        let v = self.call_maths(jit::POW, &[x, y])?;
                        self.finite(v);
                        v
                    }
                    Library::Quotient | Library::Remainder => {
                        let quotient = matches!(library(&callee.text), Some(Library::Quotient));
                        let x = self.expr(&args[0], Kind::Whole)?;
                        let y = self.expr(&args[1], Kind::Whole)?;
                        let zero = self.b.ins().icmp_imm(IntCC::Equal, y, 0);
                        self.fail_if(zero);
                        let min = self.b.ins().icmp_imm(IntCC::Equal, x, i64::MIN);
                        let minus_one = self.b.ins().icmp_imm(IntCC::Equal, y, -1);
                        let overflow = self.b.ins().band(min, minus_one);
                        self.fail_if(overflow);
                        if quotient {
                            self.b.ins().sdiv(x, y)
                        } else {
                            self.b.ins().srem(x, y)
                        }
                    }
                    Library::Abs => {
                        let x = self.expr(&args[0], kind)?;
                        if kind == Kind::Whole {
                            let min = self.b.ins().icmp_imm(IntCC::Equal, x, i64::MIN);
                            self.fail_if(min);
                            self.b.ins().iabs(x)
                        } else {
                            self.b.ins().fabs(x)
                        }
                    }
                    Library::Min | Library::Max => {
                        let max = matches!(library(&callee.text), Some(Library::Max));
                        // The first of equal values is kept, as the interpreter does.
                        let mut best = self.expr(&args[0], kind)?;
                        for a in &args[1..] {
                            let v = self.expr(a, kind)?;
                            let op = if max {
                                BinaryOp::Greater
                            } else {
                                BinaryOp::Less
                            };
                            let better = self.compare(op, kind, v, best);
                            best = self.b.ins().select(better, v, best);
                        }
                        best
                    }
                }
            }
            _ => return Err("it uses a phrase that runs in the interpreter".into()),
        })
    }

    fn call_formula(&mut self, c: &Callee, args: &[Expr]) -> G<Value> {
        let n = c.params.len().max(1) as u32;
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            n * 8,
            3,
        ));
        let out =
            self.b
                .create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 3));
        for (i, (a, kind)) in args.iter().zip(&c.params).enumerate() {
            let v = self.expr(a, *kind)?;
            let raw = match kind {
                Kind::Whole => v,
                Kind::Approx => self.b.ins().bitcast(types::I64, MemFlags::new(), v),
                Kind::YesNo => self.b.ins().uextend(types::I64, v),
            };
            self.b.ins().stack_store(raw, slot, (i * 8) as i32);
        }
        let ptr = self.jit.module.target_config().pointer_type();
        let args_addr = self.b.ins().stack_addr(ptr, slot, 0);
        let out_addr = self.b.ins().stack_addr(ptr, out, 0);
        let f = self.jit.module.declare_func_in_func(c.id, self.b.func);
        let call = self.b.ins().call(f, &[args_addr, out_addr]);
        let status = self.b.inst_results(call)[0];
        self.fail_if(status);
        let raw = self.b.ins().stack_load(types::I64, out, 0);
        Ok(match c.answer {
            Kind::Whole => raw,
            Kind::Approx => self.b.ins().bitcast(types::F64, MemFlags::new(), raw),
            Kind::YesNo => self.b.ins().icmp_imm(IntCC::NotEqual, raw, 0),
        })
    }
}
