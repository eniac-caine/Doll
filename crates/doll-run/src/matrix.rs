//! Matrices and vectors (Doll 0.4), and the decompositions of module `matrix`.
//!
//! Arithmetic on elements goes through the same rules as everything else, so money stays
//! in its currency and `decimal` matrices are exact for `+ - *`. Linear algebra
//! (determinants, inverses, solving and decompositions) works on plain numbers: exact
//! decimals rounded to 34 digits, or approximate numbers.

// Matrix algorithms read most clearly with row and column indices.
#![allow(clippy::needless_range_loop)]

use crate::num::{N, Num, like, raw};
use crate::value::{Matrix, Value};
use crate::{Interp, R, internal, problem};
use doll_syntax::Span;
use doll_syntax::ast::{BinaryOp, Expr, MatrixOp};
use std::cmp::Ordering;
use std::sync::Arc;

type Grid = Vec<Vec<Num>>;

macro_rules! at {
    ($span:expr, $e:expr) => {
        $e.map_err(|m: String| problem(m, $span))?
    };
}

fn size(rows: usize, cols: usize) -> String {
    format!("{rows} by {cols}")
}

fn matrix(rows: usize, cols: usize, data: Vec<Value>) -> Value {
    Value::Matrix(Arc::new(Matrix { rows, cols, data }))
}

fn grid(m: &Matrix, span: Span) -> R<Grid> {
    (0..m.rows)
        .map(|r| {
            (0..m.cols)
                .map(|c| raw(m.at(r, c)).ok_or_else(|| internal(span)))
                .collect()
        })
        .collect()
}

/// A matrix of numbers from a grid: approximate if the grid is.
fn from_grid(g: &Grid) -> Value {
    let rows = g.len();
    let cols = g.first().map_or(0, Vec::len);
    let data = g
        .iter()
        .flatten()
        .map(|n| like(&Value::Decimal(crate::decimal::Dec::ZERO), *n))
        .collect();
    matrix(rows, cols, data)
}

fn kind_of(g: &Grid) -> Num {
    if g.iter().flatten().any(|n| n.is_approx()) {
        Num::Approx(0.0)
    } else {
        Num::zero()
    }
}

/// Whether a pivot is zero for practical purposes: exactly zero, or below the
/// precision of the matrix's numbers.
fn negligible(x: Num, scale: Num) -> bool {
    if x.is_zero() {
        return true;
    }
    let eps = match x {
        Num::Exact(_) => 1e-30,
        Num::Approx(_) => 1e-12,
    };
    x.f().abs() <= eps * scale.f().abs().max(f64::MIN_POSITIVE)
}

fn largest(g: &Grid) -> Num {
    g.iter()
        .flatten()
        .map(|n| n.abs())
        .fold(Num::zero(), |a, b| {
            if b.cmp(a) == Ordering::Greater { b } else { a }
        })
}

fn identity(n: usize, k: Num) -> Grid {
    (0..n)
        .map(|i| {
            (0..n)
                .map(|j| Num::int(i64::from(i == j)).like(k))
                .collect()
        })
        .collect()
}

/// Gaussian elimination with partial pivoting: the determinant.
fn determinant(mut a: Grid) -> N<Num> {
    let n = a.len();
    let k = kind_of(&a);
    let scale = largest(&a);
    let mut det = Num::int(1).like(k);
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&x, &y| a[x][col].abs().cmp(a[y][col].abs()))
            .unwrap_or(col);
        if negligible(a[pivot][col], scale) {
            return Ok(Num::zero().like(k));
        }
        if pivot != col {
            a.swap(pivot, col);
            det = det.neg();
        }
        det = det.mul(a[col][col])?;
        for row in col + 1..n {
            let f = a[row][col].div(a[col][col])?;
            for c in col..n {
                a[row][c] = a[row][c].sub(f.mul(a[col][c])?)?;
            }
        }
    }
    Ok(det)
}

/// Solves `a · x = b` for several right-hand sides (the columns of `b`). `None` if `a`
/// is singular.
fn solve_grid(mut a: Grid, mut b: Grid) -> N<Option<Grid>> {
    let n = a.len();
    let scale = largest(&a);
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&x, &y| a[x][col].abs().cmp(a[y][col].abs()))
            .unwrap_or(col);
        if negligible(a[pivot][col], scale) {
            return Ok(None);
        }
        a.swap(pivot, col);
        b.swap(pivot, col);
        for row in 0..n {
            if row == col {
                continue;
            }
            let f = a[row][col].div(a[col][col])?;
            if f.is_zero() {
                continue;
            }
            for c in col..n {
                a[row][c] = a[row][c].sub(f.mul(a[col][c])?)?;
            }
            for c in 0..b[row].len() {
                b[row][c] = b[row][c].sub(f.mul(b[col][c])?)?;
            }
        }
    }
    for row in 0..n {
        let p = a[row][row];
        for c in 0..b[row].len() {
            b[row][c] = b[row][c].div(p)?;
        }
    }
    Ok(Some(b))
}

fn transpose(g: &Grid) -> Grid {
    let rows = g.len();
    let cols = g.first().map_or(0, Vec::len);
    (0..cols)
        .map(|c| (0..rows).map(|r| g[r][c]).collect())
        .collect()
}

fn is_symmetric(g: &Grid) -> bool {
    let n = g.len();
    let scale = largest(g);
    (0..n).all(|i| {
        (0..i).all(|j| match g[i][j].sub(g[j][i]) {
            Ok(d) => negligible(d, scale) || d.is_zero(),
            Err(_) => false,
        })
    })
}

/// A = L Lᵀ. `None` unless `a` is symmetric and positive definite.
fn cholesky(a: &Grid) -> N<Option<Grid>> {
    let n = a.len();
    if !is_symmetric(a) {
        return Ok(None);
    }
    let k = kind_of(a);
    let mut l = vec![vec![Num::zero().like(k); n]; n];
    for i in 0..n {
        for j in 0..=i {
            let mut sum = a[i][j];
            for p in 0..j {
                sum = sum.sub(l[i][p].mul(l[j][p])?)?;
            }
            if i == j {
                if !sum.cmp(Num::zero()).is_gt() {
                    return Ok(None);
                }
                l[i][j] = sum.sqrt()?;
            } else {
                l[i][j] = sum.div(l[j][j])?;
            }
        }
    }
    Ok(Some(l))
}

/// P A = L U with partial pivoting.
fn lu(a: &Grid) -> N<(Grid, Grid, Grid)> {
    let n = a.len();
    let k = kind_of(a);
    let scale = largest(a);
    let mut u = a.clone();
    let mut l = identity(n, k);
    let mut perm: Vec<usize> = (0..n).collect();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&x, &y| u[x][col].abs().cmp(u[y][col].abs()))
            .unwrap_or(col);
        if pivot != col {
            u.swap(pivot, col);
            perm.swap(pivot, col);
            for c in 0..col {
                let t = l[pivot][c];
                l[pivot][c] = l[col][c];
                l[col][c] = t;
            }
        }
        if negligible(u[col][col], scale) {
            continue;
        }
        for row in col + 1..n {
            let f = u[row][col].div(u[col][col])?;
            l[row][col] = f;
            for c in col..n {
                u[row][c] = u[row][c].sub(f.mul(u[col][c])?)?;
            }
        }
    }
    let mut p = vec![vec![Num::zero().like(k); n]; n];
    for (row, &from) in perm.iter().enumerate() {
        p[row][from] = Num::int(1).like(k);
    }
    Ok((l, u, p))
}

fn dot_cols(g: &Grid, a: usize, b: usize) -> N<Num> {
    let mut s = Num::zero().like(kind_of(g));
    for row in g {
        s = s.add(row[a].mul(row[b])?)?;
    }
    Ok(s)
}

/// A = Q R by Householder reflections, with R's diagonal made non-negative.
fn qr(a: &Grid) -> N<(Grid, Grid)> {
    let m = a.len();
    let n = a.first().map_or(0, Vec::len);
    let k = kind_of(a);
    let mut r = a.clone();
    let mut q = identity(m, k);
    let two = Num::int(2).like(k);
    for col in 0..n.min(m.saturating_sub(1)) {
        let mut norm = Num::zero().like(k);
        for row in r.iter().skip(col) {
            norm = norm.add(row[col].mul(row[col])?)?;
        }
        let norm = norm.sqrt()?;
        if norm.is_zero() {
            continue;
        }
        let alpha = if r[col][col].is_negative() {
            norm
        } else {
            norm.neg()
        };
        let mut v: Vec<Num> = (0..m)
            .map(|i| {
                if i < col {
                    Num::zero().like(k)
                } else {
                    r[i][col]
                }
            })
            .collect();
        v[col] = v[col].sub(alpha)?;
        let mut vv = Num::zero().like(k);
        for x in &v {
            vv = vv.add(x.mul(*x)?)?;
        }
        if vv.is_zero() {
            continue;
        }
        // R = (I − 2vvᵀ/vᵀv) R, Q = Q (I − 2vvᵀ/vᵀv)
        for c in 0..n {
            let mut s = Num::zero().like(k);
            for i in col..m {
                s = s.add(v[i].mul(r[i][c])?)?;
            }
            let f = two.mul(s)?.div(vv)?;
            for i in col..m {
                r[i][c] = r[i][c].sub(f.mul(v[i])?)?;
            }
        }
        for row in q.iter_mut() {
            let mut s = Num::zero().like(k);
            for i in col..m {
                s = s.add(row[i].mul(v[i])?)?;
            }
            let f = two.mul(s)?.div(vv)?;
            for i in col..m {
                row[i] = row[i].sub(f.mul(v[i])?)?;
            }
        }
    }
    for i in 0..m.min(n) {
        if r[i][i].is_negative() {
            for c in 0..n {
                r[i][c] = r[i][c].neg();
            }
            for row in q.iter_mut() {
                row[i] = row[i].neg();
            }
        }
    }
    // Below the diagonal, R is zero.
    for (i, row) in r.iter_mut().enumerate() {
        for (c, x) in row.iter_mut().enumerate() {
            if c < i {
                *x = Num::zero().like(k);
            }
        }
    }
    Ok((q, r))
}

/// Eigenvalues (largest first) and eigenvectors (as columns) of a symmetric matrix, by
/// Jacobi rotations. `None` if the matrix isn't symmetric.
fn symmetric_eigen(a: &Grid) -> N<Option<(Vec<Num>, Grid)>> {
    if !is_symmetric(a) {
        return Ok(None);
    }
    let n = a.len();
    let k = kind_of(a);
    let mut a = a.clone();
    let mut v = identity(n, k);
    let one = Num::int(1).like(k);
    let scale = largest(&a);
    for _ in 0..100 {
        let mut off = 0.0f64;
        for (i, row) in a.iter().enumerate() {
            for x in row.iter().skip(i + 1) {
                off += x.f() * x.f();
            }
        }
        let tolerance = match k {
            Num::Exact(_) => 1e-64,
            Num::Approx(_) => 1e-30,
        };
        if off <= tolerance * scale.f().powi(2).max(f64::MIN_POSITIVE) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                if a[p][q].is_zero() || negligible(a[p][q], scale) && k.is_approx() {
                    continue;
                }
                let theta = a[q][q]
                    .sub(a[p][p])?
                    .div(Num::int(2).like(k).mul(a[p][q])?)?;
                let root = theta.mul(theta)?.add(one)?.sqrt()?;
                let t = one.div(theta.abs().add(root)?)?;
                let t = if theta.is_negative() { t.neg() } else { t };
                let c = one.div(t.mul(t)?.add(one)?.sqrt()?)?;
                let s = t.mul(c)?;
                for i in 0..n {
                    let (aip, aiq) = (a[i][p], a[i][q]);
                    a[i][p] = c.mul(aip)?.sub(s.mul(aiq)?)?;
                    a[i][q] = s.mul(aip)?.add(c.mul(aiq)?)?;
                }
                for i in 0..n {
                    let (api, aqi) = (a[p][i], a[q][i]);
                    a[p][i] = c.mul(api)?.sub(s.mul(aqi)?)?;
                    a[q][i] = s.mul(api)?.add(c.mul(aqi)?)?;
                }
                for row in v.iter_mut() {
                    let (vp, vq) = (row[p], row[q]);
                    row[p] = c.mul(vp)?.sub(s.mul(vq)?)?;
                    row[q] = s.mul(vp)?.add(c.mul(vq)?)?;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&x, &y| a[y][y].cmp(a[x][x]));
    let values = order.iter().map(|&i| a[i][i]).collect();
    let mut vectors = vec![vec![Num::zero().like(k); n]; n];
    for (new, &old) in order.iter().enumerate() {
        // Each vector points so that its first non-zero part is positive.
        let flip = (0..n)
            .map(|r| v[r][old])
            .find(|x| !negligible(*x, one))
            .is_some_and(|x| x.is_negative());
        for r in 0..n {
            vectors[r][new] = if flip { v[r][old].neg() } else { v[r][old] };
        }
    }
    Ok(Some((values, vectors)))
}

/// A = U S Vᵀ by one-sided Jacobi rotations, singular values largest first.
fn svd(a: &Grid) -> N<(Grid, Grid, Grid)> {
    let m = a.len();
    let n = a.first().map_or(0, Vec::len);
    if m < n {
        let (u, s, v) = svd(&transpose(a))?;
        return Ok((v, s, u));
    }
    let k = kind_of(a);
    let one = Num::int(1).like(k);
    let mut u = a.clone();
    let mut v = identity(n, k);
    let eps = match k {
        Num::Exact(_) => 1e-32,
        Num::Approx(_) => 1e-15,
    };
    for _ in 0..100 {
        let mut rotated = false;
        for p in 0..n {
            for q in p + 1..n {
                let alpha = dot_cols(&u, p, p)?;
                let beta = dot_cols(&u, q, q)?;
                let gamma = dot_cols(&u, p, q)?;
                if gamma.is_zero() || gamma.f().abs() <= eps * (alpha.f() * beta.f()).sqrt() {
                    continue;
                }
                rotated = true;
                let zeta = beta.sub(alpha)?.div(Num::int(2).like(k).mul(gamma)?)?;
                let t = one.div(zeta.abs().add(zeta.mul(zeta)?.add(one)?.sqrt()?)?)?;
                let t = if zeta.is_negative() { t.neg() } else { t };
                let c = one.div(t.mul(t)?.add(one)?.sqrt()?)?;
                let s = c.mul(t)?;
                for row in u.iter_mut() {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c.mul(x)?.sub(s.mul(y)?)?;
                    row[q] = s.mul(x)?.add(c.mul(y)?)?;
                }
                for row in v.iter_mut() {
                    let (x, y) = (row[p], row[q]);
                    row[p] = c.mul(x)?.sub(s.mul(y)?)?;
                    row[q] = s.mul(x)?.add(c.mul(y)?)?;
                }
            }
        }
        if !rotated {
            break;
        }
    }
    let sigma: Vec<Num> = (0..n)
        .map(|c| dot_cols(&u, c, c).and_then(|s| s.sqrt()))
        .collect::<N<_>>()?;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&x, &y| sigma[y].cmp(sigma[x]));
    let mut uu = vec![vec![Num::zero().like(k); n]; m];
    let mut vv = vec![vec![Num::zero().like(k); n]; n];
    let mut s = vec![vec![Num::zero().like(k); n]; n];
    for (new, &old) in order.iter().enumerate() {
        s[new][new] = sigma[old];
        for r in 0..m {
            uu[r][new] = if sigma[old].is_zero() {
                Num::zero().like(k)
            } else {
                u[r][old].div(sigma[old])?
            };
        }
        for r in 0..n {
            vv[r][new] = v[r][old];
        }
    }
    Ok((uu, s, vv))
}

/// Results of iterative methods (eigenvalues, the SVD) keep 30 significant digits: the
/// last few of 34 carry rounding from the iterations.
fn settle(g: Grid) -> Grid {
    g.into_iter()
        .map(|row| row.into_iter().map(settle_one).collect())
        .collect()
}

fn settle_one(n: Num) -> Num {
    match n {
        Num::Exact(d) if !d.is_zero() => {
            let whole = d
                .round(0, crate::decimal::Rounding::Down)
                .to_plain(0)
                .trim_start_matches('-')
                .trim_start_matches('0')
                .len() as i64;
            let leading = if whole > 0 {
                whole
            } else {
                // 0.000123: the first significant digit is 4 places in.
                let text = d.to_plain(0);
                let frac = text.split_once('.').map_or("", |(_, f)| f);
                -((frac.len() - frac.trim_start_matches('0').len()) as i64)
            };
            let places = (30 - leading).clamp(0, 60) as u32;
            Num::Exact(d.round(places, crate::decimal::Rounding::HalfEven))
        }
        other => other,
    }
}

/// The module `matrix` functions: `Ok(Err(reason))` when one can't give an answer.
pub(crate) fn module_function(name: &str, m: &Value, span: Span) -> R<Result<Value, String>> {
    let Value::Matrix(m) = m else {
        return Err(internal(span));
    };
    let g = grid(m, span)?;
    let square = |what: &str| -> R<()> {
        if m.rows != m.cols {
            return Err(problem(
                format!(
                    "`{what}` needs a square matrix, but this one is {}.",
                    size(m.rows, m.cols)
                ),
                span,
            ));
        }
        Ok(())
    };
    let list = |items: Vec<Value>| Value::List(Arc::new(items));
    Ok(match name {
        "cholesky" => {
            square(name)?;
            match at!(span, cholesky(&g)) {
                Some(l) => Ok(from_grid(&l)),
                None => Err("the matrix isn't symmetric and positive definite".into()),
            }
        }
        "lu" => {
            square(name)?;
            let (l, u, p) = at!(span, lu(&g));
            Ok(list(vec![from_grid(&l), from_grid(&u), from_grid(&p)]))
        }
        "qr" => {
            let (q, r) = at!(span, qr(&g));
            Ok(list(vec![from_grid(&q), from_grid(&r)]))
        }
        "svd" => {
            let (u, s, v) = at!(span, svd(&g));
            Ok(list(vec![
                from_grid(&settle(u)),
                from_grid(&settle(s)),
                from_grid(&settle(v)),
            ]))
        }
        "eigenvalues" | "eigenvectors" => {
            square(name)?;
            match at!(span, symmetric_eigen(&g)) {
                Some((values, vectors)) => Ok(if name == "eigenvalues" {
                    list(
                        values
                            .into_iter()
                            .map(|n| like(&Value::Decimal(crate::decimal::Dec::ZERO), settle_one(n)))
                            .collect(),
                    )
                } else {
                    from_grid(&settle(vectors))
                }),
                None => Err(
                    "Doll 0.4 finds eigenvalues of symmetric matrices only, and this one isn't symmetric".into(),
                ),
            }
        }
        _ => return Err(internal(span)),
    })
}

impl<'p> Interp<'p, '_> {
    pub(crate) fn matrix_literal(&mut self, rows: &'p [Vec<Expr>]) -> R<Value> {
        let cols = rows[0].len();
        let mut data = Vec::new();
        for row in rows {
            for e in row {
                data.push(self.expr(e)?);
            }
        }
        // Whole and decimal elements together become decimals, as in lists.
        if data.iter().any(|v| matches!(v, Value::Decimal(_)))
            && data.iter().any(|v| matches!(v, Value::Whole(_)))
        {
            data = data
                .into_iter()
                .map(|v| match v {
                    Value::Whole(n) => Value::Decimal(crate::decimal::Dec::from_i64(n)),
                    v => v,
                })
                .collect();
        }
        Ok(matrix(rows.len(), cols, data))
    }

    /// `+ - * /` where a side is a matrix.
    pub(crate) fn matrix_binary(
        &mut self,
        op: BinaryOp,
        l: Value,
        r: Value,
        l_lit: bool,
        r_lit: bool,
        span: Span,
    ) -> R<Value> {
        match (&l, &r) {
            (Value::Matrix(a), Value::Matrix(b)) => match op {
                BinaryOp::Add | BinaryOp::Subtract => {
                    if a.rows != b.rows || a.cols != b.cols {
                        return Err(problem(
                            format!(
                                "These matrices have different sizes: {} and {}.",
                                size(a.rows, a.cols),
                                size(b.rows, b.cols)
                            ),
                            span,
                        ));
                    }
                    let data = a
                        .data
                        .iter()
                        .zip(&b.data)
                        .map(|(x, y)| self.binary(op, x.clone(), y.clone(), false, false, span))
                        .collect::<R<Vec<_>>>()?;
                    Ok(matrix(a.rows, a.cols, data))
                }
                BinaryOp::Multiply => {
                    if a.cols != b.rows {
                        return Err(problem(
                            format!(
                                "A {} matrix can't be multiplied by a {} matrix: the first needs as many columns as the second has rows.",
                                size(a.rows, a.cols),
                                size(b.rows, b.cols)
                            ),
                            span,
                        ));
                    }
                    let mut data = Vec::with_capacity(a.rows * b.cols);
                    for i in 0..a.rows {
                        for j in 0..b.cols {
                            let mut sum: Option<Value> = None;
                            for k in 0..a.cols {
                                let p = self.binary(
                                    BinaryOp::Multiply,
                                    a.at(i, k).clone(),
                                    b.at(k, j).clone(),
                                    false,
                                    false,
                                    span,
                                )?;
                                sum = Some(match sum {
                                    None => p,
                                    Some(s) => {
                                        self.binary(BinaryOp::Add, s, p, false, false, span)?
                                    }
                                });
                            }
                            data.push(sum.ok_or_else(|| internal(span))?);
                        }
                    }
                    Ok(matrix(a.rows, b.cols, data))
                }
                _ => Err(internal(span)),
            },
            (Value::Matrix(a), Value::List(v)) if op == BinaryOp::Multiply => {
                if a.cols != v.len() {
                    return Err(problem(
                        format!(
                            "A {} matrix needs a list of {} items, but this list has {}.",
                            size(a.rows, a.cols),
                            a.cols,
                            v.len()
                        ),
                        span,
                    ));
                }
                let mut out = Vec::with_capacity(a.rows);
                for i in 0..a.rows {
                    let mut sum: Option<Value> = None;
                    for (k, x) in v.iter().enumerate() {
                        let p = self.binary(
                            BinaryOp::Multiply,
                            a.at(i, k).clone(),
                            x.clone(),
                            false,
                            false,
                            span,
                        )?;
                        sum = Some(match sum {
                            None => p,
                            Some(s) => self.binary(BinaryOp::Add, s, p, false, false, span)?,
                        });
                    }
                    out.push(sum.ok_or_else(|| internal(span))?);
                }
                Ok(Value::List(Arc::new(out)))
            }
            (Value::Matrix(a), x) => {
                let data = a
                    .data
                    .iter()
                    .map(|e| self.binary(op, e.clone(), x.clone(), false, r_lit, span))
                    .collect::<R<Vec<_>>>()?;
                Ok(matrix(a.rows, a.cols, data))
            }
            (x, Value::Matrix(b)) => {
                let data = b
                    .data
                    .iter()
                    .map(|e| self.binary(op, x.clone(), e.clone(), l_lit, false, span))
                    .collect::<R<Vec<_>>>()?;
                Ok(matrix(b.rows, b.cols, data))
            }
            _ => Err(internal(span)),
        }
    }

    fn index(&mut self, e: &'p Expr, limit: usize, what: &str) -> R<usize> {
        let i = self.count(e, what)?;
        if i < 1 || i as u64 > limit as u64 {
            return Err(problem(
                format!("There's no {what} {i}: there are {limit}, numbered from 1."),
                e.span,
            ));
        }
        Ok((i - 1) as usize)
    }

    fn matrix_value(&mut self, e: &'p Expr) -> R<Arc<Matrix>> {
        match self.expr(e)? {
            Value::Matrix(m) => Ok(m),
            _ => Err(internal(e.span)),
        }
    }

    fn list_value(&mut self, e: &'p Expr) -> R<Arc<Vec<Value>>> {
        match self.expr(e)? {
            Value::List(l) => Ok(l),
            _ => Err(internal(e.span)),
        }
    }

    pub(crate) fn matrix_op(&mut self, op: MatrixOp, args: &'p [Expr], span: Span) -> R<Value> {
        let zero = Value::Decimal(crate::decimal::Dec::ZERO);
        Ok(match op {
            MatrixOp::Identity => {
                let n = self.count(&args[0], "identity")?;
                if !(1..=10_000).contains(&n) {
                    return Err(problem(
                        format!("A matrix size must be from 1 to 10000, but this is {n}."),
                        args[0].span,
                    ));
                }
                from_grid(&identity(n as usize, Num::zero()))
            }
            MatrixOp::Zeros => {
                let r = self.count(&args[0], "zeros")?;
                let c = self.count(&args[1], "zeros")?;
                if !(1..=10_000).contains(&r) || !(1..=10_000).contains(&c) {
                    return Err(problem("A matrix size must be from 1 to 10000.", span));
                }
                matrix(r as usize, c as usize, vec![zero; (r * c) as usize])
            }
            MatrixOp::FromRows => {
                let rows = args
                    .iter()
                    .map(|a| self.list_value(a))
                    .collect::<R<Vec<_>>>()?;
                let cols = rows[0].len();
                if let Some((i, r)) = rows.iter().enumerate().find(|(_, r)| r.len() != cols) {
                    return Err(problem(
                        format!(
                            "Row {} has {} items, but row 1 has {cols}: every row of a matrix must be the same length.",
                            i + 1,
                            r.len()
                        ),
                        args[i].span,
                    ));
                }
                if cols == 0 {
                    return Err(problem("A matrix needs at least one column.", span));
                }
                let data = rows.iter().flat_map(|r| r.iter().cloned()).collect();
                matrix(rows.len(), cols, data)
            }
            MatrixOp::Rows => Value::Whole(self.matrix_value(&args[0])?.rows as i64),
            MatrixOp::Columns => Value::Whole(self.matrix_value(&args[0])?.cols as i64),
            MatrixOp::Transpose => {
                let m = self.matrix_value(&args[0])?;
                let mut data = Vec::with_capacity(m.data.len());
                for c in 0..m.cols {
                    for r in 0..m.rows {
                        data.push(m.at(r, c).clone());
                    }
                }
                matrix(m.cols, m.rows, data)
            }
            MatrixOp::Row => {
                let m = self.matrix_value(&args[1])?;
                let r = self.index(&args[0], m.rows, "row")?;
                Value::List(Arc::new((0..m.cols).map(|c| m.at(r, c).clone()).collect()))
            }
            MatrixOp::Column => {
                let m = self.matrix_value(&args[1])?;
                let c = self.index(&args[0], m.cols, "column")?;
                Value::List(Arc::new((0..m.rows).map(|r| m.at(r, c).clone()).collect()))
            }
            MatrixOp::Element => {
                let m = self.matrix_value(&args[2])?;
                let r = self.index(&args[0], m.rows, "row")?;
                let c = self.index(&args[1], m.cols, "column")?;
                m.at(r, c).clone()
            }
            MatrixOp::Determinant => {
                let m = self.matrix_value(&args[0])?;
                if m.rows != m.cols {
                    return Err(problem(
                        format!(
                            "Only a square matrix has a determinant, but this one is {}.",
                            size(m.rows, m.cols)
                        ),
                        span,
                    ));
                }
                let d = at!(span, determinant(grid(&m, span)?));
                like(&zero, d)
            }
            MatrixOp::Inverse => {
                let m = self.matrix_value(&args[0])?;
                if m.rows != m.cols {
                    return Err(problem(
                        format!(
                            "Only a square matrix has an inverse, but this one is {}.",
                            size(m.rows, m.cols)
                        ),
                        span,
                    ));
                }
                let g = grid(&m, span)?;
                let k = kind_of(&g);
                match at!(span, solve_grid(g, identity(m.rows, k))) {
                    Some(inv) => from_grid(&inv),
                    None => {
                        Value::Failed(Arc::from("the matrix is singular, so it has no inverse"))
                    }
                }
            }
            MatrixOp::LinearSolve => {
                let m = self.matrix_value(&args[0])?;
                let v = self.list_value(&args[1])?;
                if m.rows != m.cols {
                    return Err(problem(
                        format!(
                            "`solve … with` needs a square matrix, but this one is {}.",
                            size(m.rows, m.cols)
                        ),
                        span,
                    ));
                }
                if v.len() != m.rows {
                    return Err(problem(
                        format!(
                            "A {} matrix needs a list of {} items, but this list has {}.",
                            size(m.rows, m.cols),
                            m.rows,
                            v.len()
                        ),
                        args[1].span,
                    ));
                }
                let b: Grid = v
                    .iter()
                    .map(|x| raw(x).map(|n| vec![n]).ok_or_else(|| internal(span)))
                    .collect::<R<_>>()?;
                let template = v[0].clone();
                match at!(span, solve_grid(grid(&m, span)?, b)) {
                    Some(x) => {
                        Value::List(Arc::new(x.iter().map(|r| like(&template, r[0])).collect()))
                    }
                    None => Value::Failed(Arc::from(
                        "the matrix is singular, so the system has no single answer",
                    )),
                }
            }
            MatrixOp::Dot | MatrixOp::Cross => {
                let u = self.list_value(&args[0])?;
                let v = self.list_value(&args[1])?;
                if u.len() != v.len() {
                    return Err(problem(
                        format!(
                            "These lists have different lengths: {} and {}.",
                            u.len(),
                            v.len()
                        ),
                        span,
                    ));
                }
                if op == MatrixOp::Cross {
                    if u.len() != 3 {
                        return Err(problem(
                            format!(
                                "`cross of` needs two lists of 3 items, but these have {}.",
                                u.len()
                            ),
                            span,
                        ));
                    }
                    let mut out = Vec::new();
                    for (i, j) in [(1, 2), (2, 0), (0, 1)] {
                        let a = self.binary(
                            BinaryOp::Multiply,
                            u[i].clone(),
                            v[j].clone(),
                            false,
                            false,
                            span,
                        )?;
                        let b = self.binary(
                            BinaryOp::Multiply,
                            u[j].clone(),
                            v[i].clone(),
                            false,
                            false,
                            span,
                        )?;
                        out.push(self.binary(BinaryOp::Subtract, a, b, false, false, span)?);
                    }
                    Value::List(Arc::new(out))
                } else {
                    let mut sum: Option<Value> = None;
                    for (a, b) in u.iter().zip(v.iter()) {
                        let p = self.binary(
                            BinaryOp::Multiply,
                            a.clone(),
                            b.clone(),
                            false,
                            false,
                            span,
                        )?;
                        sum = Some(match sum {
                            None => p,
                            Some(s) => self.binary(BinaryOp::Add, s, p, false, false, span)?,
                        });
                    }
                    sum.unwrap_or(zero)
                }
            }
            MatrixOp::Norm => {
                let v = self.list_value(&args[0])?;
                let Some(first) = v.first().cloned() else {
                    return Ok(zero);
                };
                let mut s = Num::zero().like(raw(&first).unwrap_or(Num::zero()));
                for x in v.iter() {
                    let n = raw(x).ok_or_else(|| internal(span))?;
                    s = at!(span, n.mul(n).and_then(|q| s.add(q)));
                }
                like(&first, at!(span, s.sqrt()))
            }
            MatrixOp::ElementwiseProduct | MatrixOp::ElementwiseQuotient => {
                let bop = if op == MatrixOp::ElementwiseProduct {
                    BinaryOp::Multiply
                } else {
                    BinaryOp::Divide
                };
                match (self.expr(&args[0])?, self.expr(&args[1])?) {
                    (Value::Matrix(a), Value::Matrix(b)) => {
                        if a.rows != b.rows || a.cols != b.cols {
                            return Err(problem(
                                format!(
                                    "These matrices have different sizes: {} and {}.",
                                    size(a.rows, a.cols),
                                    size(b.rows, b.cols)
                                ),
                                span,
                            ));
                        }
                        let data = a
                            .data
                            .iter()
                            .zip(&b.data)
                            .map(|(x, y)| {
                                self.binary(bop, x.clone(), y.clone(), false, false, span)
                            })
                            .collect::<R<Vec<_>>>()?;
                        matrix(a.rows, a.cols, data)
                    }
                    (Value::List(a), Value::List(b)) => {
                        if a.len() != b.len() {
                            return Err(problem(
                                format!(
                                    "These lists have different lengths: {} and {}.",
                                    a.len(),
                                    b.len()
                                ),
                                span,
                            ));
                        }
                        let data = a
                            .iter()
                            .zip(b.iter())
                            .map(|(x, y)| {
                                self.binary(bop, x.clone(), y.clone(), false, false, span)
                            })
                            .collect::<R<Vec<_>>>()?;
                        Value::List(Arc::new(data))
                    }
                    _ => return Err(internal(span)),
                }
            }
            MatrixOp::CovarianceMatrix | MatrixOp::CorrelationMatrix => {
                let m = self.matrix_value(&args[0])?;
                if m.rows < 2 {
                    return Err(problem(
                        "A covariance needs at least 2 rows of observations.",
                        span,
                    ));
                }
                let g = grid(&m, span)?;
                let k = kind_of(&g);
                let n = Num::int(m.rows as i64).like(k);
                let means: Vec<Num> = (0..m.cols)
                    .map(|c| {
                        let mut s = Num::zero().like(k);
                        for row in &g {
                            s = s.add(row[c])?;
                        }
                        s.div(n)
                    })
                    .collect::<N<_>>()
                    .map_err(|e| problem(e, span))?;
                let n1 = Num::int(m.rows as i64 - 1).like(k);
                let mut cov = vec![vec![Num::zero().like(k); m.cols]; m.cols];
                for i in 0..m.cols {
                    for j in 0..m.cols {
                        let mut s = Num::zero().like(k);
                        for row in &g {
                            let p = at!(
                                span,
                                row[i]
                                    .sub(means[i])
                                    .and_then(|a| row[j].sub(means[j]).and_then(|b| a.mul(b)))
                            );
                            s = at!(span, s.add(p));
                        }
                        cov[i][j] = at!(span, s.div(n1));
                    }
                }
                if op == MatrixOp::CorrelationMatrix {
                    let sd: Vec<Num> = (0..m.cols)
                        .map(|i| cov[i][i].sqrt())
                        .collect::<N<_>>()
                        .map_err(|e| problem(e, span))?;
                    if sd.iter().any(|s| s.is_zero()) {
                        return Err(problem(
                            "`correlation matrix of` needs columns whose values aren't all the same.",
                            span,
                        ));
                    }
                    for i in 0..m.cols {
                        for j in 0..m.cols {
                            cov[i][j] = if i == j {
                                Num::int(1).like(k)
                            } else if j < i {
                                // Mirror the upper half, so the matrix is exactly symmetric.
                                cov[j][i]
                            } else {
                                at!(span, cov[i][j].div(sd[i]).and_then(|x| x.div(sd[j])))
                            };
                        }
                    }
                }
                from_grid(&cov)
            }
        })
    }
}
