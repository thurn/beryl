//! The Checks page's charts, drawn on the server as inline SVG.
//!
//! Each helper returns HTML holding one chart that fills its container's width, with an SVG
//! `<title>` on every mark for its hover text. A chart's numbers are also given as a table by
//! [`table`], which the page puts under it. Colours are passed as custom properties such as
//! `--act-compile` (defined in `static/css/8-checks.css`) or as any CSS colour; text takes the
//! page's ink colours, never a series colour.
//!
//! Charts are drawn in a coordinate box of a fixed width that scales with the page. On a narrow
//! screen a chart stops shrinking at a minimum width, so its text stays legible, and scrolls
//! sideways inside its wrapper instead.
// Charts are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use crate::dashboard::components::{esc, esc_text};

/// About how wide one character of 11 or 12 px chart text is, for fitting labels.
const CHAR_W: f64 = 6.6;

/// The rounding at a bar's end away from its baseline.
const END_RADIUS: f64 = 4.0;

/// The gap left between touching segments, showing the surface behind them.
const GAP: f64 = 2.0;

/// A number as a table or chart shows it: thousands separated, no decimal from 10 up, and one
/// decimal below 10 (`1,660`, `459`, `8.3`), and zero as `0`.
pub fn number(value: f64) -> String {
    if !value.is_finite() {
        return "–".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.abs() >= 10.0 {
        let whole = value.round() as i64;
        let digits = whole.unsigned_abs().to_string();
        let mut out = String::new();
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(digit);
        }
        if whole < 0 {
            out.insert(0, '-');
        }
        out
    } else {
        format!("{value:.1}")
    }
}

/// A colour as CSS: a custom property name (`--act-run`) becomes `var(--act-run)`, and anything
/// else is used as it is.
pub fn paint(colour: &str) -> String {
    if colour.starts_with("--") {
        format!("var({colour})")
    } else {
        colour.to_owned()
    }
}

fn fill(colour: &str) -> String {
    format!(" style=\"fill:{}\"", esc(&paint(colour)))
}

fn title(text: &str) -> String {
    format!("<title>{}</title>", esc_text(text))
}

/// `text` cut to `chars` characters, with an ellipsis when it was longer.
fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        return text.to_owned();
    }
    let kept: String = text.chars().take(chars.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// How many characters fit in `width` units.
fn chars_in(width: f64) -> usize {
    (width / CHAR_W).max(1.0) as usize
}

fn label_width(text: &str) -> f64 {
    text.chars().count() as f64 * CHAR_W
}

/// `count` as a coordinate.
fn at(count: usize) -> f64 {
    count as f64
}

/// The chart's wrapper and SVG element: `width` by `height` units, never narrower on screen
/// than `min_width` pixels and never wider than `width`, so that its text and bars keep the
/// sizes they are drawn at instead of growing in a wide card.
fn svg(width: f64, height: f64, min_width: f64, body: &str) -> String {
    format!(
        "<div class=\"c-chart\"><svg viewBox=\"0 0 {width:.0} {height:.0}\" width=\"100%\" \
         style=\"min-width:{min_width:.0}px;max-width:{width:.0}px\">{body}</svg></div>"
    )
}

fn text(x: f64, y: f64, anchor: &str, class: &str, body: &str) -> String {
    format!(
        "<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{anchor}\" class=\"{class}\">{}</text>",
        esc_text(body)
    )
}

/// An axis value centred under `x`, or ending at `x` when centring would run it past `width`.
fn axis_label(x: f64, y: f64, width: f64, label: &str) -> String {
    let anchor = if x + label_width(label) / 2.0 > width {
        "end"
    } else {
        "middle"
    };
    text(x, y, anchor, "c-chart-axis", label)
}

/// A horizontal bar from `x`, rounded at its right end.
fn bar_right(x: f64, y: f64, w: f64, h: f64) -> String {
    let r = END_RADIUS.min(w).min(h / 2.0);
    format!(
        "M{x:.1},{y:.1}h{:.1}a{r:.1},{r:.1} 0 0 1 {r:.1},{r:.1}v{:.1}a{r:.1},{r:.1} 0 0 1 -{r:.1},{r:.1}h-{:.1}z",
        w - r,
        h - 2.0 * r,
        w - r
    )
}

/// A vertical bar standing on `y + h`, rounded at its top.
fn bar_up(x: f64, y: f64, w: f64, h: f64) -> String {
    let r = END_RADIUS.min(h).min(w / 2.0);
    format!(
        "M{x:.1},{:.1}v-{:.1}a{r:.1},{r:.1} 0 0 1 {r:.1},-{r:.1}h{:.1}a{r:.1},{r:.1} 0 0 1 {r:.1},{r:.1}v{:.1}z",
        y + h,
        h - r,
        w - 2.0 * r,
        h - r
    )
}

fn square(x: f64, y: f64, w: f64, h: f64) -> String {
    format!("M{x:.1},{y:.1}h{w:.1}v{h:.1}h-{w:.1}z")
}

fn mark(path: &str, colour: &str, hover: &str) -> String {
    format!("<path d=\"{path}\"{}>{}</path>", fill(colour), title(hover))
}

/// Round axis values from 0 to at least `max`, about four steps of 1, 2, 2.5 or 5 times a power
/// of ten.
fn ticks(max: f64) -> Vec<f64> {
    let max = if max > 0.0 && max.is_finite() {
        max
    } else {
        1.0
    };
    let raw = max / 4.0;
    let power = 10_f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|m| m * power)
        .find(|s| *s >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0 * power);
    let mut found = vec![0.0];
    while found.last().is_some_and(|last| *last < max - 1e-9) {
        found.push(step * at(found.len()));
    }
    found
}

/// One part of a stacked bar or column: its value, its colour and its hover text.
pub type Segment<'a> = (f64, &'a str, String);

/// One span of a lane in [`lanes`]: its start and end in seconds, its colour and its hover text.
pub type Span<'a> = (f64, f64, &'a str, String);

/// Horizontal bars, one per row, with each row's label on the left and its value and `unit`
/// at the bar's end. A row is a label, a value and its hover text.
pub fn bar_list(rows: &[(String, f64, String)], colour: &str, unit: &str) -> String {
    let rows: Vec<(String, f64, String, &str)> = rows
        .iter()
        .map(|(label, value, hover)| (label.clone(), *value, hover.clone(), colour))
        .collect();
    bar_list_coloured(&rows, unit)
}

/// [`bar_list`] with a colour for each row, as the last of its tuple.
pub fn bar_list_coloured(rows: &[(String, f64, String, &str)], unit: &str) -> String {
    const W: f64 = 520.0;
    const LW: f64 = 170.0;
    const ROW: f64 = 26.0;
    const BAR: f64 = 14.0;
    const VALUE_ROOM: f64 = 64.0;
    if rows.is_empty() {
        return String::new();
    }
    let max = rows.iter().map(|row| row.1).fold(0.0, f64::max);
    let max = if max > 0.0 { max } else { 1.0 };
    let body: String = rows
        .iter()
        .enumerate()
        .map(|(i, (label, value, hover, colour))| {
            let y = at(i) * ROW;
            let w = (value / max * (W - LW - VALUE_ROOM)).max(1.0);
            let shown = if unit.is_empty() {
                number(*value)
            } else {
                format!("{} {unit}", number(*value))
            };
            text(
                LW - 10.0,
                y + 17.0,
                "end",
                "c-chart-label",
                &fit(label, chars_in(LW - 14.0)),
            ) + &mark(&bar_right(LW, y + 6.0, w, BAR), colour, hover)
                + &text(LW + w + 6.0, y + 17.0, "start", "c-chart-value", &shown)
        })
        .collect();
    svg(W, at(rows.len()) * ROW, W * 0.7, &body)
}

/// One row of [`stacked_rows`]: its label, a smaller line under the label (empty for none),
/// and its segments in order, each a value, a colour and its hover text.
#[derive(Clone, Debug)]
pub struct StackRow<'a> {
    pub label: String,
    pub sublabel: String,
    pub segments: Vec<Segment<'a>>,
}

/// Rows of stacked horizontal bars on one scale from 0 to `max` (each row's total when `max`
/// is 0), with each row's total at its end and an axis under them whose last value carries
/// `axis_unit`. Labels sit at the left; with sublabels each row is taller to hold both lines.
pub fn stacked_rows(rows: &[StackRow], max: f64, axis_unit: &str) -> String {
    const W: f64 = 520.0;
    const LW: f64 = 140.0;
    const VALUE_ROOM: f64 = 56.0;
    const AXIS: f64 = 22.0;
    if rows.is_empty() {
        return String::new();
    }
    let two_lines = rows.iter().any(|row| !row.sublabel.is_empty());
    let (row_h, bar) = if two_lines {
        (40.0, 18.0)
    } else {
        (26.0, 14.0)
    };
    let totals: Vec<f64> = rows
        .iter()
        .map(|row| row.segments.iter().map(|s| s.0.max(0.0)).sum())
        .collect();
    let max = if max > 0.0 {
        max
    } else {
        totals.iter().copied().fold(0.0, f64::max)
    };
    let axis = ticks(max);
    let top = axis.last().copied().unwrap_or(1.0);
    let scale = |v: f64| v / top * (W - LW - VALUE_ROOM);
    let plot_h = at(rows.len()) * row_h;
    let last = axis.len() - 1;
    let grid: String = axis
        .iter()
        .enumerate()
        .map(|(i, tick)| {
            let x = LW + scale(*tick);
            let label = if i == last && !axis_unit.is_empty() {
                format!("{} {axis_unit}", number(*tick))
            } else {
                number(*tick)
            };
            format!(
                "<line class=\"c-chart-grid\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"0\" y2=\"{plot_h:.1}\"/>"
            ) + &axis_label(x, plot_h + 16.0, W, &label)
        })
        .collect();
    let body: String = rows
        .iter()
        .zip(&totals)
        .enumerate()
        .map(|(i, (row, total))| {
            let y = at(i) * row_h;
            let labels = if two_lines {
                let room = chars_in(LW - 10.0);
                text(
                    0.0,
                    y + 15.0,
                    "start",
                    "c-chart-label",
                    &fit(&row.label, room),
                ) + &text(
                    0.0,
                    y + 29.0,
                    "start",
                    "c-chart-sub",
                    &fit(&row.sublabel, room),
                )
            } else {
                text(
                    LW - 10.0,
                    y + 17.0,
                    "end",
                    "c-chart-label",
                    &fit(&row.label, chars_in(LW - 14.0)),
                )
            };
            let bar_y = y + (row_h - bar) / 2.0;
            let shown: Vec<_> = row.segments.iter().filter(|s| s.0 > 0.0).collect();
            let mut x = LW;
            let mut marks = String::new();
            for (j, (value, colour, hover)) in shown.iter().enumerate() {
                let end = j + 1 == shown.len();
                let w = (scale(*value) - if end { 0.0 } else { GAP }).max(1.0);
                let path = if end {
                    bar_right(x, bar_y, w, bar)
                } else {
                    square(x, bar_y, w, bar)
                };
                marks += &mark(&path, colour, hover);
                x += if end { w } else { w + GAP };
            }
            labels
                + &marks
                + &text(
                    x + 6.0,
                    bar_y + bar / 2.0 + 4.0,
                    "start",
                    "c-chart-value",
                    &number(*total),
                )
        })
        .collect();
    svg(W, plot_h + AXIS, W * 0.7, &(grid + &body))
}

/// One whole split into its parts, each a label, a value and a colour: a bar 28 px tall with
/// each part's label and share inside it where the part is wide enough (`tall`), or 8 px thin
/// without labels. The bar fills its container at any width, with its labels as HTML over it.
pub fn segmented(parts: &[(String, f64, &str)], tall: bool) -> String {
    let total: f64 = parts.iter().map(|p| p.1.max(0.0)).sum();
    if total <= 0.0 {
        return String::new();
    }
    let mut x = 0.0;
    let mut marks = String::new();
    let mut labels = String::new();
    for (label, value, colour) in parts.iter().filter(|p| p.1 > 0.0) {
        let share = 100.0 * value / total;
        marks += &format!(
            "<rect x=\"{x:.3}\" y=\"0\" width=\"{share:.3}\" height=\"1\" \
             vector-effect=\"non-scaling-stroke\"{}>{}</rect>",
            fill(colour),
            title(&format!("{label}\n{} · {share:.0}%", number(*value)))
        );
        // A label shows only where its part is wide enough to hold a few words.
        if tall && share >= 12.0 {
            labels += &format!(
                "<span style=\"left:{x:.3}%;width:{share:.3}%\">{} · {share:.0}%</span>",
                esc_text(label)
            );
        }
        x += share;
    }
    let (class, labels) = if tall {
        (
            "c-chart-seg c-chart-seg-tall",
            format!("<div class=\"c-chart-seg-labels\" aria-hidden=\"true\">{labels}</div>"),
        )
    } else {
        ("c-chart-seg c-chart-seg-thin", String::new())
    };
    format!(
        "<div class=\"{class}\"><svg viewBox=\"0 0 100 1\" preserveAspectRatio=\"none\">{marks}</svg>{labels}</div>"
    )
}

/// Stacked columns, one per day, on one scale from 0 to `max` (the largest day's total when
/// `max` is 0). A day is its label and its segments from the bottom up, each a value, a colour
/// and its hover text. With many days only every few are labelled.
pub fn columns(days: &[(String, Vec<Segment>)], max: f64) -> String {
    const W: f64 = 460.0;
    const H: f64 = 170.0;
    const PL: f64 = 32.0;
    const PB: f64 = 20.0;
    const PT: f64 = 6.0;
    if days.is_empty() {
        return String::new();
    }
    let max = if max > 0.0 {
        max
    } else {
        days.iter()
            .map(|(_, segments)| segments.iter().map(|s| s.0.max(0.0)).sum::<f64>())
            .fold(0.0, f64::max)
    };
    let axis = ticks(max);
    let top = axis.last().copied().unwrap_or(1.0);
    let height = |v: f64| v / top * (H - PB - PT);
    let grid: String = axis
        .iter()
        .map(|tick| {
            let y = H - PB - height(*tick);
            format!(
                "<line class=\"c-chart-grid\" x1=\"{PL}\" x2=\"{W}\" y1=\"{y:.1}\" y2=\"{y:.1}\"/>"
            ) + &text(PL - 6.0, y + 4.0, "end", "c-chart-axis", &number(*tick))
        })
        .collect();
    let step = (W - PL) / at(days.len());
    let width = (step * 0.7).min(22.0);
    let every = days.len().div_ceil(10);
    let body: String = days
        .iter()
        .enumerate()
        .map(|(i, (day, segments))| {
            let x = PL + at(i) * step + (step - width) / 2.0;
            let shown: Vec<_> = segments.iter().filter(|s| s.0 > 0.0).collect();
            let mut y = H - PB;
            let mut marks = String::new();
            for (j, (value, colour, hover)) in shown.iter().enumerate() {
                let h = height(*value);
                y -= h;
                // Every segment above the first leaves a gap under it.
                let h = if j > 0 { (h - GAP).max(1.0) } else { h };
                let path = if j + 1 == shown.len() {
                    bar_up(x, y, width, h)
                } else {
                    square(x, y, width, h)
                };
                marks += &mark(&path, colour, hover);
            }
            let label = if i % every == 0 {
                text(x + width / 2.0, H - 4.0, "middle", "c-chart-axis", day)
            } else {
                String::new()
            };
            marks + &label
        })
        .collect();
    svg(W, H, W * 0.7, &(grid + &body))
}

/// One point of [`scatter_log`]: its label, its x and y values, the count its area grows with
/// (checks in a family) and its hover text.
#[derive(Clone, Debug)]
pub struct Point {
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub count: f64,
    pub title: String,
}

/// Points on a log x axis and a log y axis, with a separate row at the bottom for y = 0. A
/// point's area grows with the log of its count, and each is labelled, labels moved apart where
/// they would collide. The zero row is shaded red to the right of the median x: points there
/// cost more than most and caught nothing, and are drawn red.
pub fn scatter_log(points: &[Point], x_label: &str, y_label: &str) -> String {
    const W: f64 = 760.0;
    const H: f64 = 380.0;
    const PL: f64 = 56.0;
    const PR: f64 = 20.0;
    const PT: f64 = 30.0;
    const PB: f64 = 40.0;
    /// The space between the zero row and the y = 1 line.
    const ZERO_GAP: f64 = 28.0;
    let shown: Vec<&Point> = points
        .iter()
        .filter(|p| p.x > 0.0 && p.x.is_finite())
        .collect();
    if shown.is_empty() {
        return String::new();
    }
    let (low_x, high_x) = shown.iter().fold((f64::INFINITY, 0.0_f64), |(lo, hi), p| {
        (lo.min(p.x), hi.max(p.x))
    });
    let low = 10_f64.powf(low_x.log10().floor());
    let high = 10_f64.powf(high_x.log10().ceil()).max(low * 10.0);
    let top = 10_f64
        .powf(shown.iter().map(|p| p.y).fold(1.0, f64::max).log10().ceil())
        .max(10.0);
    let xs = |v: f64| PL + (v.log10() - low.log10()) / (high.log10() - low.log10()) * (W - PL - PR);
    let zero_y = H - PB;
    let ys = |v: f64| {
        if v <= 0.0 {
            zero_y
        } else {
            zero_y - ZERO_GAP - v.max(1.0).log10() / top.log10() * (zero_y - PT - ZERO_GAP)
        }
    };
    let mut grid = log_grid((low, high), top, (&xs, &ys), (PL, W - PR, PT, zero_y));
    grid += &text(0.0, 12.0, "start", "c-chart-axis", y_label);
    grid += &text(W - PR, H - 4.0, "end", "c-chart-axis", x_label);
    let median = {
        let mut xs: Vec<f64> = shown.iter().map(|p| p.x).collect();
        xs.sort_by(f64::total_cmp);
        let mid = xs.len() / 2;
        if xs.len().is_multiple_of(2) {
            f64::midpoint(xs[mid - 1], xs[mid])
        } else {
            xs[mid]
        }
    };
    let band = format!(
        "<rect class=\"c-chart-band\" x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"24\" rx=\"6\"/>",
        xs(median),
        zero_y - 12.0,
        (W - PR - xs(median)).max(0.0)
    );
    let placed: Vec<(f64, f64, f64)> = shown
        .iter()
        .map(|p| {
            let r = 4.0 + (p.count.max(0.0) + 1.0).log10().sqrt() * 2.2;
            (xs(p.x), ys(p.y), r)
        })
        .collect();
    let mut taken: Vec<[f64; 4]> = placed
        .iter()
        .map(|(x, y, r)| [x - r, y - r, x + r, y + r])
        .collect();
    let mut marks = String::new();
    let mut labels = String::new();
    for (p, (x, y, r)) in shown.iter().zip(&placed) {
        let colour = if p.y <= 0.0 && p.x > median {
            "--tone-red"
        } else {
            "--act-run"
        };
        marks += &format!(
            "<circle class=\"c-chart-halo\" cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{:.1}\"/>\
             <circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{r:.1}\" fill-opacity=\"0.85\"{}>{}</circle>",
            r + 2.0,
            fill(colour),
            title(&p.title)
        );
        let (lx, ly, anchor) = label_place(&p.label, (*x, *y, *r), &taken, (W, zero_y + 6.0));
        let width = label_width(&p.label);
        let left = if anchor == "end" { lx - width } else { lx };
        taken.push([left, ly - 10.0, left + width, ly + 2.0]);
        labels += &text(lx, ly, anchor, "c-chart-label c-chart-mono", &p.label);
    }
    svg(W, H, W * 0.7, &(grid + &band + &marks + &labels))
}

/// The grid of [`scatter_log`]: vertical lines at 1, 2 and 5 times each power of ten from `low`
/// to `high`, horizontal lines at each power of ten up to `top`, and the zero row, with their
/// values. `xs` and `ys` place a value; the plot spans `left` to `right` and `top_y` to `zero_y`.
fn log_grid(
    (low, high): (f64, f64),
    top: f64,
    (xs, ys): (&dyn Fn(f64) -> f64, &dyn Fn(f64) -> f64),
    (left, right, top_y, zero_y): (f64, f64, f64, f64),
) -> String {
    let mut grid = String::new();
    let mut decade = low;
    while decade < high * 1.000_001 {
        for tick in [1.0, 2.0, 5.0].map(|m| m * decade) {
            if tick < low * 0.999_999 || tick > high * 1.000_001 {
                continue;
            }
            let x = xs(tick);
            grid += &format!(
                "<line class=\"c-chart-grid\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"{top_y}\" y2=\"{zero_y}\"/>"
            );
            grid += &text(x, zero_y + 16.0, "middle", "c-chart-axis", &number(tick));
        }
        decade *= 10.0;
    }
    let mut row = 1.0;
    while row <= top * 1.000_001 {
        grid += &horizontal(left, right, ys(row));
        grid += &text(
            left - 8.0,
            ys(row) + 4.0,
            "end",
            "c-chart-axis",
            &number(row),
        );
        row *= 10.0;
    }
    grid += &horizontal(left, right, zero_y);
    grid + &text(left - 8.0, zero_y + 4.0, "end", "c-chart-axis", "0")
}

fn horizontal(x1: f64, x2: f64, y: f64) -> String {
    format!("<line class=\"c-chart-grid\" x1=\"{x1}\" x2=\"{x2}\" y1=\"{y:.1}\" y2=\"{y:.1}\"/>")
}

/// Where a point's label goes: the first of beside it on the right, on the left, then a line
/// further up or down on either side, whose box overlaps nothing already `taken` and stays
/// inside the chart: between 0 and `width` across, and above `floor`, where the x axis's
/// values are. Returns the text's anchor point and anchor.
fn label_place(
    label: &str,
    (x, y, r): (f64, f64, f64),
    taken: &[[f64; 4]],
    (width, floor): (f64, f64),
) -> (f64, f64, &'static str) {
    let w = label_width(label);
    let mut candidates = Vec::new();
    for shift in [0.0, -14.0, 14.0, -28.0, 28.0, -42.0, 42.0] {
        candidates.push((x + r + 5.0, y + 4.0 + shift, "start"));
        candidates.push((x - r - 5.0, y + 4.0 + shift, "end"));
    }
    let clear = |(lx, ly, anchor): &(f64, f64, &str)| {
        let left = if *anchor == "end" { lx - w } else { *lx };
        let bounds = [left, ly - 10.0, left + w, ly + 2.0];
        left >= 0.0
            && left + w <= width
            && ly + 2.0 <= floor
            && !taken.iter().any(|box_| {
                bounds[0] < box_[2]
                    && box_[0] < bounds[2]
                    && bounds[1] < box_[3]
                    && box_[1] < bounds[3]
            })
    };
    candidates
        .iter()
        .find(|candidate| clear(candidate))
        .or_else(|| {
            candidates.iter().find(|(lx, _, anchor)| {
                let left = if *anchor == "end" { lx - w } else { *lx };
                left >= 0.0 && left + w <= width
            })
        })
        .copied()
        .unwrap_or(candidates[0])
}

/// One dot per day in `days` that has an event, its size growing with the event's count, over
/// a small tick for every day. An event is a day from `days` and a count.
pub fn dot_strip(days: &[String], events: &[(String, u32)]) -> String {
    const W: f64 = 300.0;
    const H: f64 = 18.0;
    if days.is_empty() {
        return String::new();
    }
    let cell = W / at(days.len());
    let body: String = days
        .iter()
        .enumerate()
        .map(|(i, day)| {
            let x = at(i) * cell + cell / 2.0;
            let tick = format!(
                "<line class=\"c-chart-tick\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"8\" y2=\"10\"/>"
            );
            let count: u32 = events
                .iter()
                .filter(|(when, _)| when == day)
                .map(|(_, count)| count)
                .sum();
            if count == 0 {
                return tick;
            }
            let r = (3.0 + 0.9 * f64::from(count)).min(8.0);
            tick + &format!(
                "<circle cx=\"{x:.1}\" cy=\"9\" r=\"{r:.1}\"{}>{}</circle>",
                fill("--tone-amber"),
                title(&format!("{day}: {count}"))
            )
        })
        .collect();
    format!("<svg class=\"c-chart-strip\" viewBox=\"0 0 {W} {H}\" width=\"100%\">{body}</svg>")
}

/// A small line through `values` ending in a dot, or a lone dot for a single value.
pub fn spark(values: &[f64]) -> String {
    const W: f64 = 110.0;
    const H: f64 = 22.0;
    const PAD: f64 = 3.0;
    let Some(last) = values.last() else {
        return String::new();
    };
    let (low, high) = values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    let span = if high > low { high - low } else { 1.0 };
    let y = |v: f64| {
        if high > low {
            H - PAD - (v - low) / span * (H - 2.0 * PAD)
        } else {
            H / 2.0
        }
    };
    let right = W - PAD;
    let line = if values.len() > 1 {
        let points: Vec<String> = values
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{:.1},{:.1}", at(i) / at(values.len() - 1) * right, y(*v)))
            .collect();
        format!(
            "<polyline class=\"c-chart-spark-line\" points=\"{}\"/>",
            points.join(" ")
        )
    } else {
        String::new()
    };
    format!(
        "<svg class=\"c-chart-spark\" viewBox=\"0 0 {W} {H}\" width=\"100%\">{}{line}\
         <circle class=\"c-chart-spark-dot\" cx=\"{right:.1}\" cy=\"{:.1}\" r=\"3\"/></svg>",
        title(&format!(
            "{} {}, the last {}",
            values.len(),
            if values.len() == 1 { "value" } else { "values" },
            number(*last)
        )),
        y(*last)
    )
}

/// One row per lane over a shared time axis from 0 to `max_s` seconds, shown in minutes. A lane
/// is its label and its spans, each a start and end in seconds, a colour and its hover text.
/// `marker`, at a time in seconds, is a vertical line across every lane labelled above them.
pub fn lanes(lanes: &[(String, Vec<Span>)], max_s: f64, marker: Option<(f64, String)>) -> String {
    const W: f64 = 520.0;
    const LW: f64 = 118.0;
    const ROW: f64 = 24.0;
    const PT: f64 = 22.0;
    const AXIS: f64 = 22.0;
    if lanes.is_empty() {
        return String::new();
    }
    let max_s = if max_s > 0.0 {
        max_s
    } else {
        lanes
            .iter()
            .flat_map(|(_, spans)| spans.iter().map(|s| s.1))
            .fold(0.0, f64::max)
    };
    let axis = ticks(max_s / 60.0);
    let top = axis.last().copied().unwrap_or(1.0);
    let xs = |seconds: f64| LW + seconds / 60.0 / top * (W - LW - 10.0);
    let bottom = PT + at(lanes.len()) * ROW;
    let last = axis.len() - 1;
    let grid: String = axis
        .iter()
        .enumerate()
        .map(|(i, minutes)| {
            let x = xs(minutes * 60.0);
            let label = if i == last {
                format!("{} min", number(*minutes))
            } else {
                number(*minutes)
            };
            format!(
                "<line class=\"c-chart-grid\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"{PT}\" y2=\"{bottom:.1}\"/>"
            ) + &axis_label(x, bottom + 16.0, W, &label)
        })
        .collect();
    let rows: String = lanes
        .iter()
        .enumerate()
        .map(|(i, (label, spans))| {
            let y = PT + at(i) * ROW;
            let marks: String = spans
                .iter()
                .map(|(start, end, colour, hover)| {
                    let x = xs(*start) + GAP / 2.0;
                    let w = (xs(*end) - xs(*start) - GAP).max(1.0);
                    format!(
                        "<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{w:.1}\" height=\"14\" rx=\"3\"{}>{}</rect>",
                        y + 5.0,
                        fill(colour),
                        title(hover)
                    )
                })
                .collect();
            text(
                LW - 10.0,
                y + 16.0,
                "end",
                "c-chart-label",
                &fit(label, chars_in(LW - 14.0)),
            ) + &marks
        })
        .collect();
    let marker = marker.map_or_else(String::new, |(at_s, label)| {
        let x = xs(at_s);
        let (lx, anchor) = if x + 6.0 + label_width(&label) > W {
            (x - 6.0, "end")
        } else {
            (x + 6.0, "start")
        };
        format!(
            "<line class=\"c-chart-marker\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"{:.1}\" y2=\"{bottom:.1}\"/>",
            PT - 18.0
        ) + &text(lx, PT - 8.0, anchor, "c-chart-label c-chart-strong", &label)
    });
    svg(W, bottom + AXIS, W * 0.7, &(grid + &rows + &marker))
}
