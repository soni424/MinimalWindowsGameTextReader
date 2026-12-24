//! Reads the part of TeX that appears in everyday formulas. Unknown commands are shown by name, never dropped silently.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Letters, digits and other plain signs.
    Plain,
    /// `+` and other signs with a little room around them.
    Binary,
    /// `=` and other signs with more room around them.
    Relation,
    /// Commas.
    Comma,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridKind {
    Matrix,
    /// Left-aligned rows behind a brace.
    Cases,
    /// Rows aligned at the `&` signs.
    Aligned,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Math {
    Row(Vec<Math>),
    /// A sign, already converted to Unicode.
    Sign(String, Class),
    /// Upright text such as units and names of functions.
    Text(String),
    /// A sum, product or integral. The flag tells whether limits go above and below.
    Big(String, bool),
    Fraction(Box<Math>, Box<Math>),
    Root(Option<Box<Math>>, Box<Math>),
    Script { base: Box<Math>, above: Option<Box<Math>>, below: Option<Box<Math>> },
    /// Content between brackets that grow with it; an empty bracket is not drawn.
    Fence(String, Box<Math>, String),
    Grid(GridKind, Vec<Vec<Math>>),
    /// A sign over the content, such as an arrow or a bar.
    Accent(char, Box<Math>),
    /// Empty room in units of the letter size.
    Space(f32),
}

const SIGNS: &[(&str, &str)] = &[
    ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ϵ"), ("varepsilon", "ε"), ("zeta", "ζ"), ("eta", "η"), ("theta", "θ"), ("vartheta", "ϑ"), ("iota", "ι"), ("kappa", "κ"), ("lambda", "λ"), ("mu", "μ"), ("nu", "ν"), ("xi", "ξ"), ("pi", "π"), ("rho", "ρ"), ("sigma", "σ"), ("tau", "τ"), ("upsilon", "υ"), ("phi", "ϕ"), ("varphi", "φ"), ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"),
    ("Gamma", "Γ"), ("Delta", "Δ"), ("Theta", "Θ"), ("Lambda", "Λ"), ("Xi", "Ξ"), ("Pi", "Π"), ("Sigma", "Σ"), ("Upsilon", "Υ"), ("Phi", "Φ"), ("Psi", "Ψ"), ("Omega", "Ω"),
    ("infty", "∞"), ("partial", "∂"), ("nabla", "∇"), ("hbar", "ℏ"), ("ell", "ℓ"), ("Re", "ℜ"), ("Im", "ℑ"), ("aleph", "ℵ"), ("emptyset", "∅"), ("varnothing", "∅"), ("forall", "∀"), ("exists", "∃"), ("neg", "¬"), ("angle", "∠"), ("degree", "°"), ("circ", "∘"), ("prime", "′"), ("ldots", "…"), ("dots", "…"), ("cdots", "⋯"), ("vdots", "⋮"), ("ddots", "⋱"), ("dagger", "†"), ("star", "⋆"), ("bullet", "•"), ("checkmark", "✓"), ("top", "⊤"), ("bot", "⊥"),
    ("lbrace", "{"), ("rbrace", "}"), ("langle", "⟨"), ("rangle", "⟩"), ("lfloor", "⌊"), ("rfloor", "⌋"), ("lceil", "⌈"), ("rceil", "⌉"), ("vert", "|"), ("Vert", "‖"), ("backslash", "\\"),
];
const BINARY: &[(&str, &str)] = &[("times", "×"), ("cdot", "⋅"), ("div", "÷"), ("pm", "±"), ("mp", "∓"), ("ast", "∗"), ("cup", "∪"), ("cap", "∩"), ("setminus", "∖"), ("wedge", "∧"), ("land", "∧"), ("vee", "∨"), ("lor", "∨"), ("oplus", "⊕"), ("otimes", "⊗"), ("odot", "⊙")];
const RELATIONS: &[(&str, &str)] = &[
    ("leq", "≤"), ("le", "≤"), ("geq", "≥"), ("ge", "≥"), ("neq", "≠"), ("ne", "≠"), ("approx", "≈"), ("equiv", "≡"), ("sim", "∼"), ("simeq", "≃"), ("cong", "≅"), ("propto", "∝"), ("ll", "≪"), ("gg", "≫"), ("in", "∈"), ("notin", "∉"), ("ni", "∋"), ("subset", "⊂"), ("subseteq", "⊆"), ("supset", "⊃"), ("supseteq", "⊇"), ("mid", "∣"), ("parallel", "∥"), ("perp", "⊥"), ("to", "→"), ("rightarrow", "→"), ("longrightarrow", "⟶"), ("leftarrow", "←"), ("gets", "←"), ("leftrightarrow", "↔"), ("Rightarrow", "⇒"), ("implies", "⟹"), ("Leftarrow", "⇐"), ("Leftrightarrow", "⇔"), ("iff", "⟺"), ("mapsto", "↦"), ("uparrow", "↑"), ("downarrow", "↓"), ("rightleftharpoons", "⇌"), ("coloneqq", "≔"), ("therefore", "∴"), ("because", "∵"),
];
const BIG: &[(&str, &str, bool)] = &[("sum", "∑", true), ("prod", "∏", true), ("coprod", "∐", true), ("bigcup", "⋃", true), ("bigcap", "⋂", true), ("int", "∫", false), ("iint", "∬", false), ("iiint", "∭", false), ("oint", "∮", false)];
const FUNCTIONS: &[&str] = &["sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh", "log", "ln", "lg", "exp", "det", "dim", "ker", "gcd", "deg", "arg", "Pr", "hom"];
const LIMITS: &[&str] = &["lim", "max", "min", "sup", "inf", "limsup", "liminf", "argmax", "argmin"];
const ACCENTS: &[(&str, char)] = &[("vec", '→'), ("overrightarrow", '→'), ("hat", '^'), ("widehat", '^'), ("bar", '¯'), ("overline", '¯'), ("tilde", '~'), ("widetilde", '~'), ("dot", '˙'), ("ddot", '¨'), ("underline", '_')];

pub fn parse(tex: &str) -> Math {
    let mut p = Parser { rest: tex.chars().collect(), at: 0, depth: 0 };
    let mut parts = Vec::new();
    while p.at < p.rest.len() {
        parts.push(p.row(&[]));
        p.at += 1; // a closing brace without an opening one
    }
    if parts.len() == 1 { parts.remove(0) } else { Math::Row(parts) }
}
struct Parser {
    rest: Vec<char>,
    at: usize,
    depth: usize,
}
impl Parser {
    fn peek(&self) -> Option<char> {
        self.rest.get(self.at).copied()
    }
    fn spaces(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }
    /// The command at this place without moving on.
    fn command(&self) -> Option<String> {
        if self.peek()? != '\\' {
            return None;
        }
        let letters: String = self.rest[self.at + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
        Some(if letters.is_empty() { self.rest.get(self.at + 1)?.to_string() } else { letters })
    }
    fn skip_command(&mut self, name: &str) {
        self.at += 1 + name.chars().count();
        if name.chars().all(|c| c.is_ascii_alphabetic()) {
            self.spaces();
        }
    }
    /// Reads until a closing brace, the end, or one of these commands (or signs), which are not consumed.
    fn row(&mut self, stops: &[&str]) -> Math {
        let mut parts: Vec<Math> = Vec::new();
        self.depth += 1;
        loop {
            self.spaces();
            let Some(c) = self.peek() else { break };
            if c == '}' || stops.contains(&c.to_string().as_str()) || self.command().is_some_and(|n| stops.contains(&format!("\\{n}").as_str())) {
                break;
            }
            if c == '^' || c == '_' {
                self.at += 1;
                let script = Box::new(self.argument());
                let base = match parts.pop() {
                    Some(Math::Script { base, above, below }) if if c == '^' { above.is_none() } else { below.is_none() } => {
                        parts.push(if c == '^' { Math::Script { base, above: Some(script), below } } else { Math::Script { base, above, below: Some(script) } });
                        continue;
                    }
                    Some(other) => other,
                    None => Math::Row(Vec::new()),
                };
                let (above, below) = if c == '^' { (Some(script), None) } else { (None, Some(script)) };
                parts.push(Math::Script { base: Box::new(base), above, below });
                continue;
            }
            if let Some(m) = self.item() {
                parts.push(m);
            }
        }
        self.depth -= 1;
        if parts.len() == 1 { parts.remove(0) } else { Math::Row(parts) }
    }
    /// One argument: a group in braces or a single sign. As in TeX, `\frac12` is one half.
    fn argument(&mut self) -> Math {
        self.spaces();
        self.depth += 1;
        let found = match self.peek() {
            None | Some('}') => None,
            Some(c) if c.is_ascii_digit() => {
                self.at += 1;
                Some(Math::Sign(c.into(), Class::Plain))
            }
            _ => self.item(),
        };
        self.depth -= 1;
        found.unwrap_or(Math::Row(Vec::new()))
    }
    fn plain_argument(&mut self) -> String {
        self.spaces();
        if self.peek() != Some('{') {
            return self.peek().inspect(|_| self.at += 1).map(String::from).unwrap_or_default();
        }
        let (mut level, mut text) = (0, String::new());
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                '{' => { level += 1; if level > 1 { text.push(c) } }
                '}' => { level -= 1; if level == 0 { break } text.push(c) }
                '\\' if self.peek().is_some_and(|n| !n.is_alphabetic()) => {}
                '~' => text.push(' '),
                _ => text.push(c),
            }
        }
        text
    }
    fn bracket(&mut self) -> String {
        self.spaces();
        let sign = match self.command() {
            Some(name) => {
                self.skip_command(&name);
                SIGNS.iter().find(|s| s.0 == name).map_or(name, |s| s.1.to_string())
            }
            None => self.peek().inspect(|_| self.at += 1).map(String::from).unwrap_or_default(),
        };
        if sign == "." { String::new() } else { sign }
    }
    fn item(&mut self) -> Option<Math> {
        let c = self.peek()?;
        // Formulas nested this deeply are broken or hostile; show the rest as plain text.
        if self.depth > 40 {
            let text = self.rest[self.at..].iter().collect();
            self.at = self.rest.len();
            return Some(Math::Text(text));
        }
        if c == '{' {
            self.at += 1;
            let inner = self.row(&[]);
            self.at += 1;
            return Some(inner);
        }
        if let Some(name) = self.command() {
            self.skip_command(&name);
            return self.named(&name);
        }
        self.at += 1;
        let sign = |t: &str, class| Some(Math::Sign(t.into(), class));
        match c {
            '+' | '*' => sign(if c == '*' { "∗" } else { "+" }, Class::Binary),
            '-' => sign("−", Class::Binary),
            '=' | '<' | '>' | ':' => sign(&c.to_string(), Class::Relation),
            ',' | ';' => sign(&c.to_string(), Class::Comma),
            '\'' => sign("′", Class::Plain),
            '~' => Some(Math::Space(0.3)),
            '&' | '$' => None,
            '0'..='9' => {
                let mut number = c.to_string();
                while let Some(d) = self.peek().filter(|d| d.is_ascii_digit() || *d == '.' && self.rest.get(self.at + 1).is_some_and(char::is_ascii_digit)) {
                    number.push(d);
                    self.at += 1;
                }
                sign(&number, Class::Plain)
            }
            _ => sign(&c.to_string(), Class::Plain),
        }
    }
    fn named(&mut self, name: &str) -> Option<Math> {
        let find = |list: &[(&str, &str)]| list.iter().find(|s| s.0 == name).map(|s| s.1.to_string());
        if let Some(s) = find(SIGNS) {
            return Some(Math::Sign(s, Class::Plain));
        }
        if let Some(s) = find(BINARY) {
            return Some(Math::Sign(s, Class::Binary));
        }
        if let Some(s) = find(RELATIONS) {
            return Some(Math::Sign(s, Class::Relation));
        }
        if let Some(b) = BIG.iter().find(|b| b.0 == name) {
            return Some(Math::Big(b.1.into(), b.2));
        }
        if LIMITS.contains(&name) {
            return Some(Math::Big(name.into(), true));
        }
        if FUNCTIONS.contains(&name) {
            return Some(Math::Text(name.into()));
        }
        if let Some(a) = ACCENTS.iter().find(|a| a.0 == name) {
            return Some(Math::Accent(a.1, Box::new(self.argument())));
        }
        Some(match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" => {
                let top = self.argument();
                Math::Fraction(Box::new(top), Box::new(self.argument()))
            }
            "binom" => {
                let top = self.argument();
                Math::Fence("(".into(), Box::new(Math::Grid(GridKind::Matrix, vec![vec![top], vec![self.argument()]])), ")".into())
            }
            "sqrt" => {
                self.spaces();
                let index = (self.peek() == Some('[')).then(|| {
                    self.at += 1;
                    let inner = self.row(&["]"]);
                    self.at += 1;
                    Box::new(inner)
                });
                Math::Root(index, Box::new(self.argument()))
            }
            "text" | "mathrm" | "operatorname" | "textrm" | "mathsf" | "texttt" | "mathtt" | "textit" | "textbf" | "mathbf" | "boldsymbol" | "mbox" => Math::Text(self.plain_argument()),
            "mathcal" | "mathbb" | "mathfrak" | "mathit" | "displaystyle" | "textstyle" | "limits" | "nolimits" | "big" | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" => {
                if matches!(name, "mathbb") {
                    let letters: String = self.plain_argument().chars().map(|c| match c { 'R' => 'ℝ', 'N' => 'ℕ', 'Z' => 'ℤ', 'Q' => 'ℚ', 'C' => 'ℂ', 'P' => 'ℙ', 'E' => '𝔼', _ => c }).collect();
                    return Some(Math::Text(letters));
                }
                return None;
            }
            "left" => {
                let open = self.bracket();
                let inner = self.row(&["\\right"]);
                let close = if self.command().as_deref() == Some("right") { self.skip_command("right"); self.bracket() } else { String::new() };
                Math::Fence(open, Box::new(inner), close)
            }
            "right" | "middle" => Math::Sign(self.bracket(), Class::Plain),
            "begin" => self.environment(),
            "end" => { self.plain_argument(); return None }
            "quad" => Math::Space(1.0),
            "qquad" => Math::Space(2.0),
            "," | ":" | ";" | " " | "!" => Math::Space(match name { "," => 0.17, ":" => 0.22, "!" => -0.1, _ => 0.28 }),
            "\\" => Math::Space(1.0),
            "{" | "}" | "%" | "$" | "#" | "&" | "_" => Math::Sign(name.into(), Class::Plain),
            "|" => Math::Sign("‖".into(), Class::Plain),
            "tag" => Math::Text(format!("  ({})", self.plain_argument())),
            "label" | "color" => { self.plain_argument(); return None }
            other => Math::Text(format!("\\{other} ")),
        })
    }
    fn environment(&mut self) -> Math {
        let name = self.plain_argument();
        let base = name.trim_end_matches('*');
        if base == "array" {
            self.plain_argument(); // column alignment
        }
        let mut rows = vec![Vec::new()];
        while self.at < self.rest.len() {
            let cell = self.row(&["&", "\\\\", "\\end"]);
            rows.last_mut().expect("never empty").push(cell);
            match (self.peek(), self.command().as_deref()) {
                (Some('&'), _) => self.at += 1,
                (_, Some("\\")) => { self.at += 2; rows.push(Vec::new()) }
                (_, Some("end")) => { self.skip_command("end"); self.plain_argument(); break }
                _ => break,
            }
        }
        if rows.last().is_some_and(|r| r.iter().all(|c| *c == Math::Row(Vec::new()))) && rows.len() > 1 {
            rows.pop();
        }
        let fence = |a: &str, kind, b: &str| Math::Fence(a.into(), Box::new(Math::Grid(kind, rows.clone())), b.into());
        match base {
            "pmatrix" => fence("(", GridKind::Matrix, ")"),
            "bmatrix" => fence("[", GridKind::Matrix, "]"),
            "Bmatrix" => fence("{", GridKind::Matrix, "}"),
            "vmatrix" => fence("|", GridKind::Matrix, "|"),
            "Vmatrix" => fence("‖", GridKind::Matrix, "‖"),
            "cases" => fence("{", GridKind::Cases, ""),
            "aligned" | "align" | "split" | "gather" | "gathered" | "equation" | "eqnarray" => Math::Grid(GridKind::Aligned, rows),
            _ => Math::Grid(GridKind::Matrix, rows),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sign(t: &str) -> Math {
        Math::Sign(t.into(), Class::Plain)
    }
    #[test]
    fn everyday_formulas() {
        assert_eq!(parse("x"), sign("x"));
        let Math::Row(parts) = parse("E = mc^2") else { panic!() };
        assert_eq!((parts.len(), &parts[1]), (4, &Math::Sign("=".into(), Class::Relation)));
        assert_eq!(parts[3], Math::Script { base: Box::new(sign("c")), above: Some(Box::new(sign("2"))), below: None });
        assert_eq!(parse(r"\frac{a}{b}"), Math::Fraction(Box::new(sign("a")), Box::new(sign("b"))));
        assert_eq!(parse(r"\frac12"), Math::Fraction(Box::new(sign("1")), Box::new(sign("2"))));
        assert!(matches!(parse(r"\sum_{i=1}^{n} i"), Math::Row(p) if matches!(&p[0], Math::Script { above: Some(_), below: Some(_), .. })));
        assert!(matches!(parse(r"\sqrt[3]{x+1}"), Math::Root(Some(_), _)));
        assert!(matches!(parse(r"\left( \frac{a}{b} \right]"), Math::Fence(a, _, b) if a == "(" && b == "]"));
        assert!(matches!(parse(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}"), Math::Fence(_, g, _) if matches!(&*g, Math::Grid(GridKind::Matrix, rows) if rows.len() == 2 && rows[1].len() == 2)));
        assert_eq!(parse(r"\text{if } x"), Math::Row(vec![Math::Text("if ".into()), sign("x")]));
        assert_eq!(parse(r"\mystery"), Math::Text("\\mystery ".into()));
    }
    #[test]
    fn broken_formulas_end_and_do_not_crash() {
        let deep = "{".repeat(5000) + "x";
        for tex in ["", "}", "{", "^", "_", "x^", "\\", "\\frac", "\\frac{a", "\\left(", "\\left", "\\begin{", "\\begin{cases} a &", "\\end{x}", "\\sqrt[", "a}}b", "\\\\", "&", "$", "x__y^^z", "\\text{", "\\right)", &deep, "\\frac".repeat(3000).as_str()] {
            parse(tex);
        }
    }
}
