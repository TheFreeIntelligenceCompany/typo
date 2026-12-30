//! Drawing for `/panel`: turns plain data into one screen and the areas that can be
//! clicked. Nothing here reads state or touches the terminal.
//!
//! Sections hand over plain text with a [`Tone`]. Control characters are removed and
//! colour is added here only, so a file name or tool output can never style the screen.

use crate::terminal::Key;
use crate::width::visible_width;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tone {
    #[default]
    Plain,
    Dim,
    Good,
    Warn,
    Bad,
    Head,
}

impl Tone {
    pub(crate) fn paint(self, text: &str) -> String {
        match self {
            Self::Plain => text.to_owned(),
            Self::Dim => crate::canvas::muted(text),
            Self::Good => crate::canvas::success(text),
            Self::Warn => crate::canvas::warning(text),
            Self::Bad => crate::canvas::error(text),
            Self::Head => crate::canvas::bold_accent(text),
        }
    }
}

/// A hairline: what is left in the line's own colour, plain while healthy, and the rest faint,
/// so that a full and an empty one never look alike.
fn paint_meter(tone: Tone, meter: &str) -> String {
    let (left, rest) = meter.split_at(meter.find('─').unwrap_or(meter.len()));
    let tone = if tone == Tone::Dim { Tone::Plain } else { tone };
    let left = if left.is_empty() { String::new() } else { tone.paint(left) };
    if rest.is_empty() { left } else { format!("{left}{}", crate::canvas::dim(rest)) }
}

/// One line of a detail pane; it is wrapped to the pane.
pub(crate) type Line = (Tone, String);

pub(crate) fn plain(text: impl Into<String>) -> Line {
    (Tone::Plain, text.into())
}

pub(crate) fn head(text: impl Into<String>) -> Line {
    (Tone::Head, text.into())
}

pub(crate) fn dim(text: impl Into<String>) -> Line {
    (Tone::Dim, text.into())
}

/// One row of a section's list. `id` is what a selection holds on to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Item {
    pub id: String,
    pub group: std::borrow::Cow<'static, str>,
    pub mark: (Tone, &'static str),
    pub title: String,
    pub note: (Tone, String),
    pub actions: Vec<super::Action>,
    /// The note is a value at the right, after a hairline of this much left (0 to 100).
    /// Below 0: the value at the right, without a hairline.
    pub meter: Option<f64>,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    Section(super::Section),
    Row(usize),
    Agent(crate::interactive::tasks::Click),
    Key(Key),
}

#[derive(Clone)]
pub(crate) struct Hit {
    pub y: usize,
    pub x: Range<usize>,
    pub target: Target,
}

/// What a section puts between the header and the hints. Columns start at 0.
#[derive(Default)]
pub(crate) struct Body {
    pub rows: Vec<String>,
    pub hits: Vec<Hit>,
    pub keys: Vec<(String, u8)>,
    pub max_scroll: usize,
    /// How many lines of the detail a page is, wherever the detail is drawn.
    pub page: usize,
}

pub(crate) struct List<'a> {
    pub items: &'a [Item],
    pub selected: usize,
    pub detail: &'a [Line],
    /// Only the detail, over the whole width.
    pub full: bool,
    pub scroll: usize,
    /// Said instead of a list when there is nothing to list.
    pub empty: &'a [Line],
}

/// Two panes from this width, stacked below it.
const WIDE: usize = 100;

fn clean(text: &str) -> String {
    crate::interactive::strip_ansi_and_controls(text, false)
}

fn fit(text: &str, width: usize) -> String {
    let text = crate::session_picker::clipped_ellipsis(text, width);
    let pad = width.saturating_sub(visible_width(&text));
    format!("{text}{}", " ".repeat(pad))
}

fn fit_styled(text: &str, width: usize) -> String {
    if visible_width(text) > width {
        return crate::footer::truncate(text, width, "…");
    }
    format!("{text}{}", " ".repeat(width - visible_width(text)))
}

pub(crate) fn wrap(lines: &[Line], width: usize) -> Vec<String> {
    lines
        .iter()
        .flat_map(|(tone, text)| {
            let text = crate::interactive::strip_ansi_and_controls(&text.replace('\t', "    "), false);
            if text.trim().is_empty() {
                return vec![String::new()];
            }
            if text.chars().all(|c| matches!(c, '━' | '─')) && visible_width(&text) <= width {
                return vec![paint_meter(*tone, &text)];
            }
            // Code keeps its spacing when it fits.
            if visible_width(&text) <= width {
                return vec![tone.paint(&text)];
            }
            let indent = " ".repeat((text.len() - text.trim_start().len()).min(width / 3));
            crate::session_picker::wrap_with_hang(text.trim_start(), &indent, &indent, width.max(8))
                .iter()
                .map(|l| tone.paint(l))
                .collect()
        })
        .collect()
}

/// `text` in `width` columns, cut in the middle: its start and its end both stay.
pub(crate) fn middle(text: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    if visible_width(text) <= width {
        return text.to_owned();
    }
    if width < 2 {
        return "…".repeat(width);
    }
    let room = width - 1;
    let (head_w, tail_w) = (room / 2, room - room / 2);
    let mut head = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > head_w {
            break;
        }
        used += w;
        head.push(c);
    }
    let mut tail: Vec<char> = Vec::new();
    used = 0;
    for c in text.chars().rev() {
        let w = c.width().unwrap_or(0);
        if used + w > tail_w {
            break;
        }
        used += w;
        tail.push(c);
    }
    format!("{head}…{}", tail.into_iter().rev().collect::<String>())
}

/// A name that does not fit: an email loses the end of its domain first, then the middle goes, so that
/// two accounts still differ where they differ. The right side of the page shows it whole.
pub(crate) fn shortened(name: &str, width: usize) -> String {
    if visible_width(name) <= width {
        return name.to_owned();
    }
    let name = match name.rsplit_once('@') {
        // Enough of the domain to tell `me@work.com` from `me@home.com`.
        Some((local, _)) if visible_width(local) + 5 <= width => return crate::session_picker::clipped_ellipsis(name, width),
        Some((local, _)) => format!("{local}@…"),
        None => name.to_owned(),
    };
    middle(&name, width)
}

/// The least a name keeps before a value beside it is cut.
const MIN_TITLE: usize = 10;

fn item_row(item: &Item, selected: bool, width: usize, title_col: usize, notes: usize) -> String {
    let note = clean(&item.note.1);
    if let Some(left) = item.meter {
        // Without a hairline the value may use the rest of the row.
        let notes = if left < 0.0 { width.saturating_sub(5 + title_col + 1).max(notes) } else { notes };
        let title = fit(&shortened(&clean(&item.title), title_col), title_col);
        let value = crate::session_picker::clipped_ellipsis(&note, notes);
        let value = format!("{}{value}", " ".repeat(notes.saturating_sub(visible_width(&value))));
        let room = width.saturating_sub(5 + title_col + 2 + notes);
        // The hairline only where it can be read; the value always.
        let meter = if room >= 4 && left >= 0.0 { crate::balance::meter(left, room.min(24)) } else { String::new() };
        let gap = " ".repeat(width.saturating_sub(5 + title_col + 1 + visible_width(&meter) + notes).max(1));
        let mark = if item.mark.1.is_empty() { " " } else { item.mark.1 };
        return if selected {
            // The figures keep their colours: a used up limit is as red here as elsewhere.
            let tone = if item.note.0 == Tone::Dim { Tone::Plain } else { item.note.0 };
            let name = crate::canvas::bold_accent(&format!("→ {mark} {title} "));
            crate::canvas::selected_bg_row(&fit_styled(&format!("{name}{}{gap}{}", paint_meter(tone, &meter), tone.paint(&value)), width))
        } else {
            let tone = item.note.0;
            fit_styled(&format!("  {} {title} {}{gap}{}", item.mark.0.paint(mark), paint_meter(tone, &meter), tone.paint(&value)), width)
        };
    }
    // Without a note the title may use the whole row.
    let title_w = if note.is_empty() { width.saturating_sub(5) } else { title_col };
    let title = fit(&shortened(&clean(&item.title), title_w), title_w);
    let note = crate::session_picker::clipped_ellipsis(&note, width.saturating_sub(5 + title_w));
    let mark = if item.mark.1.is_empty() { " " } else { item.mark.1 };
    if selected {
        crate::canvas::selected_row(&fit(&format!("→ {mark} {title} {note}"), width))
    } else {
        fit_styled(&format!("  {} {title} {}", item.mark.0.paint(mark), item.note.0.paint(&note)), width)
    }
}

#[cfg(test)]
mod empty_page_tests {
    #[test]
    fn a_page_with_no_list_scrolls_in_a_small_window() {
        let empty: Vec<super::Line> = (0..9).map(|i| (super::Tone::Dim, format!("line {i}"))).collect();
        let list = super::List { items: &[], selected: 0, detail: &[], full: false, scroll: 100, empty: &empty };
        let body = super::body(&list, 40, 4);
        assert!(body.max_scroll > 0);
        assert!(body.rows.iter().any(|row| row.contains("line 8")), "{:?}", body.rows);
    }
}

#[cfg(test)]
mod meter_tests {
    use super::*;

    fn items() -> Vec<Item> {
        let item = |id: &str, group: &'static str, meter| Item {
            id: id.into(), group: group.into(), title: format!("Row {id}"), note: (Tone::Dim, "76%".into()), meter, ..Item::default()
        };
        vec![item("a", "One", Some(76.0)), item("b", "One", Some(-1.0)), item("c", "", None)]
    }

    #[test]
    fn a_page_is_the_detail_as_drawn_in_every_layout() {
        let items = items();
        let detail: Vec<Line> = (0..80).map(|i| plain(format!("line {i}"))).collect();
        let list = |full| List { items: &items, selected: 0, detail: &detail, full, scroll: 0, empty: &[] };
        // Side by side and over the whole width the detail has the whole height.
        assert_eq!(body(&list(false), 118, 29).page, 26);
        assert_eq!(body(&list(true), 78, 18).page, 15);
        // Stacked, it has what the list leaves: a page is that, not the whole body.
        let stacked = body(&list(false), 78, 18);
        let rule = |row: &String| {
            let text = crate::interactive::strip_ansi_and_controls(row, false);
            !text.is_empty() && text.chars().all(|c| c == '─')
        };
        let shown = stacked.rows.iter().skip_while(|r| !rule(r)).count() - 1;
        assert_eq!(stacked.page, shown - 3);
        assert!(stacked.page < 15);
    }

    #[test]
    fn a_sentence_too_long_for_the_title_row_wraps_below_it() {
        let items = items();
        let search = Search { text: "", typing: false, found: 2 };
        let said = "Codex is nearly used up. It lasts until about 14:38 tomorrow.";
        let list = List { items: &items, selected: 0, detail: &[], full: false, scroll: 0, empty: &[] };
        let (rows, _) = titled("Providers", Some(said), body(&list, 60, 14), None, &search, 60, 20);
        let text: Vec<String> = rows.iter().map(|r| crate::interactive::strip_ansi_and_controls(r, false)).collect();
        let all = text.join(" ");
        assert!(!all.contains('…'), "{text:#?}");
        assert!(all.split_whitespace().collect::<Vec<_>>().join(" ").contains(said), "{text:#?}");
        assert_eq!(text[0].trim(), "Providers");
        assert_eq!(text.len(), 20);
        // A short one stays beside the title.
        let (rows, _) = titled("Providers", Some("Plenty left."), body(&list, 60, 14), None, &search, 60, 20);
        assert!(crate::interactive::strip_ansi_and_controls(&rows[0], false).contains("Providers   Plenty left."));
    }

    #[test]
    fn nothing_breaks_at_one_or_two_columns() {
        let items = items();
        let detail = [plain("Balance"), plain("━━━━")];
        for width in 0..4 {
            for height in 0..5 {
                for full in [false, true] {
                    let list = List { items: &items, selected: 1, detail: &detail, full, scroll: 3, empty: &[] };
                    let _ = body(&list, width, height);
                    let search = Search { text: "x", typing: true, found: 1 };
                    let _ = titled("Providers", Some("Plenty left."), body(&list, width, height), None, &search, width, height);
                }
                let _ = item_row(&items[0], true, width, 4, 4);
            }
        }
    }

    #[test]
    fn a_long_name_gives_way_and_every_value_stays_whole() {
        let item = |title: &str, note: &str, meter| Item { id: title.into(), group: "Subscriptions".into(), title: title.into(), note: (Tone::Dim, note.into()), meter, ..Item::default() };
        let items = vec![
            item("Claude · someone.with.a.long.name@example-company.com", "88%", Some(88.0)),
            item("Claude · someone.with.a.long.other@example-company.com", "not read yet", Some(-1.0)),
            item("OpenRouter", "$47.12", Some(-1.0)),
            item("Anthropic", "key from your environment", None),
        ];
        // The list's share of a page 80, 100 and 120 columns wide, and the whole of each.
        for width in [44, 55, 66, 80, 100, 120] {
            let list = List { items: &items, selected: 9, detail: &[], full: true, scroll: 0, empty: &[] };
            let rows: Vec<String> = list_rows(&list, width, 20).into_iter().map(|(r, _)| crate::interactive::strip_ansi_and_controls(&r, false)).collect();
            let all = rows.join("\n");
            for value in ["88%", "not read yet", "$47.12", "key from your environment", "OpenRouter", "Anthropic"] {
                assert!(all.contains(value), "{width}: {value} cut in\n{all}");
            }
            // The names are shortened in the middle: the two accounts are still told apart.
            let names: Vec<&String> = rows.iter().filter(|r| r.contains("Claude")).collect();
            assert_eq!(names.len(), 2);
            let name = |row: &str| row.trim_start().split(['━', '─']).next().unwrap_or_default().split("  ").next().unwrap_or_default().trim().to_owned();
            assert_ne!(name(names[0]), name(names[1]), "{width}: {names:?}");
            assert!(rows.iter().all(|r| visible_width(r) <= width), "{width}: {rows:#?}");
        }
        // The page's right side has the whole name.
        let list = List { items: &items, selected: 0, detail: &[], full: false, scroll: 0, empty: &[] };
        let page: String = body(&list, 118, 20).rows.iter().map(|r| crate::interactive::strip_ansi_and_controls(r, false)).collect::<Vec<_>>().join(" ");
        assert!(page.split_whitespace().collect::<String>().contains("someone.with.a.long.name@example-company.com"), "{page}");
        assert_eq!(middle("someone@example.com", 12), "someo…le.com");
        assert_eq!(middle("short", 12), "short");
        assert_eq!(shortened("Codex · me@example.com", 14), "Codex · me@…");
        // The same name at two companies.
        assert_ne!(shortened("Codex · me@work.com", 16), shortened("Codex · me@home.com", 16));
    }

    fn row(left: f64, width: usize) -> String {
        let item = Item { title: "Codex".into(), note: (Tone::Dim, "76%".into()), meter: Some(left), ..Item::default() };
        crate::interactive::strip_ansi_and_controls(&item_row(&item, false, width, 8, 4), false)
    }

    #[test]
    fn an_empty_hairline_never_looks_like_a_full_one() {
        let faint = crate::canvas::dim("────");
        assert_eq!(paint_meter(Tone::Bad, "────"), faint);
        assert_eq!(paint_meter(Tone::Dim, "━━━━"), "━━━━");
        assert_eq!(paint_meter(Tone::Warn, "━───"), format!("{}{}", Tone::Warn.paint("━"), crate::canvas::dim("───")));
    }

    #[test]
    fn a_value_row_keeps_its_value_at_the_right_at_every_width() {
        for width in [20, 24, 34, 46, 70] {
            let text = row(76.0, width);
            assert_eq!(visible_width(&text), width, "{text:?}");
            assert!(text.trim_end().ends_with("76%"), "{text:?}");
        }
        // Too narrow for a hairline: the value alone.
        assert!(!row(76.0, 20).contains('━'));
        assert_eq!(row(76.0, 46).matches(['━', '─']).count(), 24);
        assert!(!row(-1.0, 46).contains(['━', '─']));
        // A value alone is not cut while the row has room for it.
        let item = Item { title: "OpenRouter".into(), note: (Tone::Dim, "not available".into()), meter: Some(-1.0), ..Item::default() };
        let text = crate::interactive::strip_ansi_and_controls(&item_row(&item, false, 38, 12, 12), false);
        assert!(text.ends_with("not available"), "{text:?}");
    }
}

/// The list with its group headings, cut to `height` around the selection.
fn list_rows(list: &List, width: usize, height: usize) -> Vec<(String, Option<usize>)> {
    let mut rows: Vec<(String, Option<usize>)> = Vec::new();
    // What is left is the point of the page: every value keeps its whole text, and the names
    // give way, down to `MIN_TITLE` columns. Values beside a hairline share one column.
    let widest = |keep: fn(&Item) -> bool, of: fn(&Item) -> &str| list.items.iter().filter(|i| !i.note.1.is_empty() && keep(i)).map(|i| visible_width(&clean(of(i)))).max().unwrap_or(0);
    let longest_note = widest(|_| true, |i| &i.note.1).min(width.saturating_sub(5 + 1 + MIN_TITLE));
    let notes = widest(|i| i.meter.is_some_and(|m| m >= 0.0), |i| &i.note.1).min(longest_note);
    let title_col = widest(|_| true, |i| &i.title).min(width.saturating_sub(5 + 1 + longest_note)).max(4);
    let mut group = "";
    for (i, item) in list.items.iter().enumerate() {
        if item.group != group {
            group = &item.group;
            if !rows.is_empty() {
                rows.push((String::new(), None));
            }
            // A group without a name is only set apart.
            if group.trim().is_empty() {
                rows.push((item_row(item, i == list.selected, width, title_col, notes), Some(i)));
                continue;
            }
            let n = list.items[i..].iter().take_while(|next| next.group == item.group).count();
            let size = if n > 1 { Tone::Dim.paint(&format!("  {n}")) } else { String::new() };
            rows.push((format!("{}{size}", Tone::Head.paint(group)), None));
        }
        rows.push((item_row(item, i == list.selected, width, title_col, notes), Some(i)));
    }
    if rows.len() <= height || height < 2 {
        rows.truncate(height);
        return rows;
    }
    let at = rows.iter().position(|(_, i)| *i == Some(list.selected)).unwrap_or(0);
    let room = height - 1;
    let start = at.saturating_sub(room / 2).min(rows.len() - room);
    let hidden = rows.iter().enumerate().filter(|(y, (_, i))| i.is_some() && !(start..start + room).contains(y)).count();
    let mut shown: Vec<_> = rows.drain(start..start + room).collect();
    shown.push((Tone::Dim.paint(&format!("    {hidden} more (↑↓)")), None));
    shown
}

/// Lines cut to `height`, saying how much is left. Returns how far they scroll.
fn scrolled(lines: Vec<String>, scroll: usize, height: usize) -> (Vec<String>, usize) {
    if lines.len() <= height || height < 2 {
        return (lines.into_iter().take(height).collect(), 0);
    }
    let room = height - 1;
    let max = lines.len() - room;
    let top = scroll.min(max);
    let mut shown: Vec<String> = lines.into_iter().skip(top).take(room).collect();
    shown.push(Tone::Dim.paint(&if top < max { format!("↓ {} more · PgDn", max - top) } else { "End · PgUp".to_owned() }));
    (shown, max)
}

pub(crate) fn body(list: &List, width: usize, height: usize) -> Body {
    let mut body = Body::default();
    let Some(item) = list.items.get(list.selected) else {
        (body.rows, body.max_scroll) = scrolled(wrap(list.empty, width), list.scroll, height);
        body.page = height.saturating_sub(1).max(1);
        return body;
    };
    // The pane names the item in full, over more lines when it must: the row may shorten it.
    let title = |w: usize| {
        let note = clean(&item.note.1);
        let title = clean(&item.title);
        // Beside a hairline the limits just below say it, with their names.
        if note.is_empty() || item.meter.is_some_and(|m| m >= 0.0) || visible_width(&title) + visible_width(&note) + 3 > w {
            return wrap(&[(Tone::Head, title)], w);
        }
        vec![format!("{}   {}", Tone::Head.paint(&title), item.note.0.paint(&note))]
    };
    let pane = |w: usize, h: usize| {
        // "Nothing is running" is already the list's row: once is enough.
        let mut rows = if item.id == "idle" { Vec::new() } else { let mut head = title(w); head.push(String::new()); head };
        let (lines, max) = scrolled(wrap(list.detail, w), list.scroll, h.saturating_sub(rows.len()));
        rows.extend(lines);
        rows.truncate(h);
        (rows, max)
    };
    let row_hits = |rows: &[(String, Option<usize>)], w: usize| {
        rows.iter()
            .enumerate()
            .filter_map(|(y, (_, i))| i.map(|i| Hit { y, x: 0..w, target: Target::Row(i) }))
            .collect::<Vec<_>>()
    };
    // The pane's title and blank row, and the row that says how much more there is.
    let page = |h: usize| h.saturating_sub(3).max(1);
    body.page = page(height);
    if list.full {
        (body.rows, body.max_scroll) = pane(width, height);
    } else if width + 2 >= WIDE {
        // The list widens, up to half, rather than cut a note.
        let notes = list.items.iter().map(|i| 6 + visible_width(&clean(&i.title)) + visible_width(&clean(&i.note.1))).max().unwrap_or(0);
        let left = (width * 45 / 100).max(notes.min(width / 2)).min(70);
        let right = width - left - 3;
        let rows = list_rows(list, left, height);
        body.hits = row_hits(&rows, left);
        let (side, max) = pane(right, height);
        body.max_scroll = max;
        let bar = Tone::Dim.paint("│");
        body.rows = (0..height)
            .map(|y| {
                let l = fit_styled(rows.get(y).map_or("", |(t, _)| t.as_str()), left);
                format!("{l} {bar} {}", side.get(y).map_or("", String::as_str))
            })
            .collect();
    } else {
        // Room for the whole list when it is short, and always some for the detail.
        let list_h = (height * 3 / 5).max(3).min(height);
        let rows = list_rows(list, width, list_h);
        body.hits = row_hits(&rows, width);
        body.rows = rows.into_iter().map(|(t, _)| t).collect();
        let left = height.saturating_sub(body.rows.len() + 1);
        if left >= 3 {
            body.rows.push(Tone::Dim.paint(&"─".repeat(width)));
            let (side, max) = pane(width, left);
            body.rows.extend(side);
            body.max_scroll = max;
            body.page = page(left);
        }
    }
    body
}

/// The section tabs. A narrow screen gets short names, and only when those do not fit
/// either does the open one alone keep its name.
fn header(open: super::Section, waiting: usize, width: usize) -> (String, Vec<Hit>) {
    let alert = match waiting {
        0 => String::new(),
        1 => "● 1 needs you · A".to_owned(),
        n => format!("● {n} need you · A"),
    };
    let alert_w = visible_width(&alert);
    let labels = |named: bool| -> Vec<String> {
        super::Section::ALL
            .iter()
            .enumerate()
            .map(|(i, s)| if named || *s == open { format!(" {} {} ", i + 1, s.name()) } else { format!(" {} ", i + 1) })
            .collect()
    };
    let size = |l: &[String]| l.iter().map(|t| visible_width(t)).sum::<usize>();
    let room = width.saturating_sub(if alert.is_empty() { 0 } else { alert_w + 1 });
    let mut names = labels(true);
    if size(&names) > room {
        names = super::Section::ALL.iter().enumerate().map(|(i, s)| format!("{} {} ", i + 1, s.short_name())).collect();
    }
    if size(&names) > room {
        names = labels(false);
    }
    let (mut line, mut hits, mut x) = (String::new(), Vec::new(), 0);
    for (label, section) in names.iter().zip(super::Section::ALL) {
        let w = visible_width(label);
        line.push_str(&if section == open { crate::canvas::selected_row(label) } else { Tone::Dim.paint(label) });
        hits.push(Hit { y: 0, x: x..x + w, target: Target::Section(section) });
        x += w;
    }
    if !alert.is_empty() && x + alert_w < width {
        line.push_str(&" ".repeat(width - x - alert_w));
        line.push_str(&Tone::Warn.paint(&alert));
        hits.push(Hit { y: 0, x: width - alert_w..width, target: Target::Key(Key::Text('a')) });
    }
    (line, hits)
}

/// The key a hint such as `X stop` or `Enter open` stands for, so hints can be clicked.
pub(crate) fn key_of(hint: &str) -> Option<Key> {
    let word = hint.split_whitespace().next()?;
    let mut chars = word.chars();
    Some(match word {
        "Enter" => Key::Enter,
        "Esc" => Key::Cancel,
        "Space" => Key::Text(' '),
        "Shift+X" => Key::Text('X'),
        _ => match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() || c == '/' => Key::Text(c.to_ascii_lowercase()),
            _ => return None,
        },
    })
}

/// Clickable stretches of a hint row that starts at column `x`.
pub(crate) fn hint_hits(row: &str, y: usize, mut x: usize) -> Vec<Hit> {
    let mut hits = Vec::new();
    for part in row.split("   ") {
        let w = visible_width(part);
        if let Some(key) = key_of(part) {
            hits.push(Hit { y, x: x..x + w, target: Target::Key(key) });
        }
        x += w + 3;
    }
    hits
}

/// Rows around a section's body: tabs, rule, search, blank, notice, hints.
pub(crate) const CHROME: usize = 6;

/// The search row under the tabs, the same in every section.
pub(crate) struct Search<'a> {
    pub text: &'a str,
    /// Keys go into it.
    pub typing: bool,
    pub found: usize,
}

impl Search<'_> {
    fn row(&self, width: usize) -> String {
        let found = if self.text.is_empty() { String::new() } else { format!("  {} found", self.found) };
        let room = width.saturating_sub(visible_width(&found));
        let line = if self.typing || !self.text.is_empty() {
            crate::modal::search_with(self.text, "type to filter", room)
        } else {
            format!("{} {}{}", crate::canvas::accent("›"), crate::canvas::muted("Search: "), crate::canvas::dim("press /"))
        };
        // The block shows where keys go, so only while they do.
        let line = if self.typing { line } else { line.replace("\x1b[7m \x1b[27m", "") };
        format!("{line}{}", Tone::Dim.paint(&found))
    }
}
/// Smaller than this there is no room for a list.
pub(crate) const MIN: (usize, usize) = (34, 10);

/// The whole screen as text rows, plus every click area in screen columns.
pub(crate) fn screen(
    open: super::Section,
    waiting: usize,
    body: Body,
    notice: Option<&Line>,
    search: &Search,
    width: usize,
    height: usize,
) -> (Vec<String>, Vec<Hit>) {
    if width < MIN.0 || height < MIN.1 {
        return small(width, height);
    }
    let (tabs, hits) = header(open, waiting, width - 2);
    chrome(vec![tabs], hits, body, notice, search, width, height)
}

/// A screen with a title instead of the tabs, such as `/provider`: the title, then a
/// quiet sentence when there is one.
pub(crate) fn titled(title: &str, said: Option<&str>, body: Body, notice: Option<&Line>, search: &Search, width: usize, height: usize) -> (Vec<String>, Vec<Hit>) {
    if width < MIN.0 || height < MIN.1 {
        return small(width, height);
    }
    chrome(heading(title, said, width - 2), Vec::new(), body, notice, search, width, height)
}

/// The title, and the sentence beside it when it fits. A sentence that does not fit is read
/// to decide, so it is never cut: it wraps on rows of its own under the title.
pub(crate) fn heading(title: &str, said: Option<&str>, inner: usize) -> Vec<String> {
    let title = clean(title);
    let said = said.map(clean).unwrap_or_default();
    if said.is_empty() {
        return vec![Tone::Head.paint(&title)];
    }
    if visible_width(&title) + 3 + visible_width(&said) <= inner {
        return vec![format!("{}   {}", Tone::Head.paint(&title), Tone::Dim.paint(&said))];
    }
    let mut rows = vec![Tone::Head.paint(&title)];
    rows.extend(wrap(&[dim(said)], inner));
    rows
}

fn small(width: usize, height: usize) -> (Vec<String>, Vec<Hit>) {
    let mut rows = wrap(&[plain("Make this window larger to use the panel."), dim("Esc close")], width.max(8));
    rows.resize(height, String::new());
    rows.truncate(height);
    (rows, Vec::new())
}

/// `top` is one row in the panel; the overview's sentence may add rows under its title.
fn chrome(top: Vec<String>, mut hits: Vec<Hit>, body: Body, notice: Option<&Line>, search: &Search, width: usize, height: usize) -> (Vec<String>, Vec<Hit>) {
    let inner = width - 2;
    let above = top.len().saturating_sub(1);
    let mut rows = top;
    rows.push(Tone::Dim.paint(&"─".repeat(inner)));
    rows.extend([search.row(inner), String::new()]);
    if !search.typing {
        hits.push(Hit { y: 2 + above, x: 0..inner, target: Target::Key(Key::Text('/')) });
    }
    hits.extend(body.hits.into_iter().map(|h| Hit { y: h.y + 4 + above, ..h }));
    rows.extend(body.rows);
    // The body was given the room that is left; rows beyond it never push the keys away.
    rows.resize(height - 2, String::new());
    rows.push(notice.map(|(tone, text)| tone.paint(&crate::session_picker::clipped_ellipsis(&clean(text), inner))).unwrap_or_default());
    let keys: Vec<(&str, u8)> = body.keys.iter().map(|(k, rank)| (k.as_str(), *rank)).collect();
    let line = crate::interactive::tasks::hints(&keys, inner);
    hits.extend(hint_hits(&line, height - 1, 0));
    rows.push(Tone::Dim.paint(&line));
    for hit in &mut hits {
        hit.x = hit.x.start + 1..hit.x.end + 1;
    }
    (rows, hits)
}

/// One synchronized frame, without clearing the screen first.
pub(crate) fn frame(rows: &[String], width: usize) -> String {
    let inner = width.saturating_sub(2).max(1);
    let blank = format!("{}\x1b[2K", crate::canvas::reset_seq());
    let mut out = String::from("\x1b[?2026h\x1b[?25l");
    for (i, row) in rows.iter().enumerate() {
        let row = if visible_width(row) > inner { crate::footer::truncate(row, inner, "…") } else { row.clone() };
        out.push_str(&format!("\x1b[{};1H{blank}", i + 1));
        out.push_str(&crate::canvas::paint_line(&format!(" {row}")));
    }
    out.push_str("\x1b[?2026l");
    out
}
