//! `doll serve` (Doll 0.9): the formulas of a Doll program, called from other languages.
//!
//! The protocol is JSON, one message per line. When the program is checked, the server
//! writes what it offers:
//!
//! ```text
//! {"doll":"0.9.0","protocol":1,"formulas":[{"name":"pmt","inputs":[{"name":"loan","kind":"money"}]}],"skipped":[]}
//! ```
//!
//! or `{"error":"…"}` with the program's problems, and stops. Then each request
//!
//! ```text
//! {"id":1,"call":"pmt","args":["200000.00 USD","6%",360]}
//! {"id":2,"call":"pmt","rows":[[…],[…]]}
//! ```
//!
//! gets one answer: `{"id":1,"value":…}` or `{"id":1,"error":"…"}`, and for `rows`
//! `{"id":2,"values":[…]}`, where each item is a value or `{"error":"…"}`.
//!
//! **Inputs** are read by the kind each input declares: numbers as JSON numbers or, to
//! keep every digit, as text (`"0.1"`); money as `"12.50 USD"`; percentages as `"8%"`;
//! dates as `"2026-12-14"`; times as `"2026-12-14T14:30:00Z"`; choices by option name;
//! records as objects; lists as arrays; `null` for missing. Every value may also be
//! written in the tagged form answers use.
//!
//! **Answers** say what they are, and numbers are exact text: `{"decimal":"0.3"}`,
//! `{"whole":5}`, `{"approximate":0.1}`, `{"money":"12.50","currency":"USD"}`,
//! `{"percent":"8.25"}` (percentage points), `{"text":"…"}`, `{"yes_no":true}`,
//! `{"date":"2026-12-14"}`, `{"time":"2026-12-14T14:30:00Z"}`, `{"choice":"paid"}`,
//! `{"list":[…]}`, `{"record":"Sale","fields":{…}}`, `{"matrix":[[…]]}`,
//! `{"missing":true}`.

use doll_load::Loaded;
use doll_run::{Dec, Lookup, LookupError, Record, Session, Value};
use doll_syntax::ast::{Field, Name, StmtKind, Type, TypeKind};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::Arc;

/// The version of the protocol. It changes only when an old client would misread it.
pub const PROTOCOL: u32 = 1;

/// The records and choices of a program, to read inputs by.
struct Kinds<'p> {
    records: HashMap<String, &'p [Field]>,
    choices: HashMap<String, &'p [Name]>,
}

impl<'p> Kinds<'p> {
    fn of(loaded: &'p Loaded) -> Kinds<'p> {
        let mut records = HashMap::new();
        let mut choices = HashMap::new();
        for s in &loaded.program.statements {
            match &s.kind {
                StmtKind::Record { name, fields } => {
                    records.insert(name.text.clone(), fields.as_slice());
                }
                StmtKind::Choice { name, options } => {
                    choices.insert(name.text.clone(), options.as_slice());
                }
                _ => {}
            }
        }
        Kinds { records, choices }
    }

    /// A JSON input as a value of kind `ty`.
    fn decode(&self, j: &Json, ty: &TypeKind, what: &str) -> Result<Value, String> {
        let wrong = |kind: &str| format!("{what} should be {kind}, but it is {j}.");
        // The tagged form answers use is accepted for every kind.
        let tagged = |key: &str| {
            j.as_object()
                .filter(|o| o.len() <= 2)
                .and_then(|o| o.get(key))
        };
        Ok(match ty {
            TypeKind::Maybe(inner) => match j {
                Json::Null => Value::Missing,
                _ if tagged("missing").is_some() => Value::Missing,
                _ => self.decode(j, &inner.kind, what)?,
            },
            TypeKind::Decimal => {
                let j = tagged("decimal").unwrap_or(j);
                Value::Decimal(number(j).ok_or_else(|| wrong("a decimal number"))?)
            }
            TypeKind::Whole => {
                let j = tagged("whole").unwrap_or(j);
                let d = number(j).ok_or_else(|| wrong("a whole number"))?;
                Value::Whole(
                    d.is_integer()
                        .then(|| d.to_i64())
                        .flatten()
                        .ok_or_else(|| wrong("a whole number"))?,
                )
            }
            TypeKind::Approximate => {
                let j = tagged("approximate").unwrap_or(j);
                let x = match j {
                    Json::Number(n) => n.as_f64(),
                    Json::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                }
                .filter(|x| x.is_finite())
                .ok_or_else(|| wrong("a number"))?;
                Value::Approx(x)
            }
            TypeKind::Money => {
                let (amount, currency) = match (tagged("money"), j.get("currency")) {
                    (Some(a), Some(Json::String(c))) => (number(a), c.clone()),
                    _ => match j.as_str().and_then(|s| s.trim().rsplit_once(' ')) {
                        Some((a, c)) => (Dec::parse_exact(a.trim()), c.to_string()),
                        None => (None, String::new()),
                    },
                };
                let ok = currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase());
                match amount {
                    Some(a) if ok => Value::Money(a, Arc::from(currency.as_str())),
                    _ => return Err(wrong("an amount with its currency, such as \"12.50 USD\"")),
                }
            }
            TypeKind::Percent => {
                let points = match tagged("percent") {
                    Some(p) => number(p),
                    None => j
                        .as_str()
                        .and_then(|s| s.trim().strip_suffix('%'))
                        .and_then(|p| Dec::parse_exact(p.trim())),
                };
                Value::Percent(
                    points
                        .ok_or_else(|| wrong("a percentage, such as \"8.25%\""))?
                        .div_100(),
                )
            }
            TypeKind::Text => {
                let j = tagged("text").unwrap_or(j);
                Value::Text(Arc::from(j.as_str().ok_or_else(|| wrong("text"))?))
            }
            TypeKind::YesNo => {
                let j = tagged("yes_no").unwrap_or(j);
                Value::YesNo(j.as_bool().ok_or_else(|| wrong("true or false"))?)
            }
            TypeKind::Date => {
                let j = tagged("date").unwrap_or(j);
                let days = j
                    .as_str()
                    .and_then(date)
                    .ok_or_else(|| wrong("a date, such as \"2026-12-14\""))?;
                Value::Date(days)
            }
            TypeKind::Time => {
                let j = tagged("time").unwrap_or(j);
                let t = j
                    .as_str()
                    .and_then(doll_syntax::time::parse_iso)
                    .ok_or_else(|| {
                        wrong("a time with its offset, such as \"2026-12-14T14:30:00Z\"")
                    })?;
                Value::Time(t)
            }
            TypeKind::List(inner) => {
                let j = tagged("list").unwrap_or(j);
                let items = j.as_array().ok_or_else(|| wrong("a list"))?;
                let values = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        self.decode(item, &inner.kind, &format!("item {} of {what}", i + 1))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Value::List(Arc::new(values))
            }
            // An object from text keys to values, or a list of `[key, value]` pairs.
            TypeKind::Lookup(key_kind, value_kind) => {
                let j = tagged("lookup").filter(|l| l.is_array()).unwrap_or(j);
                let pairs: Vec<(Json, &Json)> = match j {
                    Json::Object(o) => o
                        .iter()
                        .map(|(k, v)| (Json::String(k.clone()), v))
                        .collect(),
                    Json::Array(items) => items
                        .iter()
                        .map(|p| match p.as_array().map(Vec::as_slice) {
                            Some([k, v]) => Ok((k.clone(), v)),
                            _ => Err(wrong(
                                "a lookup: an object, or a list of [key, value] pairs",
                            )),
                        })
                        .collect::<Result<_, _>>()?,
                    _ => {
                        return Err(wrong(
                            "a lookup: an object, or a list of [key, value] pairs",
                        ));
                    }
                };
                let mut entries = Vec::with_capacity(pairs.len());
                for (k, v) in pairs {
                    let key = self.decode(&k, &key_kind.kind, &format!("a key of {what}"))?;
                    let value =
                        self.decode(v, &value_kind.kind, &format!("the value for {k} in {what}"))?;
                    entries.push((key, value));
                }
                match Lookup::new(entries) {
                    Ok(l) => Value::Lookup(Arc::new(l)),
                    Err(LookupError::Twice(k)) => {
                        let shown = match &k {
                            Value::Text(t) => format!("{t:?}"),
                            other => other.to_string(),
                        };
                        return Err(format!("{what} has the key {shown} twice."));
                    }
                    Err(LookupError::NotAKey) => return Err(wrong("a lookup")),
                }
            }
            TypeKind::Named(name) if self.choices.contains_key(name) => {
                let j = tagged("choice").unwrap_or(j);
                let given = j.as_str().ok_or_else(|| wrong("an option name"))?;
                let option = self.choices[name]
                    .iter()
                    .find(|o| doll_syntax::display_name(&o.text) == given)
                    .ok_or_else(|| {
                        let names: Vec<String> = self.choices[name]
                            .iter()
                            .map(|o| doll_syntax::display_name(&o.text))
                            .collect();
                        format!(
                            "{what} should be an option of `{}` ({}), but it is {j}.",
                            doll_syntax::display_name(name),
                            names.join(", ")
                        )
                    })?;
                Value::Choice(Arc::from(option.text.as_str()))
            }
            TypeKind::Named(name) if self.records.contains_key(name) => {
                let fields_json = match (j.get("record"), j.get("fields")) {
                    (Some(_), Some(f)) => f,
                    _ => j,
                };
                let obj = fields_json.as_object().ok_or_else(|| {
                    wrong(&format!(
                        "a `{}` record (an object)",
                        doll_syntax::display_name(name)
                    ))
                })?;
                let mut fields = Vec::new();
                let mut currency: Option<Arc<str>> = None;
                for f in self.records[name] {
                    let given = obj.get(&f.name.text).unwrap_or(&Json::Null);
                    if given.is_null() && !matches!(f.ty.kind, TypeKind::Maybe(_)) {
                        return Err(format!(
                            "{what} has no `{}`, which every `{}` needs.",
                            f.name.text,
                            doll_syntax::display_name(name)
                        ));
                    }
                    let v = self.decode(
                        given,
                        &f.ty.kind,
                        &format!("field `{}` of {what}", f.name.text),
                    )?;
                    if let Value::Money(_, c) = &v {
                        match &currency {
                            Some(first) if first != c => {
                                return Err(format!(
                                    "All money in one `{}` must be in one currency, but {what} has {first} and {c}.",
                                    doll_syntax::display_name(name)
                                ));
                            }
                            _ => currency = Some(c.clone()),
                        }
                    }
                    fields.push((Arc::from(f.name.text.as_str()), v));
                }
                if let Some(extra) = obj
                    .keys()
                    .find(|k| !self.records[name].iter().any(|f| &f.name.text == *k))
                {
                    return Err(format!(
                        "{what} has a field `{extra}`, which `{}` doesn't have.",
                        doll_syntax::display_name(name)
                    ));
                }
                Value::Record(Arc::new(Record {
                    name: Arc::from(name.as_str()),
                    fields,
                }))
            }
            other => {
                return Err(format!(
                    "{what} is {}, which can't be given from outside Doll.",
                    Type {
                        kind: other.clone(),
                        decimals: None,
                        span: doll_syntax::Span::new(0, 0),
                    }
                    .to_text()
                ));
            }
        })
    }
}

/// A JSON number, or text that is a plain decimal number.
fn number(j: &Json) -> Option<Dec> {
    match j {
        // More than 34 significant digits would be rounded, so they aren't accepted.
        Json::String(s) => Dec::parse_exact(s.trim()),
        Json::Number(n) => match Dec::parse(&n.to_string()) {
            Some(d) => (!d.is_inexact()).then_some(d),
            None => n.as_f64().and_then(Dec::from_f64),
        },
        _ => None,
    }
}

fn date(s: &str) -> Option<i64> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d) = (
        s[0..4].parse().ok()?,
        s[5..7].parse().ok()?,
        s[8..10].parse().ok()?,
    );
    if !(1..=12).contains(&m) || d == 0 || d > doll_syntax::days_in_month(y, m) || y < 1 {
        return None;
    }
    Some(doll_run::dates::from_civil(y, m, d))
}

/// A value as a self-describing answer.
pub fn encode(v: &Value) -> Result<Json, String> {
    Ok(match v {
        Value::Decimal(d) => json!({ "decimal": d.to_plain(0) }),
        Value::Whole(n) => json!({ "whole": n }),
        Value::Approx(x) => json!({ "approximate": x }),
        Value::Money(d, c) => json!({
            "money": d.to_plain(doll_run::minor_units(c)),
            "currency": c.as_ref(),
        }),
        Value::Percent(d) => json!({ "percent": d.times_100().to_plain(0) }),
        Value::Text(t) => json!({ "text": t.as_ref() }),
        Value::YesNo(b) => json!({ "yes_no": b }),
        Value::Date(d) => json!({ "date": doll_run::dates::format(*d) }),
        Value::Time(t) => json!({ "time": doll_syntax::time::format_utc(*t) }),
        Value::Choice(c) => json!({ "choice": doll_syntax::display_name(c) }),
        Value::List(items) => {
            json!({ "list": items.iter().map(encode).collect::<Result<Vec<_>, _>>()? })
        }
        Value::Record(r) => {
            let mut fields = Map::new();
            for (name, value) in &r.fields {
                fields.insert(name.to_string(), encode(value)?);
            }
            json!({ "record": doll_syntax::display_name(&r.name), "fields": fields })
        }
        Value::Matrix(m) => {
            let mut rows = Vec::with_capacity(m.rows);
            for r in 0..m.rows {
                rows.push(
                    (0..m.cols)
                        .map(|c| encode(m.at(r, c)))
                        .collect::<Result<Vec<_>, _>>()?,
                );
            }
            json!({ "matrix": rows })
        }
        Value::Lookup(l) => {
            let mut pairs = Vec::with_capacity(l.entries().len());
            for (k, v) in l.entries() {
                pairs.push(json!([encode(k)?, encode(v)?]));
            }
            json!({ "lookup": pairs })
        }
        Value::Missing => json!({ "missing": true }),
        Value::Failed(reason) => return Err(reason.to_string()),
        Value::Jet(j) => encode(&j.value)?,
        Value::Random(_) => return Err("A random generator can't be given outside Doll.".into()),
    })
}

/// What the server offers, or why it can't offer a formula.
struct Offer<'p> {
    inputs: Vec<(String, &'p Type)>,
}

/// Serves the formulas of the program's main file until `input` ends.
pub fn serve(loaded: &Loaded, input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let problems = loaded.check();
    if !problems.is_empty() {
        let text: Vec<String> = problems.iter().map(|p| loaded.map.render(p)).collect();
        writeln!(out, "{}", json!({ "error": text.join("\n") }))?;
        return out.flush();
    }
    let session = Session::new(&loaded.program, doll_run::Options::default());
    let kinds = Kinds::of(loaded);
    let main = loaded.files.first().map(|(p, _)| p.as_str()).unwrap_or("");
    let mut offers: HashMap<String, Offer> = HashMap::new();
    let mut listed = Vec::new();
    let mut skipped = Vec::new();
    for f in session.formulas() {
        if loaded.map.locate(f.span.start).map(|(file, _)| file) != Some(main) {
            continue;
        }
        let untyped: Vec<&str> = f
            .params
            .iter()
            .filter(|p| p.ty.is_none())
            .map(|p| p.name.text.as_str())
            .collect();
        if !untyped.is_empty() {
            skipped.push(json!({
                "name": f.name,
                "reason": format!("give every input a kind, such as `{} as decimal`", untyped[0]),
            }));
            continue;
        }
        let inputs: Vec<(String, &Type)> = f
            .params
            .iter()
            .filter_map(|p| p.ty.as_ref().map(|t| (p.name.text.clone(), t)))
            .collect();
        let described: Vec<Json> = inputs
            .iter()
            .map(|(n, t)| {
                let mut d = json!({ "name": n, "kind": t.to_text() });
                // A choice lists its options, so a client can offer them.
                let base = match &t.kind {
                    TypeKind::Maybe(inner) => &inner.kind,
                    k => k,
                };
                if let TypeKind::Named(c) = base
                    && let Some(options) = kinds.choices.get(c)
                {
                    d["options"] = json!(
                        options
                            .iter()
                            .map(|o| doll_syntax::display_name(&o.text))
                            .collect::<Vec<_>>()
                    );
                }
                d
            })
            .collect();
        listed.push(json!({ "name": f.name, "inputs": described }));
        offers.insert(f.name.clone(), Offer { inputs });
    }
    writeln!(
        out,
        "{}",
        json!({
            "doll": env!("CARGO_PKG_VERSION"),
            "protocol": PROTOCOL,
            "formulas": listed,
            "skipped": skipped,
        })
    )?;
    out.flush()?;

    let call = |name: &str, args: &Json| -> Result<Json, String> {
        let offer = offers
            .get(name)
            .ok_or_else(|| format!("There's no formula called `{name}` to call."))?;
        let args = args
            .as_array()
            .ok_or_else(|| "`args` should be a list of inputs.".to_string())?;
        if args.len() != offer.inputs.len() {
            return Err(format!(
                "`{name}` takes {} input{}, but this gives {}.",
                offer.inputs.len(),
                if offer.inputs.len() == 1 { "" } else { "s" },
                args.len()
            ));
        }
        let values = offer
            .inputs
            .iter()
            .zip(args)
            .map(|((n, t), a)| kinds.decode(a, &t.kind, &format!("`{n}`")))
            .collect::<Result<Vec<_>, _>>()?;
        encode(&session.call(name, values)?)
    };

    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Json>(&line) {
            Err(e) => json!({ "id": Json::Null, "error": format!("That isn't JSON: {e}.") }),
            Ok(req) => {
                let id = req.get("id").cloned().unwrap_or(Json::Null);
                match (
                    req.get("call").and_then(Json::as_str),
                    req.get("args"),
                    req.get("rows"),
                ) {
                    (Some(name), Some(args), None) => match call(name, args) {
                        Ok(v) => json!({ "id": id, "value": v }),
                        Err(e) => json!({ "id": id, "error": e }),
                    },
                    (Some(name), None, Some(Json::Array(rows))) => {
                        let values: Vec<Json> = rows
                            .iter()
                            .map(|row| match call(name, row) {
                                Ok(v) => v,
                                Err(e) => json!({ "error": e }),
                            })
                            .collect();
                        json!({ "id": id, "values": values })
                    }
                    _ => json!({
                        "id": id,
                        "error": "A request is {\"id\":…,\"call\":\"formula\",\"args\":[…]} or {\"id\":…,\"call\":\"formula\",\"rows\":[[…],…]}.",
                    }),
                }
            }
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

pub mod repl;

#[cfg(test)]
mod tests;
