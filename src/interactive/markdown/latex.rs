//! Small LaTeX-to-Unicode renderer for the constructs used in terminal
//! messages. Unsupported syntax returns `None`, which makes the caller print
//! the original source instead of a partial formula.
use unicode_width::UnicodeWidthStr;

const NEGATIVE_SPACE: char = '\u{0}';
const OPERATOR_END: &str = "\u{f0005}";
const MARKER_START: char = '\u{f0000}';
const MAX_MATRIX_CELLS: usize = 4096;
const MAX_MATRIX_SIZE: usize = 1 << 16;
const MARKER_END: char = '\u{f0001}';
const PROTECTED_SPACE: char = '\u{f0002}';
/// Recursion limit for groups, commands and environments. It also bounds how
/// deep the layout node tree can get. Deeper input is printed as source.
const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug)]
enum Node {
    Fraction {
        numerator: String,
        denominator: String,
    },
    Operator {
        operator: String,
        lower: Option<String>,
        upper: Option<String>,
    },
    Script {
        lower: Option<String>,
        upper: Option<String>,
    },
    Matrix {
        lines: Vec<String>,
        baseline: usize,
    },
}

#[derive(Clone, Debug, Default)]
struct Layout {
    lines: Vec<String>,
    width: usize,
    baseline: usize,
}

// Symbol and command tables follow Pi 1.0.0 packages/tui/src/latex.ts (MIT).
fn symbol(command: &str) -> Option<&'static str> {
    Some(match command {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "varkappa" => "ϰ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "div" => "÷",
        "cdot" => "·",
        "ast" => "∗",
        "star" => "⋆",
        "circ" => "∘",
        "bullet" => "•",
        "oplus" => "⊕",
        "ominus" => "⊖",
        "otimes" => "⊗",
        "oslash" => "⊘",
        "odot" => "⊙",
        "bigcirc" => "○",
        "dagger" => "†",
        "ddagger" => "‡",
        "amalg" => "⨿",
        "uplus" => "⊎",
        "sqcap" => "⊓",
        "sqcup" => "⊔",
        "bowtie" | "Join" => "⋈",
        "ltimes" => "⋉",
        "rtimes" => "⋊",
        "leftouterjoin" => "⟕",
        "rightouterjoin" => "⟖",
        "fullouterjoin" => "⟗",
        "triangleleft" => "◁",
        "triangleright" => "▷",
        "wr" => "≀",
        "cap" => "∩",
        "cup" => "∪",
        "bigcap" => "⋂",
        "bigcup" => "⋃",
        "bigwedge" => "⋀",
        "bigvee" => "⋁",
        "bigsqcup" => "⨆",
        "biguplus" => "⨄",
        "bigoplus" => "⨁",
        "bigotimes" => "⨂",
        "bigodot" => "⨀",
        "setminus" => "∖",
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "sqsubset" => "⊏",
        "sqsupset" => "⊐",
        "sqsubseteq" => "⊑",
        "sqsupseteq" => "⊒",
        "prec" => "≺",
        "preceq" => "≼",
        "succ" => "≻",
        "succeq" => "≽",
        "ll" => "≪",
        "gg" => "≫",
        "le" | "leq" | "leqslant" => "≤",
        "ge" | "geq" | "geqslant" => "≥",
        "ne" | "neq" => "≠",
        "equiv" => "≡",
        "approx" => "≈",
        "sim" => "∼",
        "simeq" => "≃",
        "cong" => "≅",
        "asymp" => "≍",
        "doteq" => "≐",
        "propto" => "∝",
        "parallel" => "∥",
        "perp" | "bot" => "⊥",
        "mid" => "∣",
        "vdash" => "⊢",
        "dashv" => "⊣",
        "models" => "⊨",
        "Vdash" => "⊩",
        "Vvdash" => "⊪",
        "nvdash" => "⊬",
        "nvDash" => "⊭",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "neg" => "¬",
        "land" | "wedge" => "∧",
        "lor" | "vee" => "∨",
        "to" | "rightarrow" | "longrightarrow" => "→",
        "leftarrow" | "longleftarrow" | "gets" => "←",
        "leftrightarrow" | "longleftrightarrow" => "↔",
        "hookleftarrow" => "↩",
        "hookrightarrow" => "↪",
        "twoheadleftarrow" => "↞",
        "twoheadrightarrow" => "↠",
        "leftharpoonup" => "↼",
        "leftharpoondown" => "↽",
        "rightharpoonup" => "⇀",
        "rightharpoondown" => "⇁",
        "rightleftharpoons" => "⇌",
        "leftrightharpoons" => "⇋",
        "nearrow" => "↗",
        "searrow" => "↘",
        "swarrow" => "↙",
        "nwarrow" => "↖",
        "rightsquigarrow" | "leadsto" => "⇝",
        "Rightarrow" | "Longrightarrow" | "implies" => "⇒",
        "Leftarrow" | "Longleftarrow" => "⇐",
        "Leftrightarrow" | "Longleftrightarrow" | "iff" => "⇔",
        "mapsto" | "longmapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "partial" => "∂",
        "nabla" => "∇",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "infty" => "∞",
        "emptyset" | "varnothing" => "∅",
        "angle" => "∠",
        "therefore" => "∴",
        "because" => "∵",
        "aleph" => "ℵ",
        "beth" => "ℶ",
        "gimel" => "ℷ",
        "daleth" => "ℸ",
        "top" => "⊤",
        "triangle" => "△",
        "square" => "□",
        "lozenge" => "◊",
        "checkmark" => "✓",
        "complement" => "∁",
        "wp" => "℘",
        "prime" => "′",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "ell" => "ℓ",
        "hbar" => "ℏ",
        "Im" => "ℑ",
        "Re" => "ℜ",
        "langle" => "⟨",
        "rangle" => "⟩",
        "vert" | "lvert" | "rvert" => "|",
        "Vert" | "lVert" | "rVert" => "‖",
        "lbrace" => "{",
        "rbrace" => "}",
        "backslash" => "\\",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "colon" => ":",
        _ => return None,
    })
}

fn negated(command: &str) -> Option<&'static str> {
    Some(match command {
        "<" => "≮",
        ">" => "≯",
        "=" => "≠",
        "∈" => "∉",
        "∋" => "∌",
        "∣" => "∤",
        "∥" => "∦",
        "∼" => "≁",
        "≃" => "≄",
        "≅" => "≇",
        "≈" => "≉",
        "≡" => "≢",
        "≤" => "≰",
        "≥" => "≱",
        "≺" => "⊀",
        "≻" => "⊁",
        "⊂" => "⊄",
        "⊃" => "⊅",
        "⊆" => "⊈",
        "⊇" => "⊉",
        "⊢" => "⊬",
        "⊨" => "⊭",
        "↔" => "↮",
        "←" => "↚",
        "→" => "↛",
        "⇒" => "⇏",
        "⇐" => "⇍",
        "⇔" => "⇎",
        "≼" => "⋠",
        "≽" => "⋡",
        _ => return None,
    })
}

fn accent(command: &str) -> Option<&'static str> {
    Some(match command {
        "acute" => "́",
        "bar" | "overline" => "̅",
        "breve" => "̆",
        "check" => "̌",
        "ddot" => "̈",
        "dot" => "̇",
        "grave" => "̀",
        "hat" | "widehat" => "̂",
        "mathring" => "̊",
        "overleftarrow" => "⃖",
        "overleftrightarrow" => "⃡",
        "overrightarrow" | "vec" => "⃗",
        "tilde" | "widetilde" => "̃",
        "underline" => "̲",
        _ => return None,
    })
}

fn is_relation(command: &str) -> bool {
    matches!(
        command,
        "Leftarrow"
            | "Leftrightarrow"
            | "Longleftarrow"
            | "Longleftrightarrow"
            | "Longrightarrow"
            | "Rightarrow"
            | "Join"
            | "Vdash"
            | "Vvdash"
            | "approx"
            | "asymp"
            | "bowtie"
            | "cong"
            | "dashv"
            | "fullouterjoin"
            | "doteq"
            | "downarrow"
            | "equiv"
            | "ge"
            | "geq"
            | "geqslant"
            | "gets"
            | "gg"
            | "hookleftarrow"
            | "hookrightarrow"
            | "iff"
            | "implies"
            | "in"
            | "leadsto"
            | "le"
            | "leftarrow"
            | "leftharpoondown"
            | "leftharpoonup"
            | "leftrightarrow"
            | "leftrightharpoons"
            | "leftouterjoin"
            | "leq"
            | "leqslant"
            | "ll"
            | "longleftarrow"
            | "longleftrightarrow"
            | "longmapsto"
            | "longrightarrow"
            | "ltimes"
            | "mapsto"
            | "mid"
            | "models"
            | "ne"
            | "nearrow"
            | "neq"
            | "ni"
            | "notin"
            | "nvdash"
            | "nvDash"
            | "nwarrow"
            | "parallel"
            | "perp"
            | "prec"
            | "preceq"
            | "propto"
            | "rightharpoondown"
            | "rightharpoonup"
            | "rightleftharpoons"
            | "rightouterjoin"
            | "rightarrow"
            | "rightsquigarrow"
            | "rtimes"
            | "searrow"
            | "sim"
            | "simeq"
            | "sqsubset"
            | "sqsubseteq"
            | "sqsupset"
            | "sqsupseteq"
            | "subset"
            | "subseteq"
            | "succ"
            | "succeq"
            | "supset"
            | "supseteq"
            | "swarrow"
            | "to"
            | "triangleleft"
            | "triangleright"
            | "twoheadleftarrow"
            | "twoheadrightarrow"
            | "uparrow"
            | "vdash"
    )
}

fn is_named_operator(command: &str) -> bool {
    matches!(
        command,
        "arccos"
            | "arcsin"
            | "arctan"
            | "arg"
            | "cos"
            | "cosh"
            | "cot"
            | "coth"
            | "csc"
            | "deg"
            | "det"
            | "dim"
            | "exp"
            | "gcd"
            | "hom"
            | "inf"
            | "ker"
            | "lg"
            | "liminf"
            | "limsup"
            | "ln"
            | "log"
            | "max"
            | "min"
            | "Pr"
            | "sec"
            | "sin"
            | "sinh"
            | "sup"
            | "tan"
            | "tanh"
    )
}

fn is_limit_operator(command: &str) -> bool {
    matches!(
        command,
        "argmax"
            | "argmin"
            | "inf"
            | "injlim"
            | "lim"
            | "liminf"
            | "limsup"
            | "max"
            | "min"
            | "projlim"
            | "sup"
    )
}

fn is_display_limit_symbol(command: &str) -> bool {
    matches!(
        command,
        "bigcap"
            | "bigcup"
            | "bigodot"
            | "bigoplus"
            | "bigotimes"
            | "bigsqcup"
            | "biguplus"
            | "bigvee"
            | "bigwedge"
            | "coprod"
            | "int"
            | "iint"
            | "iiint"
            | "oint"
            | "prod"
            | "sum"
    )
}

fn is_spacing(command: &str) -> bool {
    matches!(
        command,
        "," | ":"
            | ";"
            | " "
            | ">"
            | "enspace"
            | "enskip"
            | "medspace"
            | "quad"
            | "qquad"
            | "thickspace"
            | "thinspace"
    )
}

fn is_negative_spacing(command: &str) -> bool {
    matches!(
        command,
        "!" | "negmedspace" | "negthickspace" | "negthinspace"
    )
}

fn is_font_switch(command: &str) -> bool {
    matches!(command, "bf" | "cal" | "it" | "rm" | "sf" | "sl" | "tt")
}

fn is_ignored(command: &str) -> bool {
    matches!(
        command,
        "displaystyle" | "limits" | "nolimits" | "scriptstyle" | "scriptscriptstyle" | "textstyle"
    )
}

fn is_size(command: &str) -> bool {
    matches!(
        command,
        "big"
            | "Big"
            | "bigg"
            | "Bigg"
            | "bigl"
            | "Bigl"
            | "biggl"
            | "Biggl"
            | "bigr"
            | "Bigr"
            | "biggr"
            | "Biggr"
    )
}

fn is_plain_wrapper(command: &str) -> bool {
    matches!(
        command,
        "emph"
            | "mathcal"
            | "mathbf"
            | "mathfrak"
            | "mathit"
            | "mathrm"
            | "mathnormal"
            | "mathscr"
            | "mathsf"
            | "mathtt"
            | "mathup"
            | "mbox"
            | "overbrace"
            | "pmb"
            | "smash"
            | "substack"
            | "text"
            | "textbf"
            | "textit"
            | "textmd"
            | "textnormal"
            | "textrm"
            | "textsc"
            | "textsf"
            | "textsl"
            | "texttt"
            | "textup"
            | "underbrace"
            | "bm"
            | "boldsymbol"
    )
}

fn blackboard(c: char) -> char {
    match c {
        'C' => 'ℂ',
        'H' => 'ℍ',
        'N' => 'ℕ',
        'P' => 'ℙ',
        'Q' => 'ℚ',
        'R' => 'ℝ',
        'Z' => 'ℤ',
        _ => c,
    }
}

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'a' => 'ᵃ',
        'b' => 'ᵇ',
        'c' => 'ᶜ',
        'd' => 'ᵈ',
        'e' => 'ᵉ',
        'f' => 'ᶠ',
        'g' => 'ᵍ',
        'h' => 'ʰ',
        'i' => 'ⁱ',
        'j' => 'ʲ',
        'k' => 'ᵏ',
        'l' => 'ˡ',
        'm' => 'ᵐ',
        'n' => 'ⁿ',
        'o' => 'ᵒ',
        'p' => 'ᵖ',
        'r' => 'ʳ',
        's' => 'ˢ',
        't' => 'ᵗ',
        'u' => 'ᵘ',
        'v' => 'ᵛ',
        'w' => 'ʷ',
        'x' => 'ˣ',
        'y' => 'ʸ',
        'z' => 'ᶻ',
        _ => return None,
    })
}

fn subscript(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'h' => 'ₕ',
        'i' => 'ᵢ',
        'j' => 'ⱼ',
        'k' => 'ₖ',
        'l' => 'ₗ',
        'm' => 'ₘ',
        'n' => 'ₙ',
        'o' => 'ₒ',
        'p' => 'ₚ',
        'r' => 'ᵣ',
        's' => 'ₛ',
        't' => 'ₜ',
        'u' => 'ᵤ',
        'v' => 'ᵥ',
        'x' => 'ₓ',
        _ => return None,
    })
}

fn normalize_script(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '=' | '+' | '-') {
            out.truncate(out.trim_end().len());
            while chars.peek().is_some_and(|c| c.is_whitespace()) {
                chars.next();
            }
        }
        out.push(c);
    }
    out
}

fn unicode_script(value: &str, sup: bool) -> Option<String> {
    let value = normalize_script(value);
    value
        .chars()
        .map(|c| if sup { superscript(c) } else { subscript(c) })
        .collect()
}

fn format_script(value: &str, sup: bool) -> String {
    let value = normalize_script(value);
    if let Some(unicode) = unicode_script(&value, sup) {
        return unicode;
    }
    let prefix = if sup { '^' } else { '_' };
    let chars: Vec<_> = value.chars().collect();
    if chars.len() == 1 || (!sup && value.chars().all(|c| c.is_ascii_alphabetic())) {
        format!("{prefix}{value}")
    } else {
        format!("{prefix}({value})")
    }
}

fn simple(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '.')
}

fn format_fraction(numerator: &str, denominator: &str) -> String {
    let numerator = numerator.trim();
    let denominator = denominator.trim();
    let simple_denominator = denominator.chars().all(|c| c.is_ascii_digit() || c == '.')
        || denominator.chars().count() == 1;
    format!(
        "{}/{}",
        if simple(numerator) {
            numerator.to_owned()
        } else {
            format!("({numerator})")
        },
        if simple_denominator {
            denominator.to_owned()
        } else {
            format!("({denominator})")
        }
    )
}

fn normalize_output(value: &str) -> String {
    let mut spaced = String::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{f0004}' => {
                if spaced.chars().next_back().is_some_and(|c| {
                    c.is_alphanumeric() || matches!(c, ')' | ']' | '}' | MARKER_END)
                }) {
                    spaced.push(' ');
                }
            }
            '\u{f0005}' => {
                if chars
                    .peek()
                    .is_some_and(|&c| c.is_alphanumeric() || matches!(c, '√' | MARKER_START))
                {
                    spaced.push(' ');
                }
            }
            _ => spaced.push(c),
        }
    }
    let mut lines = Vec::new();
    for line in spaced.split('\n') {
        let mut collapsed = String::new();
        let mut space = false;
        for c in line.chars() {
            if c == ' ' || c == '\t' {
                space = true;
            } else {
                if space && !collapsed.is_empty() {
                    collapsed.push(' ');
                }
                space = false;
                collapsed.push(c);
            }
        }
        lines.push(collapsed.trim().to_owned());
    }
    let last = lines.len().saturating_sub(1);
    let lines: Vec<_> = lines
        .into_iter()
        .enumerate()
        .filter(|(index, line)| !line.is_empty() || (*index > 0 && *index < last))
        .map(|(_, line)| line)
        .collect();
    lines.join("\n").trim().to_owned()
}

fn visible_width(text: &str) -> usize {
    text.width()
}

fn pad_line(line: &str, width: usize, centered: bool) -> String {
    let padding = width.saturating_sub(visible_width(line));
    let left = if centered { padding / 2 } else { 0 };
    format!("{}{line}{}", " ".repeat(left), " ".repeat(padding - left))
}

fn join_layouts(layouts: &[Layout]) -> Layout {
    if layouts.is_empty() {
        return Layout {
            lines: vec![String::new()],
            ..Layout::default()
        };
    }
    let baseline = layouts.iter().map(|l| l.baseline).max().unwrap_or(0);
    let below = layouts
        .iter()
        .map(|l| l.lines.len().saturating_sub(l.baseline + 1))
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    for row in 0..=baseline + below {
        let mut line = String::new();
        for layout in layouts {
            let source = row as isize - baseline as isize + layout.baseline as isize;
            if source >= 0 && (source as usize) < layout.lines.len() {
                line.push_str(&pad_line(
                    &layout.lines[source as usize],
                    layout.width,
                    false,
                ));
            } else {
                line.push_str(&" ".repeat(layout.width));
            }
        }
        lines.push(line.trim_end().to_owned());
    }
    Layout {
        lines,
        width: layouts.iter().map(|l| l.width).sum(),
        baseline,
    }
}

fn node_layout(node: &Node, nodes: &[Node]) -> Layout {
    match node {
        Node::Fraction {
            numerator,
            denominator,
        } => {
            let numerator = render_layout(numerator, nodes);
            let denominator = render_layout(denominator, nodes);
            let content = numerator.width.max(denominator.width).max(1);
            let width = content + 2;
            let mut lines: Vec<_> = numerator
                .lines
                .iter()
                .map(|line| pad_line(line, width, true))
                .collect();
            lines.push(format!(" {} ", "─".repeat(content)));
            lines.extend(
                denominator
                    .lines
                    .iter()
                    .map(|line| pad_line(line, width, true)),
            );
            Layout {
                lines,
                width,
                baseline: numerator.lines.len(),
            }
        }
        Node::Operator {
            operator,
            lower,
            upper,
        } => {
            // A limit may hold its own script or matrix.
            let upper = upper.as_deref().map(|value| render_layout(value, nodes));
            let lower = lower.as_deref().map(|value| render_layout(value, nodes));
            let content = upper
                .iter()
                .chain(&lower)
                .map(|part| part.width)
                .fold(visible_width(operator), usize::max);
            let mut lines = upper.map(|layout| layout.lines).unwrap_or_default();
            let baseline = lines.len();
            lines.push(operator.clone());
            lines.extend(lower.into_iter().flat_map(|layout| layout.lines));
            Layout {
                lines: lines
                    .iter()
                    .map(|line| format!("{} ", pad_line(line, content, true)))
                    .collect(),
                width: content + 1,
                baseline,
            }
        }
        Node::Script { lower, upper } => {
            let upper = upper.as_deref().map(|value| render_layout(value, nodes));
            let lower = lower.as_deref().map(|value| render_layout(value, nodes));
            let width = upper
                .iter()
                .chain(&lower)
                .map(|part| part.width)
                .max()
                .unwrap_or(0);
            let mut lines = upper.map(|layout| layout.lines).unwrap_or_default();
            let baseline = lines.len();
            lines.push(String::new());
            if let Some(lower) = lower {
                lines.extend(lower.lines);
            }
            let lines = lines
                .into_iter()
                .map(|line| pad_line(&line, width, false))
                .collect();
            Layout {
                lines,
                baseline,
                width,
            }
        }
        Node::Matrix { lines, baseline } => {
            let width = lines
                .iter()
                .map(|line| visible_width(line))
                .max()
                .unwrap_or(0);
            Layout {
                lines: lines
                    .iter()
                    .map(|line| pad_line(line, width, false))
                    .collect(),
                width,
                baseline: *baseline,
            }
        }
    }
}

fn render_layout(source: &str, nodes: &[Node]) -> Layout {
    let mut rendered = Vec::new();
    let mut first_baseline = 0;
    for source_line in source.split('\n') {
        let mut layouts = Vec::new();
        let mut position = 0;
        let mut previous: Option<&Node> = None;
        while let Some(start) = source_line[position..].find(MARKER_START) {
            let start = position + start;
            let Some(end_rel) = source_line[start + MARKER_START.len_utf8()..].find(MARKER_END)
            else {
                break;
            };
            let end = start + MARKER_START.len_utf8() + end_rel;
            let index: usize = source_line[start + MARKER_START.len_utf8()..end]
                .parse()
                .unwrap_or(usize::MAX);
            if start > position {
                let sliced = &source_line[position..start];
                let mut text = if previous.is_some() {
                    sliced.trim_start()
                } else {
                    sliced
                }
                .trim_end()
                .to_owned();
                let preserve_leading = matches!(previous, Some(Node::Matrix { .. }))
                    && sliced.starts_with(char::is_whitespace);
                let preserve_trailing = matches!(nodes.get(index), Some(Node::Matrix { .. }))
                    && sliced.ends_with(char::is_whitespace);
                if !text.is_empty() {
                    if preserve_leading {
                        text.insert(0, ' ');
                    }
                    if preserve_trailing {
                        text.push(' ');
                    }
                } else if preserve_leading || preserve_trailing {
                    text.push(' ');
                }
                layouts.push(Layout {
                    lines: vec![text.clone()],
                    width: visible_width(&text),
                    baseline: 0,
                });
            }
            if let Some(node) = nodes.get(index) {
                layouts.push(node_layout(node, nodes));
                previous = Some(node);
            }
            position = end + MARKER_END.len_utf8();
        }
        if position < source_line.len() {
            let sliced = &source_line[position..];
            let text = if previous.is_some() {
                sliced.trim_start()
            } else {
                sliced
            };
            let text = if matches!(previous, Some(Node::Matrix { .. }))
                && sliced.starts_with(char::is_whitespace)
            {
                format!(" {text}")
            } else {
                text.to_owned()
            };
            layouts.push(Layout {
                width: visible_width(&text),
                lines: vec![text],
                baseline: 0,
            });
        }
        let line_layout = join_layouts(&layouts);
        if rendered.is_empty() {
            first_baseline = line_layout.baseline;
        }
        rendered.extend(line_layout.lines);
    }
    Layout {
        width: rendered
            .iter()
            .map(|line| visible_width(line))
            .max()
            .unwrap_or(0),
        lines: rendered,
        baseline: first_baseline,
    }
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
    nodes: &'a mut Vec<Node>,
    display: bool,
    supported: bool,
    stack_fractions: bool,
    script_depth: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str, nodes: &'a mut Vec<Node>, display: bool) -> Self {
        Self {
            source,
            position: 0,
            nodes,
            display,
            supported: true,
            stack_fractions: true,
            script_depth: 0,
            depth: 0,
        }
    }

    fn parse(&mut self) -> Option<String> {
        let rendered = self.parse_sequence(None);
        (self.supported && self.position == self.source.len()).then_some(rendered)
    }

    fn peek(&self) -> Option<char> {
        self.source[self.position..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.position += c.len_utf8();
        Some(c)
    }

    /// Run one recursive step, or give up on the whole source past `MAX_DEPTH`.
    fn descend(&mut self, step: impl FnOnce(&mut Self) -> String) -> String {
        if self.depth >= MAX_DEPTH {
            self.supported = false;
            // Consume the rest so that no caller loops on the same input.
            self.position = self.source.len();
            return String::new();
        }
        self.depth += 1;
        let value = step(self);
        self.depth -= 1;
        value
    }

    fn parse_sequence(&mut self, end: Option<char>) -> String {
        self.descend(|parser| parser.sequence(end))
    }

    fn sequence(&mut self, end: Option<char>) -> String {
        let mut result = String::new();
        while let Some(character) = self.peek() {
            if end == Some(character) {
                self.bump();
                return result;
            }
            if character == '}' {
                self.supported = false;
                return result;
            }
            if character == '{' {
                self.bump();
                result.push_str(&self.parse_sequence(Some('}')));
                continue;
            }
            if character == '\\' {
                let command = self.parse_command();
                if command == NEGATIVE_SPACE.to_string() {
                    while result.ends_with(' ') {
                        result.pop();
                    }
                    if result.ends_with(OPERATOR_END) {
                        result.truncate(result.len() - OPERATOR_END.len());
                    }
                } else {
                    result.push_str(&command);
                }
                continue;
            }
            if character == '^' || character == '_' {
                self.bump();
                result = result.trim_end().to_owned();
                let script = self.parse_scripts(character);
                if result.ends_with(OPERATOR_END) {
                    result.truncate(result.len() - OPERATOR_END.len());
                    result.push_str(&script);
                    result.push_str(OPERATOR_END);
                } else {
                    result.push_str(&script);
                }
                continue;
            }
            if character.is_whitespace() {
                while self.peek().is_some_and(char::is_whitespace) {
                    self.bump();
                }
                result.push(' ');
                continue;
            }
            if matches!(character, '=' | '<' | '>') {
                result = result.trim_end().to_owned();
                result.push(' ');
                result.push(character);
                result.push(' ');
                self.bump();
                continue;
            }
            if character == '&' {
                self.bump();
                continue;
            }
            if character == '~' {
                self.bump();
                result.push(' ');
                continue;
            }
            if character == '.'
                && let Some((_, digits)) = result
                    .strip_suffix(MARKER_END)
                    .and_then(|s| s.rsplit_once(MARKER_START))
                && let Ok(index) = digits.parse::<usize>()
                && let Some(Node::Matrix { lines, .. }) = self.nodes.get_mut(index)
            {
                if let Some(line) = lines.last_mut() {
                    line.push('.');
                }
                self.bump();
                continue;
            }
            result.push(character);
            self.bump();
        }
        if end.is_some() {
            self.supported = false;
        }
        result
    }

    fn parse_scripts(&mut self, initial: char) -> String {
        let mut sub = None;
        let mut sup = None;
        let mut order = Vec::new();
        let mut parse = |this: &mut Self, marker: char| {
            this.script_depth += 1;
            let value = this.parse_required_argument(false);
            this.script_depth -= 1;
            if marker == '_' {
                sub = Some(value);
            } else {
                sup = Some(value);
            }
            order.push(marker);
        };
        parse(self, initial);
        let mut next = self.position;
        while self.source[next..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
        {
            next += self.source[next..].chars().next().unwrap().len_utf8();
        }
        if let Some(marker) = self.source[next..].chars().next()
            && (marker == '^' || marker == '_')
            && marker != initial
        {
            self.position = next + marker.len_utf8();
            parse(self, marker);
        }
        let layout_allowed = sub.iter().chain(&sup).all(|v| {
            !v.contains('/')
                && (v.contains(MARKER_START)
                    || v.chars().count() <= 1
                    || v.chars()
                        .any(|c| c.is_ascii_uppercase() || matches!(c, '*' | '∗')))
        });
        if self.display
            && layout_allowed
            && (self.script_depth > 0
                || sub
                    .as_ref()
                    .is_some_and(|v| unicode_script(v, false).is_none())
                || sup
                    .as_ref()
                    .is_some_and(|v| unicode_script(v, true).is_none()))
        {
            let index = self.nodes.len();
            self.nodes.push(Node::Script {
                lower: sub.as_deref().map(normalize_output),
                upper: sup.as_deref().map(normalize_output),
            });
            return format!("{MARKER_START}{index}{MARKER_END}");
        }
        order
            .into_iter()
            .map(|marker| {
                if marker == '_' {
                    format_script(sub.as_deref().unwrap_or(""), false)
                } else {
                    format_script(sup.as_deref().unwrap_or(""), true)
                }
            })
            .collect()
    }

    fn parse_command(&mut self) -> String {
        self.descend(Self::command)
    }

    fn command(&mut self) -> String {
        self.bump();
        let Some(first) = self.peek() else {
            self.supported = false;
            return String::new();
        };
        let command = if first == '\n' || first == '\r' {
            self.bump();
            if first == '\r' && self.peek() == Some('\n') {
                self.bump();
            }
            return " ".to_owned();
        } else if first.is_ascii_alphabetic() {
            let start = self.position;
            while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                self.bump();
            }
            self.source[start..self.position].to_owned()
        } else {
            self.bump();
            first.to_string()
        };

        if command == "\\" {
            return "\n".to_owned();
        }
        if is_spacing(&command) {
            return " ".to_owned();
        }
        if is_negative_spacing(&command) {
            return NEGATIVE_SPACE.to_string();
        }
        if is_font_switch(&command) {
            while self.peek().is_some_and(char::is_whitespace) {
                self.bump();
            }
            return String::new();
        }
        if is_ignored(&command) || is_size(&command) {
            return String::new();
        }
        if matches!(command.as_str(), "{" | "}" | "$" | "%" | "#" | "_" | "&") {
            return command;
        }
        if command == "|" {
            return "‖".to_owned();
        }
        if command == "not" {
            let argument = self.parse_required_argument(false);
            let value = argument.trim();
            if let Some(symbol) = negated(value) {
                return format!(" {symbol} ");
            }
            let mut chars = value.chars();
            if let Some(first) = chars.next() {
                return format!(" {first}\u{338}{} ", chars.as_str());
            }
            self.supported = false;
            return String::new();
        }
        if is_limit_operator(&command) {
            return self.parse_operator(&command, "bracket", true, true);
        }
        if let Some(symbol) = symbol(&command) {
            if is_display_limit_symbol(&command) {
                return self.parse_operator(symbol, "script", true, false);
            }
            return if command == "cdot" || command == "times" || is_relation(&command) {
                format!(" {symbol} ")
            } else {
                symbol.to_owned()
            };
        }
        if is_named_operator(&command) {
            return format!("\u{f0004}{command}{OPERATOR_END}");
        }
        if matches!(command.as_str(), "left" | "middle" | "right") {
            if self.peek() == Some('.') {
                self.bump();
            }
            return String::new();
        }
        if matches!(command.as_str(), "frac" | "dfrac" | "tfrac") {
            let should_stack = self.display && self.stack_fractions && command != "tfrac";
            let numerator = self.parse_required_argument(!should_stack);
            let denominator = self.parse_required_argument(!should_stack);
            if should_stack {
                let index = self.nodes.len();
                self.nodes.push(Node::Fraction {
                    numerator: normalize_output(&numerator),
                    denominator: normalize_output(&denominator),
                });
                return format!("{MARKER_START}{index}{MARKER_END}");
            }
            return format_fraction(&numerator, &denominator);
        }
        if command == "sqrt" {
            while matches!(self.peek(), Some(' ' | '\t')) {
                self.bump();
            }
            let degree = if self.peek() == Some('[') {
                self.bump();
                let Some(end) = self.source[self.position..].find(']') else {
                    self.supported = false;
                    return String::new();
                };
                let degree = &self.source[self.position..self.position + end];
                self.position += end + 1;
                let Some(degree) = render_nested(self.nodes, degree, self.display, self.depth) else {
                    self.supported = false;
                    return String::new();
                };
                Some(degree)
            } else {
                None
            };
            let prefix = match degree.as_deref().map(str::trim) {
                None | Some("2") => "√".to_owned(),
                Some("3") => "∛".to_owned(),
                Some("4") => "∜".to_owned(),
                Some(value) => format!("{}√", format_script(value, true)),
            };
            let argument = self.parse_required_argument(true);
            let value = argument.trim();
            return if simple(value) {
                format!("{prefix}{value}")
            } else {
                format!("{prefix}({value})")
            };
        }
        if matches!(command.as_str(), "binom" | "dbinom" | "tbinom") {
            return format!(
                "({} choose {})",
                self.parse_required_argument(true),
                self.parse_required_argument(true)
            );
        }
        if let Some(mark) = accent(&command) {
            let value = self.parse_required_argument(true);
            return if value.chars().count() == 1 {
                format!("{value}{mark}")
            } else {
                format!("{command}({value})")
            };
        }
        if matches!(command.as_str(), "boxed" | "fbox") {
            let value = self.parse_required_argument(true);
            return format!("[{}]", value.trim());
        }
        if command == "mathbb" {
            let value = self.parse_required_argument(true);
            return value.chars().map(blackboard).collect();
        }
        if command == "operatorname" {
            let starred = self.peek() == Some('*');
            if starred {
                self.bump();
            }
            let operator = normalize_output(&self.parse_required_argument(true))
                .trim()
                .to_owned();
            return self.parse_operator(&operator, "bracket", starred, true);
        }
        if matches!(command.as_str(), "mod" | "bmod") {
            return " mod ".to_owned();
        }
        if matches!(command.as_str(), "pmod" | "pod") {
            let value = self.parse_required_argument(true);
            let prefix = if command == "pmod" { "mod " } else { "" };
            return format!(" ({prefix}{})", value.trim());
        }
        if matches!(command.as_str(), "overset" | "stackrel" | "underset") {
            let script = self.parse_required_argument(true);
            let value = self.parse_required_argument(true);
            return format!(
                "{}{}",
                value.trim(),
                format_script(&script, command != "underset")
            );
        }
        if is_plain_wrapper(&command) {
            let value = self.parse_required_argument(true);
            return if command.starts_with("text") || command == "mbox" {
                value
            } else {
                value.trim().to_owned()
            };
        }
        if command == "begin" {
            return self.parse_environment();
        }
        if command == "end" {
            self.supported = false;
            return String::new();
        }
        self.supported = false;
        format!("\\{command}")
    }

    fn parse_operator(
        &mut self,
        operator: &str,
        inline_lower: &str,
        display_limits: bool,
        spaced: bool,
    ) -> String {
        let mut use_display_limits = display_limits;
        let mut modifier = self.position;
        while self.source[modifier..]
            .chars()
            .next()
            .is_some_and(|c| c == ' ' || c == '\t')
        {
            modifier += 1;
        }
        for (name, limits) in [("\\limits", true), ("\\nolimits", false)] {
            if self.source[modifier..].starts_with(name) {
                let after = self.source[modifier + name.len()..].chars().next();
                if !after.is_some_and(|c| c.is_ascii_alphabetic()) {
                    use_display_limits = limits;
                    self.position = modifier + name.len();
                    break;
                }
            }
        }
        let mut lower = None;
        let mut upper = None;
        loop {
            let mut script = self.position;
            while self.source[script..]
                .chars()
                .next()
                .is_some_and(|c| c == ' ' || c == '\t')
            {
                script += 1;
            }
            let Some(kind) = self.source[script..].chars().next() else {
                break;
            };
            if kind != '_' && kind != '^' {
                break;
            }
            self.position = script + kind.len_utf8();
            let value = normalize_output(&self.parse_required_argument(false)).replace(' ', "");
            if kind == '_' {
                if lower.is_some() {
                    self.supported = false;
                }
                lower = Some(value);
            } else {
                if upper.is_some() {
                    self.supported = false;
                }
                upper = Some(value);
            }
        }
        if self.display && use_display_limits && (lower.is_some() || upper.is_some()) {
            let index = self.nodes.len();
            self.nodes.push(Node::Operator {
                operator: operator.to_owned(),
                lower,
                upper,
            });
            return format!("{MARKER_START}{index}{MARKER_END}");
        }
        let mut rendered = operator.to_owned();
        if let Some(lower) = lower {
            let lower = if inline_lower == "bracket" {
                format!("[{lower}]")
            } else {
                format_script(&lower, false)
            };
            rendered.push_str(&lower);
        }
        if let Some(upper) = upper {
            rendered.push_str(&format_script(&upper, true));
        }
        if spaced {
            format!(" {rendered} ")
        } else {
            rendered
        }
    }

    fn parse_required_argument(&mut self, stack_fractions: bool) -> String {
        let previous = self.stack_fractions;
        self.stack_fractions = previous && stack_fractions;
        while self.peek().is_some_and(char::is_whitespace) {
            self.bump();
        }
        let value = match self.peek() {
            None => {
                self.supported = false;
                String::new()
            }
            Some('{') => {
                self.bump();
                self.parse_sequence(Some('}'))
            }
            Some('\\') => self.parse_command(),
            Some(character) => {
                self.bump();
                character.to_string()
            }
        };
        self.stack_fractions = previous;
        value
    }

    fn read_raw_group(&mut self) -> Option<String> {
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.bump();
        }
        if self.peek() != Some('{') {
            self.supported = false;
            return None;
        }
        self.bump();
        let start = self.position;
        let mut depth = 1;
        while let Some(character) = self.peek() {
            if character == '\\' {
                self.bump();
                self.bump();
                continue;
            }
            if character == '{' {
                depth += 1;
            }
            if character == '}' {
                depth -= 1;
            }
            if depth == 0 {
                let value = self.source[start..self.position].to_owned();
                self.bump();
                return Some(value);
            }
            self.bump();
        }
        self.supported = false;
        None
    }

    fn split_rows(body: &str) -> Vec<String> {
        let mut rows = Vec::new();
        let mut start = 0;
        let bytes = body.as_bytes();
        let mut i = 0;
        while i + 1 < bytes.len() {
            if bytes[i] == b'\\' && bytes[i + 1] == b'\\' {
                rows.push(body[start..i].to_owned());
                i += 2;
                if i < bytes.len() && bytes[i] == b'[' {
                    if let Some(end) = body[i..].find(']') {
                        i += end + 1;
                    }
                }
                start = i;
            } else {
                i += 1;
            }
        }
        rows.push(body[start..].to_owned());
        rows
    }

    fn nested(&mut self, source: &str, display: bool) -> String {
        render_nested(self.nodes, source, display, self.depth).unwrap_or_else(|| {
            self.supported = false;
            source.to_owned()
        })
    }

    fn parse_environment(&mut self) -> String {
        let Some(environment) = self.read_raw_group() else {
            return String::new();
        };
        let end_marker = format!("\\end{{{environment}}}");
        let Some(end) = self.source[self.position..].find(&end_marker) else {
            self.supported = false;
            return String::new();
        };
        let body = self.source[self.position..self.position + end].to_owned();
        self.position += end + end_marker.len();

        if matches!(
            environment.as_str(),
            "equation" | "equation*" | "displaymath"
        ) {
            return self.nested(&body, self.display);
        }
        let paired = matches!(environment.as_str(), "alignedat" | "alignat" | "alignat*");
        if paired
            || matches!(
                environment.as_str(),
                "aligned"
                    | "align"
                    | "align*"
                    | "gather"
                    | "gathered"
                    | "split"
                    | "multline"
                    | "multline*"
            )
        {
            let body = if paired {
                let body = body.trim_start();
                body.strip_prefix('{')
                    .and_then(|s| s.split_once('}'))
                    .map_or(body, |(_, rest)| rest)
            } else {
                &body
            };
            let rows: Vec<_> = Self::split_rows(body)
                .into_iter()
                .map(|row| {
                    if paired {
                        let cells: Vec<_> = row.split('&').collect();
                        cells
                            .chunks(2)
                            .map(|pair| pair.concat())
                            .collect::<Vec<_>>()
                            .join(" ")
                    } else {
                        row.replace('&', "")
                    }
                })
                .map(|row| self.nested(&row, self.display))
                .filter(|row| !row.trim().is_empty())
                .collect();
            return rows.join("\n");
        }
        if matches!(
            environment.as_str(),
            "array"
                | "matrix"
                | "smallmatrix"
                | "pmatrix"
                | "bmatrix"
                | "Bmatrix"
                | "vmatrix"
                | "Vmatrix"
        ) {
            let body = if environment == "array" {
                body.split_once('}')
                    .map_or(body.as_str(), |(_, rest)| rest)
                    .to_owned()
            } else {
                body
            };
            return self.render_matrix(&environment, &body);
        }
        if matches!(environment.as_str(), "cases" | "cases*") {
            return self.render_cases(&body);
        }
        self.supported = false;
        body
    }

    fn render_cases(&mut self, body: &str) -> String {
        let mut rows = Vec::new();
        for row in Self::split_rows(body) {
            let cells: Vec<_> = row
                .split('&')
                .map(|cell| self.nested(cell, false))
                .collect();
            if cells.iter().any(|c| !c.is_empty()) {
                let value = cells[0].trim();
                rows.push((
                    value.strip_suffix(',').unwrap_or(value).to_owned(),
                    cells.get(1).map_or("", |s| s.trim()).to_owned(),
                ));
            }
        }
        let width = rows
            .iter()
            .map(|(value, _)| visible_width(value))
            .max()
            .unwrap_or(0);
        let mut lines = Vec::new();
        for (value, condition) in rows {
            let content = if condition.is_empty() {
                value
            } else {
                let first = condition
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or("");
                let prefix = if ["if", "when", "for", "otherwise"]
                    .iter()
                    .any(|w| first.eq_ignore_ascii_case(w))
                {
                    " "
                } else {
                    " if "
                };
                let pad = PROTECTED_SPACE
                    .to_string()
                    .repeat(width - visible_width(&value));
                format!("{value}{pad}{prefix}{condition}")
            };
            lines.push(format!(" {content}"));
        }
        if lines.len() < 2 {
            return lines
                .first()
                .map_or_else(String::new, |line| format!("⎧{line}"));
        }
        let baseline = lines.len() / 2;
        if lines.len() % 2 == 0 {
            lines.insert(baseline, String::new());
        }
        let last = lines.len() - 1;
        for (i, line) in lines.iter_mut().enumerate() {
            line.insert(
                0,
                if i == 0 {
                    '⎧'
                } else if i == last {
                    '⎩'
                } else {
                    '⎨'
                },
            );
        }
        let index = self.nodes.len();
        self.nodes.push(Node::Matrix { lines, baseline });
        format!("{MARKER_START}{index}{MARKER_END}")
    }

    fn render_matrix(&mut self, environment: &str, body: &str) -> String {
        let matrix: Vec<Vec<String>> = Self::split_rows(body)
            .into_iter()
            .map(|row| {
                row.split('&')
                    .map(|cell| self.nested(cell, false).trim().to_owned())
                    .collect::<Vec<_>>()
            })
            .filter(|row| row.iter().any(|cell| !cell.is_empty()))
            .collect();
        let columns = matrix.iter().map(Vec::len).max().unwrap_or(0);
        // Every row is padded to every column, so one long row and many short
        // ones would grow with the square of the source. Show such a source as is.
        if matrix.len().saturating_mul(columns) > MAX_MATRIX_CELLS {
            self.supported = false;
            return String::new();
        }
        let widths: Vec<usize> = (0..columns)
            .map(|column| {
                matrix
                    .iter()
                    .map(|row| visible_width(row.get(column).map_or("", String::as_str)))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        // One wide cell pads its whole column, so the cell count alone does not bound the size.
        if matrix.len().saturating_mul(widths.iter().sum()) > MAX_MATRIX_SIZE {
            self.supported = false;
            return String::new();
        }
        let rows: Vec<String> = matrix
            .iter()
            .map(|row| {
                (0..columns)
                    .map(|column| {
                        let cell = row.get(column).map_or("", String::as_str);
                        let padding = widths[column].saturating_sub(visible_width(cell));
                        format!("{cell}{}", PROTECTED_SPACE.to_string().repeat(padding))
                    })
                    .collect::<Vec<_>>()
                    .join(" │ ")
            })
            .collect();
        let delimiters: Option<[&str; 6]> = match environment {
            "pmatrix" => Some(["⎛", "⎞", "⎜", "⎟", "⎝", "⎠"]),
            "bmatrix" => Some(["⎡", "⎤", "⎢", "⎥", "⎣", "⎦"]),
            "Bmatrix" => Some(["⎧", "⎫", "⎨", "⎬", "⎩", "⎭"]),
            "vmatrix" => Some(["│", "│", "│", "│", "│", "│"]),
            "Vmatrix" => Some(["║", "║", "║", "║", "║", "║"]),
            "array" | "matrix" | "smallmatrix" => None,
            _ => {
                self.supported = false;
                None
            }
        };
        let lines: Vec<String> = if let Some(delimiter) = delimiters {
            rows.iter()
                .enumerate()
                .map(|(index, row)| {
                    let left = if index == 0 {
                        delimiter[0]
                    } else if index == rows.len() - 1 {
                        delimiter[4]
                    } else {
                        delimiter[2]
                    };
                    let right = if index == 0 {
                        delimiter[1]
                    } else if index == rows.len() - 1 {
                        delimiter[5]
                    } else {
                        delimiter[3]
                    };
                    format!("{left} {row} {right}")
                })
                .collect()
        } else {
            rows
        };
        if lines.len() <= 1 {
            return lines.first().cloned().unwrap_or_default();
        }
        let index = self.nodes.len();
        self.nodes.push(Node::Matrix { lines, baseline: 0 });
        format!("{MARKER_START}{index}{MARKER_END}")
    }
}

fn render_nested(nodes: &mut Vec<Node>, source: &str, display: bool, depth: usize) -> Option<String> {
    let mut parser = Parser::new(source, nodes, display);
    parser.depth = depth;
    parser.parse().map(|value| normalize_output(&value))
}

pub(super) fn render(source: &str, display: bool) -> Option<String> {
    // The private-use characters that mark layout nodes must not come from the message.
    if source.contains(|c| ('\u{f0000}'..='\u{f0005}').contains(&c)) {
        return None;
    }
    let mut nodes = Vec::new();
    let mut parser = Parser::new(source, &mut nodes, display);
    let rendered = parser.parse()?;
    let rendered = normalize_output(&rendered);
    if nodes.is_empty() {
        return Some(rendered.replace(PROTECTED_SPACE, " "));
    }
    let layout = render_layout(&rendered, &nodes);
    let indentation = layout
        .lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    Some(
        layout
            .lines
            .iter()
            .map(|line| line.get(indentation..).unwrap_or_default().trim_end())
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .replace(PROTECTED_SPACE, " "),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_script_or_matrix_inside_an_operator_limit_is_laid_out() {
        for source in [
            "\\sum_{x^{y_q}} x",
            "\\sum_{\\begin{matrix}a\\\\b\\end{matrix}} x",
            "\\lim_{n \\to \\infty_{y_q}} x",
        ] {
            let out = super::render(source, true).unwrap();
            assert!(
                !out.contains(|c| ('\u{f0000}'..='\u{f0005}').contains(&c)),
                "{source:?} -> {out:?}"
            );
        }
    }

    #[test]
    fn a_matrix_that_would_pad_out_to_millions_of_cells_is_left_as_source() {
        let source = format!(
            "\\begin{{matrix}}{}{}\\end{{matrix}}",
            "&".repeat(2000),
            "a\\\\".repeat(2000)
        );
        assert_eq!(super::render(&source, true), None);
    }

    #[test]
    fn matches_pinned_public_latex_calls() {
        let report = json::parse(include_str!(
            "../../../tests/reference/upstream-suites/DF107.json"
        ))
        .unwrap();
        let mut failures = Vec::new();
        let mut count = 0;
        for row in report["generated_cases"].members() {
            for call in row["calls"].members() {
                count += 1;
                let source = call["source"].as_str().unwrap();
                let display = call["options"]["display"].as_bool().unwrap_or(false);
                let expected = if call["defined"] == true {
                    Some(call["observed"].as_str().unwrap())
                } else {
                    None
                };
                let result = super::render(source, display);
                if result.as_deref() != expected {
                    failures.push(format!(
                        "{source:?} (display={display}): expected {expected:?}, got {result:?}"
                    ));
                }
            }
        }
        assert_eq!(count, 149);
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn deeply_nested_input_is_left_as_source_instead_of_overflowing_the_stack() {
        let braces = format!("{}x{}", "{".repeat(20_000), "}".repeat(20_000));
        let roots = format!("{}x", "\\sqrt".repeat(30_000));
        let fractions = format!("{}x{}", "\\frac{".repeat(5_000), "}{y}".repeat(5_000));
        let environments = format!("{}x{}", "\\begin{equation}{".repeat(5_000), "}\\end{equation}".repeat(5_000));
        let scripts = format!("{}x{}", "a^{".repeat(20_000), "}".repeat(20_000));
        for source in [braces, roots, fractions, environments, scripts] {
            for display in [false, true] {
                assert_eq!(super::render(&source, display), None, "{}", &source[..40]);
            }
        }
        // Ordinary nesting still renders.
        let modest = format!("{}x{}", "{".repeat(20), "}".repeat(20));
        assert_eq!(super::render(&modest, false).as_deref(), Some("x"));
    }

    #[test]
    fn reserved_marker_characters_in_the_source_are_not_treated_as_layout_nodes() {
        for marker in '\u{f0000}'..='\u{f0005}' {
            let source = format!("\\frac{{{marker}0{}}}{{2}}", super::MARKER_END);
            assert_eq!(super::render(&source, true), None, "{source:?}");
        }
    }
}

#[cfg(test)]
mod size_tests {
    #[test]
    fn a_wide_cell_and_many_rows_are_not_padded_to_megabytes() {
        let source = format!("\\begin{{matrix}}{}\\\\{}\\end{{matrix}}", "a".repeat(4000), "b\\\\".repeat(4000));
        let length = super::render(&source, true).map_or(0, |out| out.len());
        assert!(length < 100_000, "{length}");
    }
}
