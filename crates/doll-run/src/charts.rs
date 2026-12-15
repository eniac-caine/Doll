//! `chart … to "file.svg";` (Doll 0.12): drawing lists as SVG pictures.
//!
//! The values stay exact everywhere else; only placing them on the picture uses
//! approximate numbers. The same values always draw the same file, byte for byte.

use crate::value::Value;
use crate::{Interp, R, internal, problem};
use doll_syntax::ast::{ChartData, ChartStyle};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// A chart a program drew: where it went, and the picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chart {
    pub path: PathBuf,
    pub svg: String,
}

const WIDTH: f64 = 720.0;
const HEIGHT: f64 = 405.0;
const LEFT: f64 = 84.0;
const RIGHT: f64 = 28.0;
const TOP: f64 = 56.0;
const BOTTOM: f64 = 52.0;
const COLOURS: &[&str] = &[
    "#2563eb", "#dc2626", "#16a34a", "#9333ea", "#ea580c", "#0891b2",
];

/// What the scale up the side measures, for its labels.
#[derive(Clone, PartialEq)]
enum Unit {
    Number,
    Percent,
    Money(String),
}

/// What goes along the bottom.
enum Along {
    /// Positions 1, 2, 3, … or numbers given with `against`.
    Numbers(Vec<f64>),
    /// Dates or times: where each is, and how each is written.
    Moments(Vec<f64>, Vec<String>),
    /// Text: evenly spaced, in the order given.
    Labels(Vec<String>),
}

/// Everything needed to draw one chart.
struct Picture {
    style: ChartStyle,
    title: Option<String>,
    unit: Unit,
    series: Vec<(String, Vec<f64>)>,
    along: Along,
}

impl<'p> Interp<'p, '_> {
    pub(crate) fn chart(&mut self, c: &'p ChartData) -> R<()> {
        let mut series = Vec::with_capacity(c.series.len());
        let mut unit = None;
        for s in &c.series {
            let items = self.list_of(&s.values)?;
            let mut values = Vec::with_capacity(items.len());
            for v in items.iter() {
                let (x, u) = match v {
                    Value::Decimal(d) => (d.to_f64(), Unit::Number),
                    Value::Whole(n) => (*n as f64, Unit::Number),
                    Value::Approx(x) => (*x, Unit::Number),
                    Value::Percent(p) => (p.times_100().to_f64(), Unit::Percent),
                    Value::Money(a, cur) => (a.to_f64(), Unit::Money(cur.to_string())),
                    _ => return Err(internal(s.values.span)),
                };
                match &unit {
                    None => unit = Some(u),
                    Some(Unit::Money(first)) if Unit::Money(first.clone()) != u => {
                        let Unit::Money(other) = u else {
                            return Err(internal(s.values.span));
                        };
                        return Err(problem(
                            format!(
                                "This chart has amounts in {first} and in {other}, which can't share the scale up the side."
                            ),
                            s.values.span,
                        ));
                    }
                    Some(_) => {}
                }
                values.push(x);
            }
            series.push((s.label.clone(), values));
        }
        // A shorter series, such as a moving average, lines up with the end.
        let longest = series.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        let along = match &c.against {
            None => Along::Numbers((1..=longest).map(|i| i as f64).collect()),
            Some(x) => {
                let items = self.list_of(x)?;
                if items.len() != longest {
                    return Err(problem(
                        format!(
                            "The chart has {longest} values but {} places along the bottom; it needs one place for each value.",
                            items.len()
                        ),
                        x.span,
                    ));
                }
                along(&items).ok_or_else(|| internal(x.span))?
            }
        };
        let title = match &c.title {
            Some(t) => match self.expr(t)? {
                Value::Text(t) => Some(t.to_string()),
                _ => return Err(internal(t.span)),
            },
            None => None,
        };
        let Value::Text(path) = self.expr(&c.path)? else {
            return Err(internal(c.path.span));
        };
        let picture = Picture {
            style: c.style,
            title,
            unit: unit.unwrap_or(Unit::Number),
            series,
            along,
        };
        if self.quiet {
            return Ok(());
        }
        let svg = picture.draw();
        let written = Path::new(&*path);
        let full: PathBuf = if written.is_absolute() {
            written.to_path_buf()
        } else if c.folder.is_empty() {
            self.data_dir.join(&*path)
        } else {
            self.data_dir.join(format!("{}/{path}", c.folder))
        };
        save(&full, &svg).map_err(|m| problem(m, c.path.span))?;
        self.charts.push(Chart { path: full, svg });
        Ok(())
    }
}

/// Where values go along the bottom, from the list given with `against`.
fn along(items: &[Value]) -> Option<Along> {
    match items.first() {
        None => Some(Along::Numbers(Vec::new())),
        Some(Value::Date(_) | Value::Time(_)) => {
            const DAY: i64 = 86_400 * 1_000_000_000;
            let mut at = Vec::with_capacity(items.len());
            let mut moments = Vec::with_capacity(items.len());
            for v in items {
                match v {
                    Value::Date(d) => {
                        at.push(*d as f64);
                        moments.push(*d * DAY);
                    }
                    Value::Time(t) => {
                        at.push(*t as f64);
                        moments.push(*t);
                    }
                    _ => return None,
                }
            }
            // Times on different days are labelled by their dates alone.
            let mut days: Vec<i64> = moments.iter().map(|t| t.div_euclid(DAY)).collect();
            days.sort_unstable();
            days.dedup();
            let names = if days.len() == moments.len() {
                moments
                    .iter()
                    .map(|t| crate::dates::format(t.div_euclid(DAY)))
                    .collect()
            } else {
                moments.iter().map(|t| moment(*t)).collect()
            };
            Some(Along::Moments(at, names))
        }
        Some(Value::Text(_)) => Some(Along::Labels(items.iter().map(|v| v.to_string()).collect())),
        Some(_) => {
            let mut at = Vec::with_capacity(items.len());
            for v in items {
                at.push(match v {
                    Value::Decimal(d) => d.to_f64(),
                    Value::Whole(n) => *n as f64,
                    Value::Approx(x) => *x,
                    _ => return None,
                });
            }
            Some(Along::Numbers(at))
        }
    }
}

/// A time, short enough to label an axis: the date, and the time of day in UTC when it
/// isn't midnight.
fn moment(nanos: i64) -> String {
    const DAY: i64 = 86_400 * 1_000_000_000;
    let days = nanos.div_euclid(DAY);
    let rest = nanos.rem_euclid(DAY) / 1_000_000_000;
    let date = crate::dates::format(days);
    if rest == 0 {
        date
    } else {
        format!("{date} {:02}:{:02}", rest / 3600, rest % 3600 / 60)
    }
}

/// Writes the picture next to where it goes, then moves it into place, so a chart is
/// never half-written.
fn save(path: &Path, svg: &str) -> Result<(), String> {
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("Can't make the folder {}: {e}.", folder.display()))?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".doll-writing");
    let temp = path.with_file_name(name);
    std::fs::write(&temp, svg)
        .map_err(|e| format!("Can't draw the chart in {}: {e}.", path.display()))?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("Can't draw the chart in {}: {e}.", path.display())
    })
}

/// Ticks for a scale from `low` to `high`: about five, at round numbers.
fn ticks(low: f64, high: f64) -> (f64, f64, f64) {
    let (low, high) = if high > low {
        (low, high)
    } else if low == 0.0 {
        (-1.0, 1.0)
    } else {
        let pad = low.abs() * 0.1;
        (low - pad, high + pad)
    };
    let rough = (high - low) / 5.0;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * power)
        .find(|s| *s >= rough)
        .unwrap_or(10.0 * power);
    (
        (low / step).floor() * step,
        (high / step).ceil() * step,
        step,
    )
}

/// How many digits after the point a scale with this step needs.
fn places(step: f64) -> usize {
    let mut places = 0;
    let mut s = step;
    while places < 6 && (s - s.round()).abs() > 1e-9 * step.max(1.0) {
        s *= 10.0;
        places += 1;
    }
    places
}

/// A number for a label, with a thin separator every three digits.
fn number(x: f64, places: usize) -> String {
    let text = format!("{:.*}", places, if x == 0.0 { 0.0 } else { x });
    let (sign, text) = match text.strip_prefix('-') {
        Some(t) => ("-", t),
        None => ("", text.as_str()),
    };
    let (whole, fraction) = match text.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (text, None),
    };
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    match fraction {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// A coordinate, written the same way every time.
fn c(x: f64) -> String {
    let s = format!("{x:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

impl Picture {
    fn draw(&self) -> String {
        let mut svg = String::new();
        let _ = write!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" font-family=\"system-ui, -apple-system, 'Segoe UI', sans-serif\" font-size=\"12\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>\n",
            w = c(WIDTH),
            h = c(HEIGHT)
        );
        if let Some(t) = &self.title {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"28\" font-size=\"16\" font-weight=\"600\" fill=\"#111827\">{}</text>",
                c(LEFT),
                escape(t)
            );
        }
        let n = self.series.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
        if n == 0 {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#6b7280\">No values to draw</text>",
                c(WIDTH / 2.0),
                c(HEIGHT / 2.0)
            );
            svg.push_str("</svg>\n");
            return svg;
        }

        // The scale up the side.
        let all = self.series.iter().flat_map(|(_, v)| v.iter().copied());
        let (mut low, mut high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
            (l.min(x), h.max(x))
        });
        if self.style == ChartStyle::Bars {
            low = low.min(0.0);
            high = high.max(0.0);
        }
        let (y0, y1, ystep) = ticks(low, high);
        let plot_h = HEIGHT - TOP - BOTTOM;
        let plot_w = WIDTH - LEFT - RIGHT;
        let y = |v: f64| TOP + plot_h - (v - y0) / (y1 - y0) * plot_h;
        let yplaces = places(ystep);
        let mut t = y0;
        while t <= y1 + ystep * 1e-6 {
            let label = match &self.unit {
                Unit::Percent => format!("{}%", number(t, yplaces)),
                _ => number(t, yplaces),
            };
            let _ = writeln!(
                svg,
                "<line x1=\"{}\" y1=\"{yy}\" x2=\"{}\" y2=\"{yy}\" stroke=\"#e5e7eb\"/>\n<text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"#4b5563\">{}</text>",
                c(LEFT),
                c(WIDTH - RIGHT),
                c(LEFT - 8.0),
                c(y(t) + 4.0),
                escape(&label),
                yy = c(y(t)),
            );
            t += ystep;
        }
        if let Unit::Money(currency) = &self.unit {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"#4b5563\">{}</text>",
                c(LEFT - 8.0),
                c(TOP - 14.0),
                escape(currency)
            );
        }

        // Where each value goes along the bottom.
        let slots = self.style == ChartStyle::Bars || matches!(self.along, Along::Labels(_));
        let xs: Vec<f64> = if slots {
            let width = plot_w / n as f64;
            (0..n).map(|i| LEFT + width * (i as f64 + 0.5)).collect()
        } else {
            let at = match &self.along {
                Along::Numbers(at) | Along::Moments(at, _) => at.clone(),
                Along::Labels(_) => unreachable!("labels take slots"),
            };
            let (lo, hi) = at
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
                    (l.min(*x), h.max(*x))
                });
            let span = if hi > lo { hi - lo } else { 1.0 };
            let pad = if hi > lo { 0.0 } else { 0.5 };
            // A little room at each end, so nothing drawn at the edge is cut off.
            let inset = 12.0;
            at.iter()
                .map(|v| {
                    LEFT + inset + (v - lo + pad) / (span + 2.0 * pad) * (plot_w - 2.0 * inset)
                })
                .collect()
        };

        // Labels along the bottom: at most about eight, evenly chosen.
        let names: Vec<String> = match &self.along {
            Along::Numbers(at) => {
                let p = at.iter().map(|v| places_of(*v)).max().unwrap_or(0);
                at.iter().map(|v| number(*v, p)).collect()
            }
            Along::Moments(_, names) | Along::Labels(names) => names.clone(),
        };
        let widest = names.iter().map(|s| s.chars().count()).max().unwrap_or(1);
        let fit = ((plot_w / (widest as f64 * 7.0 + 16.0)) as usize).clamp(1, 12);
        let every = n.div_ceil(fit).max(1);
        let base = TOP + plot_h;
        let _ = writeln!(
            svg,
            "<line x1=\"{}\" y1=\"{b}\" x2=\"{}\" y2=\"{b}\" stroke=\"#9ca3af\"/>",
            c(LEFT),
            c(WIDTH - RIGHT),
            b = c(base)
        );
        for i in (0..n).step_by(every) {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#4b5563\">{}</text>",
                c(xs[i]),
                c(base + 18.0),
                escape(&names[i])
            );
        }

        if y0 < 0.0 && y1 > 0.0 {
            let _ = writeln!(
                svg,
                "<line x1=\"{}\" y1=\"{z}\" x2=\"{}\" y2=\"{z}\" stroke=\"#6b7280\"/>",
                c(LEFT),
                c(WIDTH - RIGHT),
                z = c(y(0.0))
            );
        }

        // The series.
        let count = self.series.len();
        for (k, (_, values)) in self.series.iter().enumerate() {
            let colour = COLOURS[k % COLOURS.len()];
            match self.style {
                ChartStyle::Line => {
                    let mut points = String::new();
                    for (i, v) in values.iter().enumerate() {
                        if i > 0 {
                            points.push(' ');
                        }
                        let _ = write!(points, "{},{}", c(xs[i + n - values.len()]), c(y(*v)));
                    }
                    let _ = writeln!(
                        svg,
                        "<polyline points=\"{points}\" fill=\"none\" stroke=\"{colour}\" stroke-width=\"2\" stroke-linejoin=\"round\"/>"
                    );
                }
                ChartStyle::Points => {
                    for (i, v) in values.iter().enumerate() {
                        let _ = writeln!(
                            svg,
                            "<circle cx=\"{}\" cy=\"{}\" r=\"3.5\" fill=\"{colour}\"/>",
                            c(xs[i + n - values.len()]),
                            c(y(*v))
                        );
                    }
                }
                ChartStyle::Bars => {
                    let slot = plot_w / n as f64;
                    let group = slot * 0.8;
                    let bar = group / count as f64;
                    let zero = y(0.0f64.clamp(y0, y1));
                    for (i, v) in values.iter().enumerate() {
                        let x = xs[i + n - values.len()] - group / 2.0 + bar * k as f64;
                        let top = y(*v).min(zero);
                        let height = (y(*v) - zero).abs();
                        let _ = writeln!(
                            svg,
                            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{colour}\"/>",
                            c(x),
                            c(top),
                            c(bar),
                            c(height)
                        );
                    }
                }
            }
        }

        // Which colour is which, when there is more than one series.
        if count > 1 {
            let mut x = WIDTH - RIGHT;
            for (k, (label, _)) in self.series.iter().enumerate().rev() {
                let colour = COLOURS[k % COLOURS.len()];
                let width = 7.0 * label.chars().count() as f64 + 22.0;
                x -= width;
                let _ = writeln!(
                    svg,
                    "<rect x=\"{}\" y=\"38\" width=\"12\" height=\"4\" fill=\"{colour}\"/>\n<text x=\"{}\" y=\"44\" fill=\"#374151\">{}</text>",
                    c(x),
                    c(x + 16.0),
                    escape(label)
                );
            }
        }
        svg.push_str("</svg>\n");
        svg
    }
}

/// How many digits after the point `x` needs, up to four.
fn places_of(x: f64) -> usize {
    (0..=4)
        .find(|p| {
            let scale = 10f64.powi(*p as i32);
            ((x * scale).round() - x * scale).abs() < 1e-9
        })
        .unwrap_or(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_ticks() {
        assert_eq!(ticks(0.0, 97.0), (0.0, 100.0, 20.0));
        assert_eq!(ticks(99.2, 101.7), (99.0, 102.0, 0.5));
    }

    #[test]
    fn labels() {
        assert_eq!(number(1234567.5, 1), "1,234,567.5");
        assert_eq!(number(-1000.0, 0), "-1,000");
        assert_eq!(number(-0.0, 0), "0");
        assert_eq!(places(0.25), 2);
        assert_eq!(places(20.0), 0);
        assert_eq!(
            moment(86_400_000_000_000 + 3_600_000_000_000),
            "1970-01-02 01:00"
        );
        assert_eq!(escape("a<b & \"c\""), "a&lt;b &amp; &quot;c&quot;");
    }
}
