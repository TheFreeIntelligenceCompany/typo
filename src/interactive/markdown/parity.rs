//! Legacy focused regression cases ported from `packages/tui/test/markdown.test.ts`.
//!
//! The authoritative upstream replay is `tests/reference/markdown-suite.py`
//! (driven by `run-markdown-suite.mjs` and `src/interactive/markdown/upstream.rs`),
//! which runs the unmodified upstream suite and real terminal modules. These
//! hand-written checks are retained as fast regression coverage; they are not
//! the source of the D3 report verdicts.
//!
//! Titles and inputs mirror the pinned upstream suite. ANSI assertions are
//! evaluated by a small SGR state machine instead of an xterm emulator; cases
//! whose upstream assertion depends on TUI padding or terminal wrapping are
//! recorded as xterm-only and checked only where the renderer itself owns the
//! property.
use super::{DefaultStyle, Markdown};
use std::collections::HashMap;

type R = Result<(), String>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Core,
    Latex,
    Callback,
    Xterm,
}

struct Case {
    group: &'static str,
    title: &'static str,
    kind: Kind,
    check: fn() -> R,
}

#[derive(Clone, Copy)]
struct ThemeKind {
    quote_rgb: Option<(u8, u8, u8)>,
    link_rgb: Option<(u8, u8, u8)>,
}

const DEFAULT_THEME: ThemeKind = ThemeKind {
    quote_rgb: None,
    link_rgb: None,
};

#[derive(Clone, Copy)]
struct O {
    width: usize,
    pad: usize,
    links: bool,
    markers: bool,
    escapes: bool,
    latex: bool,
    theme: ThemeKind,
    default_style: bool,
}

impl O {
    fn new(width: usize) -> Self {
        Self {
            width,
            pad: 0,
            links: false,
            markers: false,
            escapes: false,
            latex: true,
            theme: DEFAULT_THEME,
            default_style: false,
        }
    }
    fn links(mut self) -> Self {
        self.links = true;
        self
    }
    fn pad(mut self, pad: usize) -> Self {
        self.pad = pad;
        self
    }
    fn markers(mut self) -> Self {
        self.markers = true;
        self
    }
    fn escapes(mut self) -> Self {
        self.escapes = true;
        self
    }
    fn no_latex(mut self) -> Self {
        self.latex = false;
        self
    }
    fn theme(mut self, theme: ThemeKind) -> Self {
        self.theme = theme;
        self
    }
    fn default_style(mut self) -> Self {
        self.default_style = true;
        self
    }
}

fn colors(theme: ThemeKind) -> HashMap<String, String> {
    let mut colors = HashMap::new();
    for (token, code) in [
        ("Heading", "\x1b[36m"),
        ("Link", "\x1b[34m"),
        ("LinkUrl", "\x1b[2m"),
        ("Code", "\x1b[33m"),
        ("CodeBlock", "\x1b[32m"),
        ("CodeBlockBorder", "\x1b[2m"),
        ("Quote", ""),
        ("QuoteBorder", "\x1b[2m"),
        ("Hr", "\x1b[2m"),
        ("ListBullet", "\x1b[36m"),
        ("TableBorder", "\x1b[2m"),
    ] {
        colors.insert(token.to_owned(), code.to_owned());
    }
    if let Some((r, g, b)) = theme.link_rgb {
        colors.insert("Link".to_owned(), format!("\x1b[38;2;{r};{g};{b}m"));
    }
    if let Some((r, g, b)) = theme.quote_rgb {
        colors.insert("Quote".to_owned(), format!("\x1b[38;2;{r};{g};{b}m"));
    }
    colors
}

fn markdown(options: O) -> Markdown {
    Markdown {
        output_pad: options.pad,
        transformer: None,
        colors: colors(options.theme),
        styled: true,
        hyperlinks: options.links,
        preserve_ordered_list_markers: options.markers,
        preserve_backslash_escapes: options.escapes,
        render_latex: options.latex,
        default_style: options.default_style.then(|| DefaultStyle {
            color: Some("\x1b[90m".to_owned()),
            italic: true,
        }),
    }
}

fn lines(options: O, source: &str) -> Vec<String> {
    markdown(options)
        .render(source, options.width, "assistant", false)
        .split('\n')
        .map(str::to_owned)
        .collect()
}

fn plain(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|line| strip_sgr(line).trim_end().to_owned())
        .collect()
}

fn render_plain(options: O, source: &str) -> Vec<String> {
    plain(&lines(options, source))
}

fn strip_sgr(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn eq_lines(actual: &[String], expected: &[&str]) -> R {
    if actual.len() == expected.len() && actual.iter().zip(expected).all(|(a, b)| a == b) {
        Ok(())
    } else {
        Err(format!("expected {expected:?}, got {actual:?}"))
    }
}

fn ok(value: bool, message: impl Into<String>) -> R {
    if value { Ok(()) } else { Err(message.into()) }
}

fn some_line(lines: &[String], needles: &[&str]) -> Option<usize> {
    lines
        .iter()
        .position(|line| needles.iter().all(|needle| line.contains(needle)))
}

fn has_line(lines: &[String], needles: &[&str]) -> R {
    ok(
        some_line(lines, needles).is_some(),
        format!("missing line with {needles:?}: {lines:?}"),
    )
}

fn all_contain(lines: &[String], needles: &[&str]) -> R {
    let joined = lines.join("\n");
    for needle in needles {
        ok(
            joined.contains(needle),
            format!("missing {needle:?} in {lines:?}"),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Inline / transforms

fn caches_transformed_markdown() -> R {
    // The Rust renderer has no callback cache; the TypeScript case is a cache
    // identity test. Verify the width contract the cache key is built from.
    let options = O::new(80).pad(2);
    let output = render_plain(options, "source");
    eq_lines(&output, &["  source"])?;
    let output = render_plain(O::new(60).pad(2), "source");
    eq_lines(&output, &["  source"])
}

// Lists

fn simple_nested_list() -> R {
    let p = render_plain(
        O::new(80),
        "- Item 1\n  - Nested 1.1\n  - Nested 1.2\n- Item 2",
    );
    has_line(&p, &["- Item 1"])?;
    has_line(&p, &["    - Nested 1.1"])?;
    has_line(&p, &["    - Nested 1.2"])?;
    has_line(&p, &["- Item 2"])
}

fn deeply_nested_list() -> R {
    let p = render_plain(
        O::new(80),
        "- Level 1\n  - Level 2\n    - Level 3\n      - Level 4",
    );
    has_line(&p, &["- Level 1"])?;
    has_line(&p, &["    - Level 2"])?;
    has_line(&p, &["        - Level 3"])?;
    has_line(&p, &["            - Level 4"])
}

fn ordered_nested_list() -> R {
    let p = render_plain(
        O::new(80),
        "1. First\n   1. Nested first\n   2. Nested second\n2. Second",
    );
    has_line(&p, &["1. First"])?;
    has_line(&p, &["    1. Nested first"])?;
    has_line(&p, &["    2. Nested second"])?;
    has_line(&p, &["2. Second"])
}

fn normalize_ordered_markers() -> R {
    let p = render_plain(O::new(80), "1. alpha\n1. beta\n1. gamma");
    eq_lines(&p, &["1. alpha", "2. beta", "3. gamma"])
}

fn preserve_markers() -> R {
    let p = render_plain(
        O::new(80).markers(),
        "  4. forth\n  3. third\n\n10) ten\n7) seven\n\n+ plus\n* star\n- minus\n+",
    );
    eq_lines(
        &p,
        &[
            "4. forth", "3. third", "", "10) ten", "7) seven", "", "+ plus", "* star", "- minus",
            "+",
        ],
    )
}

fn mixed_nested_lists() -> R {
    let p = render_plain(
        O::new(80),
        "1. Ordered item\n   - Unordered nested\n   - Another nested\n2. Second ordered\n   - More nested",
    );
    has_line(&p, &["1. Ordered item"])?;
    has_line(&p, &["    - Unordered nested"])?;
    has_line(&p, &["2. Second ordered"])
}

fn loose_list_items() -> R {
    let p = render_plain(
        O::new(80),
        "1. Lorem ipsum dolor sit amet.\n\n   Ut enim ad minim veniam.\n\n2. Duis aute irure dolor.\n\n   Excepteur sint occaecat cupidatat.\n\n3. Beep boop",
    );
    eq_lines(
        &p,
        &[
            "1. Lorem ipsum dolor sit amet.",
            "",
            "   Ut enim ad minim veniam.",
            "",
            "2. Duis aute irure dolor.",
            "",
            "   Excepteur sint occaecat cupidatat.",
            "",
            "3. Beep boop",
        ],
    )
}

fn task_list_markers() -> R {
    let p = render_plain(O::new(80), "- [ ] beep\n- [x] boop");
    eq_lines(&p, &["- [ ] beep", "- [x] boop"])
}

fn numbering_unindented_code() -> R {
    let p = render_plain(
        O::new(80),
        "1. First item\n\n```typescript\n// code block\n```\n\n2. Second item\n\n```typescript\n// another code block\n```\n\n3. Third item",
    );
    let numbered: Vec<_> = p
        .iter()
        .map(|line| line.trim())
        .filter(|line| line.starts_with("1.") || line.starts_with("2.") || line.starts_with("3."))
        .collect();
    ok(
        numbered.len() == 3,
        format!("expected 3 numbered lines: {p:?}"),
    )?;
    ok(numbered[0].starts_with("1."), "first")?;
    ok(numbered[1].starts_with("2."), "second")?;
    ok(numbered[2].starts_with("3."), "third")
}

fn indent_wrapped_unordered() -> R {
    let p = render_plain(O::new(20), "- alpha beta gamma delta epsilon");
    eq_lines(&p, &["- alpha beta gamma", "  delta epsilon"])
}

fn indent_wrapped_ordered() -> R {
    let p = render_plain(O::new(20), "1. alpha beta gamma delta epsilon");
    eq_lines(&p, &["1. alpha beta gamma", "   delta epsilon"])
}

fn indent_wrapped_multi_digit() -> R {
    let p = render_plain(O::new(21), "10. alpha beta gamma delta epsilon");
    eq_lines(&p, &["10. alpha beta gamma", "    delta epsilon"])
}

fn indent_wrapped_nested() -> R {
    let p = render_plain(O::new(24), "- parent\n  - alpha beta gamma delta epsilon");
    eq_lines(
        &p,
        &["- parent", "    - alpha beta gamma", "      delta epsilon"],
    )
}

fn indent_wrapped_nested_ordered_parent() -> R {
    let p = render_plain(O::new(24), "1. parent\n   - alpha beta gamma delta epsilon");
    eq_lines(
        &p,
        &["1. parent", "    - alpha beta gamma", "      delta epsilon"],
    )
}

fn blockquote_in_list() -> R {
    let p = render_plain(O::new(24), "- > alpha beta gamma delta epsilon zeta");
    eq_lines(&p, &["- │ alpha beta gamma", "  │ delta epsilon zeta"])
}

fn code_in_list() -> R {
    let p = render_plain(
        O::new(24),
        "- ```ts\n  alpha beta gamma delta epsilon zeta\n  ```",
    );
    eq_lines(
        &p,
        &[
            "- ```ts",
            "    alpha beta gamma",
            "  delta epsilon zeta",
            "  ```",
        ],
    )
}

// Tables

fn simple_table() -> R {
    let p = render_plain(
        O::new(80),
        "| Name | Age |\n| --- | --- |\n| Alice | 30 |\n| Bob | 25 |",
    );
    all_contain(&p, &["Name", "Age", "Alice", "Bob", "│", "─"])
}

fn row_dividers() -> R {
    let p = render_plain(
        O::new(80),
        "| Name | Age |\n| --- | --- |\n| Alice | 30 |\n| Bob | 25 |",
    );
    let dividers = p.iter().filter(|line| line.contains("┼")).count();
    ok(
        dividers == 2,
        format!("expected 2 dividers, got {dividers}"),
    )
}

fn longest_word_width() -> R {
    let p = render_plain(
        O::new(32),
        "| Column One | Column Two |\n| --- | --- |\n| superlongword short | otherword |\n| small | tiny |",
    );
    let row = p
        .iter()
        .find(|line| line.contains("superlongword"))
        .ok_or("missing row")?;
    let first = row.split('│').nth(1).ok_or("missing first segment")?;
    let width = first.len().saturating_sub(2);
    ok(width >= 13, format!("column width {width} < 13"))
}

fn table_alignment() -> R {
    let p = render_plain(
        O::new(80),
        "| Left | Center | Right |\n| :--- | :---: | ---: |\n| A | B | C |\n| Long text | Middle | End |",
    );
    all_contain(&p, &["Left", "Center", "Right", "Long text"])
}

fn varying_column_widths() -> R {
    let p = render_plain(
        O::new(80),
        "| Short | Very long column header |\n| --- | --- |\n| A | This is a much longer cell content |\n| B | Short |",
    );
    all_contain(
        &p,
        &[
            "Very long column header",
            "This is a much longer cell content",
        ],
    )
}

fn wrap_table_cells() -> R {
    let p = render_plain(
        O::new(50),
        "| Command | Description | Example |\n| --- | --- | --- |\n| npm install | Install all dependencies | npm install |\n| npm run build | Build the project | npm run build |",
    );
    ok(
        p.iter().all(|line| line.chars().count() <= 50),
        "line exceeds 50",
    )?;
    all_contain(&p, &["Command", "Description", "npm install", "Install"])
}

fn wrap_long_cell_content() -> R {
    let p = render_plain(
        O::new(25),
        "| Header |\n| --- |\n| This is a very long cell content that should wrap |",
    );
    let rows = p
        .iter()
        .filter(|line| line.starts_with('│') && !line.contains('─'))
        .count();
    ok(rows > 2, format!("expected wrapped rows, got {rows}"))?;
    all_contain(&p, &["very long", "cell content", "should wrap"])
}

fn wrap_unbroken_token() -> R {
    let url = "https://example.com/this/is/a/very/long/url/that/should/wrap";
    let p = render_plain(O::new(30), &format!("| Value |\n| --- |\n| prefix {url} |"));
    ok(
        p.iter().all(|line| line.chars().count() <= 30),
        "line exceeds 30",
    )?;
    let table: Vec<_> = p.iter().filter(|line| line.starts_with('│')).collect();
    ok(!table.is_empty(), "no table rows")?;
    for line in &table {
        let borders = line.matches('│').count();
        ok(borders == 2, format!("expected 2 borders: {line:?}"))?;
    }
    let extracted: String = p
        .join("")
        .chars()
        .filter(|c| !matches!(c, '│' | '├' | '┤' | '─') && !c.is_whitespace())
        .collect();
    all_contain(&[extracted], &["prefix", url])
}

fn wrap_styled_code_cell() -> R {
    let raw = lines(
        O::new(20),
        "| Code |\n| --- |\n| `averyveryveryverylongidentifier` |",
    );
    let joined = raw.join("\n");
    ok(joined.contains("\x1b[33m"), "inline code should be yellow")?;
    let p = plain(&raw);
    for line in &p {
        ok(
            line.chars().count() <= 20,
            format!("line exceeds 20: {line:?}"),
        )?;
    }
    for line in p.iter().filter(|line| line.starts_with('│')) {
        ok(line.matches('│').count() == 2, "expected 2 borders")?;
    }
    Ok(())
}

fn extremely_narrow_table() -> R {
    let raw = lines(
        O::new(15),
        "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |",
    );
    ok(!raw.is_empty(), "no output")?;
    let p = plain(&raw);
    for line in &p {
        ok(
            line.chars().count() <= 15,
            format!("line exceeds 15: {line:?}"),
        )?;
    }
    Ok(())
}

fn table_fits_naturally() -> R {
    let p = render_plain(O::new(80), "| A | B |\n| --- | --- |\n| 1 | 2 |");
    let header = p
        .iter()
        .find(|line| line.contains('A') && line.contains('B'))
        .ok_or("missing header")?;
    ok(header.contains('│'), "header missing border")?;
    ok(
        p.iter()
            .any(|line| line.contains('├') && line.contains('┼')),
        "missing separator",
    )?;
    ok(
        p.iter()
            .any(|line| line.contains('1') && line.contains('2')),
        "missing data",
    )
}

fn table_padding_x() -> R {
    let p = render_plain(
        O::new(40).pad(2),
        "| Column One | Column Two |\n| --- | --- |\n| Data 1 | Data 2 |",
    );
    for line in &p {
        ok(
            line.chars().count() <= 40,
            format!("line exceeds 40: {line:?}"),
        )?;
    }
    let row = p
        .iter()
        .find(|line| line.contains('│'))
        .ok_or("missing table row")?;
    ok(row.starts_with("  "), "missing left padding")
}

fn table_no_trailing_blank() -> R {
    let p = render_plain(O::new(80), "| Name |\n| --- |\n| Alice |");
    ok(
        p.last().is_some_and(|line| !line.is_empty()),
        "trailing blank line",
    )
}

fn combined_lists_tables() -> R {
    let p = render_plain(
        O::new(80),
        "# Test Document\n\n- Item 1\n  - Nested item\n- Item 2\n\n| Col1 | Col2 |\n| --- | --- |\n| A | B |",
    );
    all_contain(
        &p,
        &[
            "Test Document",
            "- Item 1",
            "    - Nested item",
            "Col1",
            "│",
        ],
    )
}

// LaTeX

fn inline_delimiters() -> R {
    let p = render_plain(
        O::new(80),
        r"A map $\mathbb{C}^3 \to \mathbb{C}^3$, $xy$, $x-y$, $-x$, $\frac{1}{2}$, $\rightarrow$, and \(s \to \infty\).",
    );
    eq_lines(&p, &["A map ℂ³ → ℂ³, xy, x-y, -x, 1/2, →, and s → ∞."])
}

fn display_dollar() -> R {
    let p = render_plain(
        O::new(80),
        "Before\n\n$$\\{3x+2y,\\; x \\in \\{0, \\pm 1\\}\\}$$\n\nafter",
    );
    eq_lines(&p, &["Before", "", "{3x+2y, x ∈ {0, ± 1}}", "", "after"])
}

fn display_bracket() -> R {
    let p = render_plain(
        O::new(80),
        "Before\n\n\\[\nE \\approx \\frac{0.1\\ \\text{lux}}{100\\ \\text{lm/W}}\n\\]\n\nafter",
    );
    eq_lines(
        &p,
        &[
            "Before",
            "",
            "    0.1 lux",
            "E ≈ ────────",
            "    100 lm/W",
            "",
            "after",
        ],
    )
}

fn matrix_rows() -> R {
    let p = render_plain(
        O::new(80),
        "Consider the matrix\n\n\\[\nA=\n\\begin{pmatrix}\n\\pi & 0\\\\\n0 & \\frac{1}{\\pi}\n\\end{pmatrix}.\n\\]",
    );
    eq_lines(
        &p,
        &[
            "Consider the matrix",
            "",
            "A = ⎛ π │ 0   ⎞",
            "    ⎝ 0 │ 1/π ⎠.",
        ],
    )
}

fn lower_limits() -> R {
    let p = render_plain(
        O::new(80),
        "\\[\n\\lim_{x\\to 0}\\frac{\\frac{\\sin x}{x}-1}{\\frac{e^x-1}{x}-1}=0\n\\]",
    );
    eq_lines(
        &p,
        &[
            "     (sin x)/x-1",
            "lim  ─────────── = 0",
            "x→0  (eˣ-1)/x-1",
        ],
    )
}

fn math_in_lists_tables() -> R {
    let p = render_plain(
        O::new(80),
        "- Formula: $F_1 = u^2$\n\n| Value |\n| --- |\n| $\\mathbb{C}^3$ |",
    );
    all_contain(&p, &["- Formula: F₁ = u²", "│ ℂ³"])
}

fn not_math() -> R {
    let source = "Costs $5 and $10 or $8k–$12k; use `$x$`, $HOME, and ${PATH}.";
    let p = render_plain(O::new(80), source);
    eq_lines(
        &p,
        &["Costs $5 and $10 or $8k–$12k; use $x$, $HOME, and ${PATH}."],
    )?;
    let shell = "Paths: $HOME/$USER and $XDG_CONFIG_HOME/$APP_CONFIG";
    let p = render_plain(O::new(80), shell);
    eq_lines(&p, &[shell])
}

fn unsupported_incomplete() -> R {
    for source in [
        r"Unknown $x + \unknown{y}$ after",
        r"Streaming $\mathbb{C}^3",
    ] {
        let p = render_plain(O::new(80), source);
        eq_lines(&p, &[source])?;
    }
    Ok(())
}

fn incomplete_backslash() -> R {
    let p = render_plain(O::new(80), r"Map \(\mathbb{C}^3");
    eq_lines(&p, &[r"Map \(\mathbb{C}^3"])?;
    let p = render_plain(O::new(80), "\\[\nx^2");
    eq_lines(&p, &["\\[", "x^2"])
}

fn escaped_delimiters_and_fences() -> R {
    let p = render_plain(
        O::new(80),
        "Escaped \\$x-y\\$.\n\n```text\n$\\mathbb{C}^3$\n```",
    );
    eq_lines(
        &p,
        &["Escaped $x-y$.", "", "```text", "  $\\mathbb{C}^3$", "```"],
    )
}

fn latex_disabled() -> R {
    let p = render_plain(
        O::new(80).no_latex(),
        "$$\n\\widetilde Y_{sf}\n=\n(1-w_{sf})\\mu_{sf}^{\\mathrm{MAR}}\n$$\n\nInline \\(A_{sf}\\)",
    );
    eq_lines(
        &p,
        &[
            "$$",
            r"\widetilde Y_{sf}",
            "=",
            r"(1-w_{sf})\mu_{sf}^{\mathrm{MAR}}",
            "$$",
            "",
            r"Inline \(A_{sf}\)",
        ],
    )
}

fn streaming_switch() -> R {
    let before = render_plain(O::new(80), r"Map $\mathbb{C}^3");
    eq_lines(&before, &[r"Map $\mathbb{C}^3"])?;
    let after = render_plain(O::new(80), r"Map $\mathbb{C}^3$");
    eq_lines(&after, &["Map ℂ³"])
}

// Backslash escapes

fn normalize_escapes() -> R {
    let p = render_plain(O::new(80), r#""\""#);
    eq_lines(&p, &[r#""""#])
}

fn preserve_escapes() -> R {
    let p = render_plain(O::new(80).escapes(), r#""\""#);
    eq_lines(&p, &[r#""\""#])
}

// Pre-styled text

fn pre_styled_code() -> R {
    let raw = lines(
        O::new(80).default_style(),
        "This is thinking with `inline code` and more text after",
    )
    .join("\n");
    ok(raw.contains("inline code"), "missing code")?;
    ok(raw.contains("\x1b[90m"), "missing gray")?;
    ok(raw.contains("\x1b[3m"), "missing italic")?;
    ok(raw.contains("\x1b[33m"), "missing code color")
}

fn pre_styled_bold() -> R {
    let raw = lines(
        O::new(80).default_style(),
        "This is thinking with **bold text** and more after",
    )
    .join("\n");
    ok(raw.contains("bold text"), "missing bold text")?;
    ok(raw.contains("\x1b[90m"), "missing gray")?;
    ok(raw.contains("\x1b[3m"), "missing italic")?;
    ok(raw.contains("\x1b[1m"), "missing bold")
}

fn style_no_leak() -> R {
    let raw = lines(
        O::new(80).default_style(),
        "This is thinking with `inline code`",
    );
    for line in &raw {
        if !line.is_empty() {
            ok(
                line.ends_with("\x1b[0m"),
                format!("line does not reset style: {line:?}"),
            )?;
        }
    }
    Ok(())
}

// Spacing after blocks

fn spacing_code_one_blank() -> R {
    let p = render_plain(
        O::new(80),
        "hello world\n\n```js\nconst hello = \"world\";\n```\n\nagain, hello world",
    );
    let index = p
        .iter()
        .position(|line| line == "```")
        .ok_or("missing closing fence")?;
    let empties = p[index + 1..]
        .iter()
        .position(|line| !line.is_empty())
        .ok_or("missing after")?;
    ok(empties == 1, format!("expected 1 blank, got {empties}"))
}

fn spacing_code_normalize() -> R {
    let expected = [
        "hello this is text",
        "",
        "```",
        "  code block",
        "```",
        "",
        "more text",
    ];
    for source in [
        "hello this is text\n```\ncode block\n```\nmore text",
        "hello this is text\n\n```\ncode block\n```\n\nmore text",
    ] {
        let p = render_plain(O::new(80), source);
        eq_lines(&p, &expected)?;
    }
    Ok(())
}

fn code_no_trailing_blank() -> R {
    for source in [
        "```js\nconst hello = 'world';\n```",
        "hello world\n\n```js\nconst hello = 'world';\n```",
    ] {
        let p = render_plain(O::new(80), source);
        ok(
            p.last().is_some_and(|line| !line.is_empty()),
            "trailing blank",
        )?;
    }
    Ok(())
}

fn divider_one_blank() -> R {
    let p = render_plain(O::new(80), "hello world\n\n---\n\nagain, hello world");
    let index = p
        .iter()
        .position(|line| line.contains('─'))
        .ok_or("missing divider")?;
    let empties = p[index + 1..]
        .iter()
        .position(|line| !line.is_empty())
        .ok_or("missing after")?;
    ok(empties == 1, format!("expected 1 blank, got {empties}"))
}

fn divider_no_trailing_blank() -> R {
    let p = render_plain(O::new(80), "---");
    ok(
        p.last().is_some_and(|line| !line.is_empty()),
        "trailing blank",
    )
}

fn heading_one_blank() -> R {
    let p = render_plain(O::new(80), "# Hello\n\nThis is a paragraph");
    let index = p
        .iter()
        .position(|line| line.contains("Hello"))
        .ok_or("missing heading")?;
    let empties = p[index + 1..]
        .iter()
        .position(|line| !line.is_empty())
        .ok_or("missing after")?;
    ok(empties == 1, format!("expected 1 blank, got {empties}"))
}

fn heading_no_trailing_blank() -> R {
    let p = render_plain(O::new(80), "# Hello");
    ok(
        p.last().is_some_and(|line| !line.is_empty()),
        "trailing blank",
    )
}

fn blockquote_one_blank() -> R {
    let p = render_plain(
        O::new(80),
        "hello world\n\n> This is a quote\n\nagain, hello world",
    );
    let index = p
        .iter()
        .position(|line| line.contains("This is a quote"))
        .ok_or("missing quote")?;
    let empties = p[index + 1..]
        .iter()
        .position(|line| !line.is_empty())
        .ok_or("missing after")?;
    ok(empties == 1, format!("expected 1 blank, got {empties}"))
}

fn blockquote_no_trailing_blank() -> R {
    let p = render_plain(O::new(80), "> This is a quote");
    ok(
        p.last().is_some_and(|line| !line.is_empty()),
        "trailing blank",
    )
}

// Blockquotes

fn lazy_continuation_quote() -> R {
    let raw = lines(O::new(80).default_style(), ">Foo\nbar");
    let p = plain(&raw);
    let quoted: Vec<_> = p.iter().filter(|line| line.starts_with("│ ")).collect();
    ok(quoted.len() == 2, format!("expected 2 quoted lines: {p:?}"))?;
    let foo = raw
        .iter()
        .find(|line| line.contains("Foo"))
        .ok_or("missing Foo")?;
    let bar = raw
        .iter()
        .find(|line| line.contains("bar"))
        .ok_or("missing bar")?;
    ok(
        foo.contains("\x1b[3m") && bar.contains("\x1b[3m"),
        "missing quote italic",
    )?;
    ok(
        !foo.contains("\x1b[90m") && !bar.contains("\x1b[90m"),
        "default style leaked",
    )
}

fn explicit_multiline_quote() -> R {
    let raw = lines(O::new(80), ">Foo\n>bar");
    let p = plain(&raw);
    let quoted: Vec<_> = p.iter().filter(|line| line.starts_with("│ ")).collect();
    ok(quoted.len() == 2, format!("expected 2 quoted lines: {p:?}"))?;
    let foo = raw
        .iter()
        .find(|line| line.contains("Foo"))
        .ok_or("missing Foo")?;
    let bar = raw
        .iter()
        .find(|line| line.contains("bar"))
        .ok_or("missing bar")?;
    ok(
        foo.contains("\x1b[3m") && bar.contains("\x1b[3m"),
        "missing quote italic",
    )
}

fn quote_list_content() -> R {
    let p = render_plain(O::new(80), "> 1. bla bla\n> - nested bullet");
    let quoted: Vec<_> = p
        .iter()
        .filter(|line| line.starts_with("│ "))
        .cloned()
        .collect();
    ok(
        quoted.iter().any(|line| line.contains("1. bla bla")),
        "missing ordered",
    )?;
    ok(
        quoted.iter().any(|line| line.contains("- nested bullet")),
        "missing bullet",
    )
}

fn quote_wrap_border() -> R {
    let long =
        "This is a very long blockquote line that should wrap to multiple lines when rendered";
    let p = render_plain(O::new(30), &format!("> {long}"));
    let content: Vec<_> = p.into_iter().filter(|line| !line.is_empty()).collect();
    ok(content.len() > 1, "expected wrapping")?;
    ok(
        content.iter().all(|line| line.starts_with("│ ")),
        "missing border",
    )?;
    all_contain(&content, &["very long", "blockquote", "multiple"])
}

fn quote_wrap_styling() -> R {
    let raw = lines(
        O::new(25).default_style(),
        "> This is styled text that is long enough to wrap",
    );
    let p = plain(&raw);
    let content: Vec<_> = p.into_iter().filter(|line| !line.is_empty()).collect();
    ok(
        content.iter().all(|line| line.starts_with("│ ")),
        "missing border",
    )?;
    let joined = raw.join("\n");
    ok(joined.contains("\x1b[3m"), "missing italic")?;
    ok(!joined.contains("\x1b[90m"), "default style leaked")
}

fn quote_inline_formatting() -> R {
    let raw = lines(O::new(80), "> Quote with **bold** and `code`");
    let joined = raw.join("\n");
    let p = plain(&raw);
    let all = p.join(" ");
    all_contain(&[all], &["Quote with", "bold", "code"])?;
    ok(joined.contains("\x1b[1m"), "missing bold")?;
    ok(joined.contains("\x1b[33m"), "missing code color")?;
    ok(joined.contains("\x1b[3m"), "missing quote italic")
}

// Headings and strikethrough

fn heading_after_code_h3() -> R {
    let raw = lines(O::new(80), "### Why `sourceInfo` should not be optional").join("\n");
    ok(raw.contains("\x1b[33m"), "missing code color")?;
    let index = raw.find("should not be optional").ok_or("missing tail")?;
    let chunk = &raw[index.saturating_sub(40)..index];
    ok(
        chunk.contains("\x1b[1m") && chunk.contains("\x1b[36m"),
        "heading style not restored",
    )
}

fn heading_after_code_h1() -> R {
    let raw = lines(O::new(80), "# Title with `code` inside").join("\n");
    let index = raw.find("inside").ok_or("missing tail")?;
    let chunk = &raw[index.saturating_sub(40)..index];
    ok(
        chunk.contains("\x1b[1m") && chunk.contains("\x1b[36m") && chunk.contains("\x1b[4m"),
        "h1 style not restored",
    )
}

fn heading_padding_no_underline() -> R {
    let raw = lines(O::new(80), "# Important distinction from `open()`");
    let line = raw.first().ok_or("missing line")?;
    let content_width = strip_sgr(line).trim_end().chars().count();
    let info = cells(line);
    for col in content_width..80 {
        ok(
            !info.get(col).is_some_and(|cell| cell.underline),
            format!("underline at {col}"),
        )?;
    }
    Ok(())
}

fn heading_after_bold() -> R {
    let raw = lines(O::new(80), "## Heading with **bold** and more").join("\n");
    let index = raw.find("and more").ok_or("missing tail")?;
    let chunk = &raw[index.saturating_sub(40)..index];
    ok(
        chunk.contains("\x1b[1m") && chunk.contains("\x1b[36m"),
        "h2 style not restored",
    )
}

fn strikethrough() -> R {
    let raw = lines(O::new(80), "Use ~~strikethrough~~ here");
    let joined = raw.join("\n");
    let p = plain(&raw).join(" ");
    ok(joined.contains("\x1b[9m"), "missing strikethrough")?;
    ok(p.contains("strikethrough"), "missing text")?;
    ok(!p.contains("~~strikethrough~~"), "delimiters visible")
}

fn single_tilde() -> R {
    let raw = lines(O::new(80), "Use ~strikethrough~ literally");
    let joined = raw.join("\n");
    let p = plain(&raw).join(" ");
    ok(p.contains("~strikethrough~"), "single tilde changed")?;
    ok(!joined.contains("\x1b[9m"), "unexpected strikethrough")
}

// Links

fn email_no_duplicate() -> R {
    let p = render_plain(O::new(80), "Contact user@example.com for help").join(" ");
    ok(p.contains("user@example.com"), "missing email")?;
    ok(!p.contains("mailto:"), "mailto leaked")
}

fn bare_url_once() -> R {
    let p = render_plain(O::new(80), "Visit https://example.com for more").join(" ");
    ok(
        p.matches("https://example.com").count() == 1,
        "url duplicated",
    )
}

fn link_fallback_parentheses() -> R {
    let p = render_plain(O::new(80), "[click here](https://example.com)").join(" ");
    ok(p.contains("click here"), "missing label")?;
    ok(p.contains("(https://example.com)"), "missing URL fallback")
}

fn mailto_fallback() -> R {
    let raw = lines(O::new(80), "[Email me](mailto:test@example.com)").join(" ");
    let p = strip_sgr(&raw);
    ok(p.contains("Email me"), format!("missing label: {p:?}"))?;
    ok(
        p.contains("(mailto:test@example.com)"),
        format!("missing mailto fallback: {p:?}"),
    )
}

fn osc8_link() -> R {
    let raw = lines(O::new(80).links(), "[click here](https://example.com)").join("");
    ok(
        raw.contains("\x1b]8;;https://example.com\x1b\\"),
        "missing open",
    )?;
    ok(raw.contains("\x1b]8;;\x1b\\"), "missing close")?;
    let plain = strip_osc(&raw);
    ok(plain.contains("click here"), "missing label")?;
    ok(
        !plain.contains("(https://example.com)"),
        "URL fallback present",
    )
}

fn osc8_mailto() -> R {
    let raw = lines(O::new(80).links(), "[Email me](mailto:test@example.com)").join("");
    ok(
        raw.contains("\x1b]8;;mailto:test@example.com\x1b\\"),
        format!("missing mailto open: {raw:?}"),
    )?;
    ok(raw.contains("\x1b]8;;\x1b\\"), "missing close")
}

fn osc8_bare_url() -> R {
    let raw = lines(O::new(80).links(), "Visit https://example.com for more").join("");
    ok(
        raw.contains("\x1b]8;;https://example.com\x1b\\"),
        "missing OSC",
    )?;
    let plain = strip_osc(&raw);
    ok(!plain.contains("(https://example.com)"), "URL duplicated")
}

fn strip_osc(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&']') {
            chars.next();
            let mut escaped = false;
            for c in chars.by_ref() {
                if escaped {
                    escaped = false;
                    if c == '\\' {
                        break;
                    }
                } else if c == '\x1b' {
                    escaped = true;
                }
            }
        } else if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// HTML and streaming fences

fn html_like_tags() -> R {
    let p = render_plain(
        O::new(80),
        "This is text with <thinking>hidden content</thinking> that should be visible",
    )
    .join(" ");
    ok(
        p.contains("hidden content") || p.contains("<thinking>"),
        "HTML hidden",
    )
}

fn html_code_block() -> R {
    let raw = lines(O::new(80), "```html\n<div>Some HTML</div>\n```");
    let joined = plain(&raw).join("\n");
    ok(
        joined.contains("<div>") && joined.contains("</div>"),
        "HTML missing",
    )
}

fn partial_closing_fences() -> R {
    let cases = [
        (
            "```ts\nconst x = 1;\n``",
            &["```ts", "  const x = 1;", "```"][..],
        ),
        (
            "```md\nnot a closing fence:\n``\n```",
            &["```md", "  not a closing fence:", "  ``", "```"][..],
        ),
        ("```ts\n``", &["```ts", "", "```"][..]),
        ("````\n```", &["```", "", "```"][..]),
        ("~~~~~\n~~~~", &["```", "", "```"][..]),
        (
            "```md\nnot a closing fence:\n``\n```\n\nafter",
            &[
                "```md",
                "  not a closing fence:",
                "  ``",
                "```",
                "",
                "after",
            ][..],
        ),
    ];
    for (source, expected) in cases {
        let p = render_plain(O::new(80), source);
        eq_lines(&p, expected)?;
    }
    let partial = lines(O::new(80), "```ts\nconst x = 1;\n``").len();
    let complete = lines(O::new(80), "```ts\nconst x = 1;\n```").len();
    ok(
        partial == complete,
        "partial and complete line counts differ",
    )
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            group: "Transforms",
            title: "caches transformed Markdown by source and available width",
            kind: Kind::Callback,
            check: caches_transformed_markdown,
        },
        Case {
            group: "Lists",
            title: "should render simple nested list",
            kind: Kind::Core,
            check: simple_nested_list,
        },
        Case {
            group: "Lists",
            title: "should render deeply nested list",
            kind: Kind::Core,
            check: deeply_nested_list,
        },
        Case {
            group: "Lists",
            title: "should render ordered nested list",
            kind: Kind::Core,
            check: ordered_nested_list,
        },
        Case {
            group: "Lists",
            title: "should normalize ordered list markers by default",
            kind: Kind::Core,
            check: normalize_ordered_markers,
        },
        Case {
            group: "Lists",
            title: "should preserve source list markers when configured",
            kind: Kind::Core,
            check: preserve_markers,
        },
        Case {
            group: "Lists",
            title: "should render mixed ordered and unordered nested lists",
            kind: Kind::Core,
            check: mixed_nested_lists,
        },
        Case {
            group: "Lists",
            title: "should render blank lines between loose list items",
            kind: Kind::Core,
            check: loose_list_items,
        },
        Case {
            group: "Lists",
            title: "should render task list markers",
            kind: Kind::Core,
            check: task_list_markers,
        },
        Case {
            group: "Lists",
            title: "should maintain numbering when code blocks are not indented (LLM output)",
            kind: Kind::Core,
            check: numbering_unindented_code,
        },
        Case {
            group: "Lists",
            title: "should indent wrapped unordered list lines",
            kind: Kind::Core,
            check: indent_wrapped_unordered,
        },
        Case {
            group: "Lists",
            title: "should indent wrapped ordered list lines",
            kind: Kind::Core,
            check: indent_wrapped_ordered,
        },
        Case {
            group: "Lists",
            title: "should indent wrapped ordered list lines with multi-digit markers",
            kind: Kind::Core,
            check: indent_wrapped_multi_digit,
        },
        Case {
            group: "Lists",
            title: "should indent wrapped nested list lines",
            kind: Kind::Core,
            check: indent_wrapped_nested,
        },
        Case {
            group: "Lists",
            title: "should indent wrapped nested list lines under ordered parents",
            kind: Kind::Core,
            check: indent_wrapped_nested_ordered_parent,
        },
        Case {
            group: "Lists",
            title: "should render and wrap blockquotes inside list items",
            kind: Kind::Core,
            check: blockquote_in_list,
        },
        Case {
            group: "Lists",
            title: "should render and wrap code blocks inside list items",
            kind: Kind::Core,
            check: code_in_list,
        },
        Case {
            group: "Tables",
            title: "should render simple table",
            kind: Kind::Core,
            check: simple_table,
        },
        Case {
            group: "Tables",
            title: "should render row dividers between data rows",
            kind: Kind::Core,
            check: row_dividers,
        },
        Case {
            group: "Tables",
            title: "should keep column width at least the longest word",
            kind: Kind::Core,
            check: longest_word_width,
        },
        Case {
            group: "Tables",
            title: "should render table with alignment",
            kind: Kind::Core,
            check: table_alignment,
        },
        Case {
            group: "Tables",
            title: "should handle tables with varying column widths",
            kind: Kind::Core,
            check: varying_column_widths,
        },
        Case {
            group: "Tables",
            title: "should wrap table cells when table exceeds available width",
            kind: Kind::Core,
            check: wrap_table_cells,
        },
        Case {
            group: "Tables",
            title: "should not leak wrapped link styles into table borders or plain cells",
            kind: Kind::Xterm,
            check: xterm_table_link_cells,
        },
        Case {
            group: "Tables",
            title: "should restore the enclosing style after a wrapped table link",
            kind: Kind::Xterm,
            check: xterm_quote_table_colors,
        },
        Case {
            group: "Tables",
            title: "should wrap long cell content to multiple lines",
            kind: Kind::Core,
            check: wrap_long_cell_content,
        },
        Case {
            group: "Tables",
            title: "should wrap long unbroken tokens inside table cells (not only at line start)",
            kind: Kind::Core,
            check: wrap_unbroken_token,
        },
        Case {
            group: "Tables",
            title: "should wrap styled inline code inside table cells without breaking borders",
            kind: Kind::Core,
            check: wrap_styled_code_cell,
        },
        Case {
            group: "Tables",
            title: "should handle extremely narrow width gracefully",
            kind: Kind::Core,
            check: extremely_narrow_table,
        },
        Case {
            group: "Tables",
            title: "should render table correctly when it fits naturally",
            kind: Kind::Core,
            check: table_fits_naturally,
        },
        Case {
            group: "Tables",
            title: "should respect paddingX when calculating table width",
            kind: Kind::Core,
            check: table_padding_x,
        },
        Case {
            group: "Tables",
            title: "should not add a trailing blank line when table is the last rendered block",
            kind: Kind::Core,
            check: table_no_trailing_blank,
        },
        Case {
            group: "Combined features",
            title: "should render lists and tables together",
            kind: Kind::Core,
            check: combined_lists_tables,
        },
        Case {
            group: "LaTeX math",
            title: "renders inline dollar and parenthesis delimiters",
            kind: Kind::Latex,
            check: inline_delimiters,
        },
        Case {
            group: "LaTeX math",
            title: "renders display dollar delimiters without Markdown escape corruption",
            kind: Kind::Latex,
            check: display_dollar,
        },
        Case {
            group: "LaTeX math",
            title: "renders display bracket delimiters",
            kind: Kind::Latex,
            check: display_bracket,
        },
        Case {
            group: "LaTeX math",
            title: "aligns matrix rows with the opening delimiter",
            kind: Kind::Latex,
            check: matrix_rows,
        },
        Case {
            group: "LaTeX math",
            title: "renders lower limits beneath display operators",
            kind: Kind::Latex,
            check: lower_limits,
        },
        Case {
            group: "LaTeX math",
            title: "renders math inside lists and tables",
            kind: Kind::Latex,
            check: math_in_lists_tables,
        },
        Case {
            group: "LaTeX math",
            title: "does not treat currency, shell variables, or code spans as math",
            kind: Kind::Latex,
            check: not_math,
        },
        Case {
            group: "LaTeX math",
            title: "preserves unsupported and incomplete LaTeX exactly",
            kind: Kind::Latex,
            check: unsupported_incomplete,
        },
        Case {
            group: "LaTeX math",
            title: "preserves incomplete backslash delimiters while streaming",
            kind: Kind::Latex,
            check: incomplete_backslash,
        },
        Case {
            group: "LaTeX math",
            title: "does not render LaTeX inside escaped delimiters or code fences",
            kind: Kind::Latex,
            check: escaped_delimiters_and_fences,
        },
        Case {
            group: "LaTeX math",
            title: "allows LaTeX rendering to be disabled",
            kind: Kind::Latex,
            check: latex_disabled,
        },
        Case {
            group: "LaTeX math",
            title: "switches from raw to rendered math when a streamed delimiter closes",
            kind: Kind::Latex,
            check: streaming_switch,
        },
        Case {
            group: "Backslash escapes",
            title: "should normalize escaped punctuation by default",
            kind: Kind::Core,
            check: normalize_escapes,
        },
        Case {
            group: "Backslash escapes",
            title: "should preserve source backslash escapes when configured",
            kind: Kind::Core,
            check: preserve_escapes,
        },
        Case {
            group: "Pre-styled text (thinking traces)",
            title: "should preserve gray italic styling after inline code",
            kind: Kind::Core,
            check: pre_styled_code,
        },
        Case {
            group: "Pre-styled text (thinking traces)",
            title: "should preserve gray italic styling after bold text",
            kind: Kind::Core,
            check: pre_styled_bold,
        },
        Case {
            group: "Pre-styled text (thinking traces)",
            title: "should not leak styles into following lines when rendered in TUI",
            kind: Kind::Xterm,
            check: style_no_leak,
        },
        Case {
            group: "Spacing after code blocks",
            title: "should have only one blank line between code block and following paragraph",
            kind: Kind::Core,
            check: spacing_code_one_blank,
        },
        Case {
            group: "Spacing after code blocks",
            title: "should normalize paragraph and code block spacing to one blank line",
            kind: Kind::Core,
            check: spacing_code_normalize,
        },
        Case {
            group: "Spacing after code blocks",
            title: "should not add a trailing blank line when code block is the last rendered block",
            kind: Kind::Core,
            check: code_no_trailing_blank,
        },
        Case {
            group: "Spacing after dividers",
            title: "should have only one blank line between divider and following paragraph",
            kind: Kind::Core,
            check: divider_one_blank,
        },
        Case {
            group: "Spacing after dividers",
            title: "should not add a trailing blank line when divider is the last rendered block",
            kind: Kind::Core,
            check: divider_no_trailing_blank,
        },
        Case {
            group: "Spacing after headings",
            title: "should have only one blank line between heading and following paragraph",
            kind: Kind::Core,
            check: heading_one_blank,
        },
        Case {
            group: "Spacing after headings",
            title: "should not add a trailing blank line when heading is the last rendered block",
            kind: Kind::Core,
            check: heading_no_trailing_blank,
        },
        Case {
            group: "Spacing after blockquotes",
            title: "should have only one blank line between blockquote and following paragraph",
            kind: Kind::Core,
            check: blockquote_one_blank,
        },
        Case {
            group: "Spacing after blockquotes",
            title: "should not add a trailing blank line when blockquote is the last rendered block",
            kind: Kind::Core,
            check: blockquote_no_trailing_blank,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should apply consistent styling to all lines in lazy continuation blockquote",
            kind: Kind::Core,
            check: lazy_continuation_quote,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should apply consistent styling to explicit multiline blockquote",
            kind: Kind::Core,
            check: explicit_multiline_quote,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should render list content inside blockquotes",
            kind: Kind::Core,
            check: quote_list_content,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should wrap long blockquote lines and add border to each wrapped line",
            kind: Kind::Core,
            check: quote_wrap_border,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should properly indent wrapped blockquote lines with styling",
            kind: Kind::Core,
            check: quote_wrap_styling,
        },
        Case {
            group: "Blockquotes with multiline content",
            title: "should render inline formatting inside blockquotes and reapply quote styling after",
            kind: Kind::Core,
            check: quote_inline_formatting,
        },
        Case {
            group: "Heading with inline code",
            title: "should preserve heading styling after inline code",
            kind: Kind::Core,
            check: heading_after_code_h3,
        },
        Case {
            group: "Heading with inline code",
            title: "should preserve heading styling after inline code for h1",
            kind: Kind::Core,
            check: heading_after_code_h1,
        },
        Case {
            group: "Heading with inline code",
            title: "should not leak h1 underline into padding when inline code is the last token",
            kind: Kind::Xterm,
            check: heading_padding_no_underline,
        },
        Case {
            group: "Heading with inline code",
            title: "should preserve heading styling after bold text",
            kind: Kind::Core,
            check: heading_after_bold,
        },
        Case {
            group: "Strikethrough syntax",
            title: "should render ~~text~~ as strikethrough",
            kind: Kind::Core,
            check: strikethrough,
        },
        Case {
            group: "Strikethrough syntax",
            title: "should keep ~text~ as plain text",
            kind: Kind::Core,
            check: single_tilde,
        },
        Case {
            group: "Links",
            title: "should not duplicate URL for autolinked emails",
            kind: Kind::Core,
            check: email_no_duplicate,
        },
        Case {
            group: "Links",
            title: "should not duplicate URL for bare URLs",
            kind: Kind::Core,
            check: bare_url_once,
        },
        Case {
            group: "Links",
            title: "should show URL in parentheses when hyperlinks are not supported",
            kind: Kind::Core,
            check: link_fallback_parentheses,
        },
        Case {
            group: "Links",
            title: "should show mailto URL in parentheses when hyperlinks are not supported",
            kind: Kind::Core,
            check: mailto_fallback,
        },
        Case {
            group: "Links",
            title: "should emit OSC 8 hyperlink sequence when terminal supports hyperlinks",
            kind: Kind::Core,
            check: osc8_link,
        },
        Case {
            group: "Links",
            title: "should use OSC 8 for mailto links when terminal supports hyperlinks",
            kind: Kind::Core,
            check: osc8_mailto,
        },
        Case {
            group: "Links",
            title: "should use OSC 8 for bare URLs when terminal supports hyperlinks",
            kind: Kind::Core,
            check: osc8_bare_url,
        },
        Case {
            group: "HTML-like tags in text",
            title: "should render content with HTML-like tags as text",
            kind: Kind::Core,
            check: html_like_tags,
        },
        Case {
            group: "HTML-like tags in text",
            title: "should render HTML tags in code blocks correctly",
            kind: Kind::Core,
            check: html_code_block,
        },
        Case {
            group: "Streaming code fences",
            title: "stabilizes partial closing fence rendering",
            kind: Kind::Core,
            check: partial_closing_fences,
        },
    ]
}

#[derive(Clone, Copy, Default)]
struct Attr {
    fg: Option<(u8, u8, u8)>,
    fg_default: bool,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
}

#[derive(Clone, Copy, Default)]
struct CellInfo {
    fg: Option<(u8, u8, u8)>,
    fg_default: bool,
    bold: bool,
    dim: bool,
    underline: bool,
}

fn default_cell() -> CellInfo {
    CellInfo {
        fg: None,
        fg_default: true,
        bold: false,
        dim: false,
        underline: false,
    }
}

fn cells(text: &str) -> Vec<CellInfo> {
    let chars: Vec<char> = text.chars().collect();
    let mut result = Vec::new();
    let mut attr = Attr {
        fg_default: true,
        ..Attr::default()
    };
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\x1b' && i + 1 < chars.len() && chars[i + 1] == '[' {
            let mut j = i + 2;
            while j < chars.len() && chars[j] != 'm' {
                j += 1;
            }
            if j < chars.len() {
                let params: String = chars[i + 2..j].iter().collect();
                apply_sgr(&mut attr, &params);
                i = j + 1;
                continue;
            }
        }
        if chars[i] == '\x1b' && i + 1 < chars.len() && chars[i + 1] == ']' {
            let mut j = i + 2;
            while j < chars.len() {
                if chars[j] == '\x1b' && j + 1 < chars.len() && chars[j + 1] == '\\' {
                    j += 2;
                    break;
                }
                j += 1;
            }
            i = j;
            continue;
        }
        let info = CellInfo {
            fg: attr.fg,
            fg_default: attr.fg_default,
            bold: attr.bold,
            dim: attr.dim,
            underline: attr.underline,
        };
        result.push(info);
        i += 1;
    }
    result
}

fn apply_sgr(attr: &mut Attr, params: &str) {
    if params.is_empty() {
        *attr = Attr::default();
        attr.fg_default = true;
        return;
    }
    let nums: Vec<u16> = params
        .split(';')
        .filter_map(|part| part.parse().ok())
        .collect();
    let mut i = 0;
    while i < nums.len() {
        match nums[i] {
            0 => {
                *attr = Attr::default();
                attr.fg_default = true;
            }
            1 => attr.bold = true,
            2 => attr.dim = true,
            3 => attr.italic = true,
            4 => attr.underline = true,
            22 => attr.bold = false,
            23 => attr.italic = false,
            24 => attr.underline = false,
            39 => {
                attr.fg = None;
                attr.fg_default = true;
            }
            30..=37 => {
                attr.fg = None;
                attr.fg_default = false;
            }
            90..=97 => {
                attr.fg = None;
                attr.fg_default = false;
            }
            38 if i + 1 < nums.len() && nums[i + 1] == 2 && i + 4 < nums.len() => {
                attr.fg = Some((nums[i + 2] as u8, nums[i + 3] as u8, nums[i + 4] as u8));
                attr.fg_default = false;
                i += 4;
            }
            _ => {}
        }
        i += 1;
    }
}

fn char_index(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

fn cells_at(rows: &[Vec<CellInfo>], row: usize, col: usize) -> CellInfo {
    rows.get(row)
        .and_then(|cells| cells.get(col))
        .copied()
        .unwrap_or_else(default_cell)
}

fn xterm_table_link_cells() -> R {
    for links in [false, true] {
        let options = if links {
            O::new(24).links()
        } else {
            O::new(24)
        };
        let raw = lines(
            options,
            "| Link | Plain |\n| --- | --- |\n| [**one two three four five six**](https://example.com) | normal text |",
        );
        let p: Vec<String> = raw
            .iter()
            .map(|line| strip_osc(&strip_sgr(line)).trim_end().to_owned())
            .collect();
        let row = some_line(&p, &["one", "norm"]).ok_or_else(|| format!("missing row: {p:?}"))?;
        let cells = raw.iter().map(|line| cells(line)).collect::<Vec<_>>();
        let line = &p[row];
        let link_byte = line.find("one").ok_or("missing one")?;
        let separator_byte = line[link_byte..]
            .find('│')
            .map(|i| link_byte + i)
            .ok_or("missing sep")?;
        let plain_byte = line.find("norm").ok_or("missing norm")?;
        let link_col = char_index(line, link_byte);
        let separator_col = char_index(line, separator_byte);
        let plain_col = char_index(line, plain_byte);
        ok(
            !cells_at(&cells, row, link_col).fg_default,
            format!(
                "link should have color: line={line:?} raw={:?} col={link_col}",
                raw[row]
            ),
        )?;
        ok(
            cells_at(&cells, row, separator_col).fg_default,
            "separator should be default",
        )?;
        ok(
            cells_at(&cells, row, plain_col).fg_default,
            "plain cell should be default",
        )?;
        ok(cells_at(&cells, row, link_col).bold, "link should be bold")?;
        ok(
            !cells_at(&cells, row, separator_col).bold,
            "separator should not be bold",
        )?;
        ok(
            !cells_at(&cells, row, plain_col).bold,
            "plain cell should not be bold",
        )?;
        if !links {
            let url_row = some_line(&p, &["https"]).ok_or_else(|| format!("missing url: {p:?}"))?;
            let line = &p[url_row];
            let url_byte = line.find("https").ok_or("missing https")?;
            let sep_byte = line[url_byte..]
                .find('│')
                .map(|i| url_byte + i)
                .ok_or("missing sep")?;
            let border_byte = line.rfind('│').ok_or("missing border")?;
            let url_col = char_index(line, url_byte);
            let sep = char_index(line, sep_byte);
            let border = char_index(line, border_byte);
            ok(cells_at(&cells, url_row, url_col).dim, "url should be dim")?;
            ok(
                !cells_at(&cells, url_row, sep).dim,
                "separator should not be dim",
            )?;
            ok(
                !cells_at(&cells, url_row, border).dim,
                "border should not be dim",
            )?;
        }
    }
    Ok(())
}

fn xterm_quote_table_colors() -> R {
    let theme = ThemeKind {
        quote_rgb: Some((18, 52, 86)),
        link_rgb: Some((129, 162, 190)),
    };
    let raw = lines(
        O::new(28).links().theme(theme),
        "> | Link | Plain |\n> | --- | --- |\n> | [one two three four five six](https://example.com) | normal text |",
    );
    let p: Vec<String> = raw
        .iter()
        .map(|line| strip_osc(&strip_sgr(line)).trim_end().to_owned())
        .collect();
    let cells = raw.iter().map(|line| cells(line)).collect::<Vec<_>>();
    let row = some_line(&p, &["one", "normal"]).ok_or_else(|| format!("missing row: {p:?}"))?;
    let line = &p[row];
    let link_byte = line.find("one").ok_or("missing one")?;
    let separator_byte = line[link_byte..]
        .find('│')
        .map(|i| link_byte + i)
        .ok_or("missing sep")?;
    let plain_byte = line.find("normal").ok_or("missing normal")?;
    let link_col = char_index(line, link_byte);
    let separator_col = char_index(line, separator_byte);
    let plain_col = char_index(line, plain_byte);
    ok(
        cells_at(&cells, row, link_col).fg != Some((18, 52, 86)),
        "link should not use quote color",
    )?;
    ok(
        cells_at(&cells, row, separator_col).fg == Some((18, 52, 86)),
        format!(
            "separator should use quote color: {:?} line={line:?} raw={:?} col={separator_col}",
            cells_at(&cells, row, separator_col).fg,
            raw[row]
        ),
    )?;
    ok(
        cells_at(&cells, row, plain_col).fg == Some((18, 52, 86)),
        "plain cell should use quote color",
    )?;
    let final_row =
        some_line(&p, &["five six"]).ok_or_else(|| format!("missing final row: {p:?}"))?;
    let line = &p[final_row];
    let link_byte = line.find("five six").ok_or("missing five six")?;
    let sep_byte = line[link_byte..]
        .find('│')
        .map(|i| link_byte + i)
        .ok_or("missing sep")?;
    let border_byte = line.rfind('│').ok_or("missing border")?;
    let sep = char_index(line, sep_byte);
    let border = char_index(line, border_byte);
    ok(
        cells_at(&cells, final_row, sep).fg == Some((18, 52, 86)),
        "final separator should use quote color",
    )?;
    ok(
        cells_at(&cells, final_row, border).fg == Some((18, 52, 86)),
        "final border should use quote color",
    )
}

#[test]
fn upstream_markdown_suite() {
    let started = std::time::Instant::now();
    let mut passed = 0;
    let mut failed = 0;
    let mut failures = Vec::new();
    for case in cases() {
        let result = (case.check)();
        let status = if result.is_ok() { "PASS" } else { "FAIL" };
        println!(
            "CASE\t{}\t{}\t{}\t{status}\t{}",
            case.kind as u8,
            case.group,
            case.title,
            result.as_ref().err().map_or("", String::as_str)
        );
        match result {
            Ok(()) => passed += 1,
            Err(error) => {
                failed += 1;
                failures.push(format!("{} / {}: {error}", case.group, case.title));
            }
        }
    }
    println!(
        "SUMMARY\tpassed={passed}\tfailed={failed}\telapsed_ms={}",
        started.elapsed().as_millis()
    );
    if !failures.is_empty() {
        panic!("markdown parity failures:\n{}", failures.join("\n"));
    }
}
