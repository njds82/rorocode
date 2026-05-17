//! highlight.rs — Syntax highlighting for code blocks
//!
//! Tokenises common languages and maps token types to terminal colours.
//! Supported: Rust, Python, JavaScript/TypeScript, Bash, JSON, TOML, generic.

use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

// ── Colours ──────────────────────────────────────────────────────────────────
const KW:      Color = Color::Rgb(180, 142, 173); // purple  — keywords
const TYPE_C:  Color = Color::Rgb(136, 192, 208); // frost   — types / builtins
const STRING:  Color = Color::Rgb(163, 190, 140); // green   — strings
const NUMBER:  Color = Color::Rgb(208, 135, 112); // orange  — numbers
const COMMENT: Color = Color::Rgb(100, 110, 130); // dim     — comments
const FUNC:    Color = Color::Rgb(143, 188, 187); // teal    — function names
const PUNCT:   Color = Color::Rgb(129, 161, 193); // blue    — punctuation / ops
const NORMAL:  Color = Color::Rgb(220, 223, 230); // near-white — identifiers

// ── Language detection ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lang {
    Rust, Python, Js, Bash, Json, Toml, Generic,
}

pub fn detect_lang(tag: &str) -> Lang {
    match tag.to_lowercase().as_str() {
        "rust" | "rs"              => Lang::Rust,
        "python" | "py"            => Lang::Python,
        "js" | "javascript" | "ts"
        | "typescript" | "jsx" | "tsx" => Lang::Js,
        "bash" | "sh" | "shell" | "zsh" => Lang::Bash,
        "json"                     => Lang::Json,
        "toml"                     => Lang::Toml,
        _                          => Lang::Generic,
    }
}

// ── Public API ───────────────────────────────────────────────────────────────

/// Convert a single line of source code into a styled ratatui `Line`.
pub fn highlight_line(line: &str, lang: Lang) -> Line<'static> {
    let tokens = tokenise(line, lang);
    let spans: Vec<Span> = tokens.into_iter().map(|(text, style)| {
        Span::styled(text, style)
    }).collect();
    Line::from(spans)
}

// ── Tokeniser ────────────────────────────────────────────────────────────────

type Token = (String, Style);

fn s(color: Color) -> Style { Style::default().fg(color) }
fn bold(color: Color) -> Style { Style::default().fg(color).add_modifier(Modifier::BOLD) }

fn tokenise(line: &str, lang: Lang) -> Vec<Token> {
    match lang {
        Lang::Rust    => tokenise_rust(line),
        Lang::Python  => tokenise_python(line),
        Lang::Js      => tokenise_js(line),
        Lang::Bash    => tokenise_bash(line),
        Lang::Json    => tokenise_json(line),
        Lang::Toml    => tokenise_toml(line),
        Lang::Generic => tokenise_generic(line),
    }
}

// ── Rust ─────────────────────────────────────────────────────────────────────

const RUST_KW: &[&str] = &[
    "fn","let","mut","pub","use","mod","struct","enum","impl","trait",
    "for","in","while","loop","if","else","match","return","self","Self",
    "super","crate","async","await","move","ref","type","where","const",
    "static","unsafe","extern","dyn","box","true","false","Some","None",
    "Ok","Err","Vec","String","str","bool","i32","u32","i64","u64","usize",
    "f32","f64","Option","Result",
];

fn tokenise_rust(line: &str) -> Vec<Token> {
    tokenise_generic_with_kw(line, RUST_KW, "//")
}

// ── Python ───────────────────────────────────────────────────────────────────

const PY_KW: &[&str] = &[
    "def","class","import","from","as","if","elif","else","for","while",
    "return","yield","pass","break","continue","try","except","finally",
    "with","lambda","and","or","not","in","is","True","False","None",
    "self","super","print","len","range","type","str","int","float","list",
    "dict","set","tuple","open","async","await",
];

fn tokenise_python(line: &str) -> Vec<Token> {
    tokenise_generic_with_kw(line, PY_KW, "#")
}

// ── JavaScript ───────────────────────────────────────────────────────────────

const JS_KW: &[&str] = &[
    "const","let","var","function","return","if","else","for","while",
    "class","extends","import","export","from","default","new","this",
    "async","await","try","catch","finally","throw","typeof","instanceof",
    "true","false","null","undefined","console","Promise","async",
];

fn tokenise_js(line: &str) -> Vec<Token> {
    tokenise_generic_with_kw(line, JS_KW, "//")
}

// ── Bash ─────────────────────────────────────────────────────────────────────

const BASH_KW: &[&str] = &[
    "if","then","else","elif","fi","for","do","done","while","until",
    "case","esac","function","return","local","export","echo","cd","ls",
    "grep","sed","awk","cat","mkdir","rm","cp","mv","chmod","sudo",
];

fn tokenise_bash(line: &str) -> Vec<Token> {
    // Variables: $VAR or ${VAR}
    if line.trim_start().starts_with('#') {
        return vec![(line.to_string(), s(COMMENT))];
    }
    let mut tokens: Vec<Token> = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        if let Some(pos) = rest.find('$') {
            if pos > 0 {
                let before = &rest[..pos];
                // colour known keywords in before
                push_words(before, BASH_KW, "//", &mut tokens);
            }
            let after = &rest[pos..];
            // find end of variable name
            let end = after[1..].find(|c: char| !c.is_alphanumeric() && c != '_' && c != '{' && c != '}')
                .map(|i| i + 1).unwrap_or(after.len() - 1);
            tokens.push((after[..end + 1].to_string(), bold(TYPE_C)));
            rest = &after[end + 1..];
        } else {
            push_words(rest, BASH_KW, "#", &mut tokens);
            break;
        }
    }
    tokens
}

// ── JSON ─────────────────────────────────────────────────────────────────────

fn tokenise_json(line: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut chars = line.char_indices().peekable();
    let bytes = line.as_bytes();

    while let Some((i, c)) = chars.next() {
        match c {
            '"' => {
                // Scan to closing quote
                let start = i;
                let mut end = start + 1;
                while end < line.len() {
                    if bytes[end] == b'"' && (end == 0 || bytes[end-1] != b'\\') {
                        end += 1; break;
                    }
                    end += 1;
                }
                // Skip already consumed chars
                while chars.peek().map(|(j,_)| *j < end).unwrap_or(false) { chars.next(); }
                let text = &line[start..end];
                // Is this a key (followed by :)?
                let after = line[end..].trim_start();
                let col = if after.starts_with(':') { TYPE_C } else { STRING };
                tokens.push((text.to_string(), s(col)));
            }
            ':' | ',' | '{' | '}' | '[' | ']' => {
                tokens.push((c.to_string(), s(PUNCT)));
            }
            't' if line[i..].starts_with("true")  => { tokens.push(("true".to_string(),  bold(KW))); for _ in 0..3 { chars.next(); } }
            'f' if line[i..].starts_with("false") => { tokens.push(("false".to_string(), bold(KW))); for _ in 0..4 { chars.next(); } }
            'n' if line[i..].starts_with("null")  => { tokens.push(("null".to_string(),  bold(KW))); for _ in 0..3 { chars.next(); } }
            c if c.is_ascii_digit() || c == '-' => {
                let start = i;
                let mut end = start + 1;
                while end < line.len() && (line.as_bytes()[end].is_ascii_digit() || line.as_bytes()[end] == b'.' || line.as_bytes()[end] == b'e') {
                    end += 1;
                }
                while chars.peek().map(|(j,_)| *j < end).unwrap_or(false) { chars.next(); }
                tokens.push((line[start..end].to_string(), s(NUMBER)));
            }
            _ => { tokens.push((c.to_string(), s(NORMAL))); }
        }
    }
    tokens
}

// ── TOML ─────────────────────────────────────────────────────────────────────

fn tokenise_toml(line: &str) -> Vec<Token> {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return vec![(line.to_string(), s(COMMENT))];
    }
    if trimmed.starts_with('[') {
        return vec![(line.to_string(), bold(TYPE_C))];
    }
    // key = value
    if let Some(eq) = line.find('=') {
        let key = &line[..eq];
        let val = &line[eq+1..];
        return vec![
            (key.to_string(), s(FUNC)),
            ("=".to_string(), s(PUNCT)),
            (val.to_string(), s(STRING)),
        ];
    }
    vec![(line.to_string(), s(NORMAL))]
}

// ── Generic ──────────────────────────────────────────────────────────────────

fn tokenise_generic(line: &str) -> Vec<Token> {
    tokenise_generic_with_kw(line, &[], "//")
}

// ── Shared word-by-word tokeniser ────────────────────────────────────────────

fn tokenise_generic_with_kw(line: &str, kw: &[&str], comment_prefix: &str) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    // Full-line comment
    if line.trim_start().starts_with(comment_prefix) {
        tokens.push((line.to_string(), s(COMMENT)));
        return tokens;
    }
    push_words(line, kw, comment_prefix, &mut tokens);
    tokens
}

fn push_words(text: &str, kw: &[&str], comment_prefix: &str, out: &mut Vec<Token>) {
    let mut rest = text;
    while !rest.is_empty() {
        // Comment from here to end of line
        if rest.starts_with(comment_prefix) {
            out.push((rest.to_string(), s(COMMENT)));
            return;
        }
        // String literal
        if rest.starts_with('"') || rest.starts_with('\'') {
            let q = rest.chars().next().unwrap();
            let end = rest[1..].find(q).map(|i| i + 2).unwrap_or(rest.len());
            out.push((rest[..end].to_string(), s(STRING)));
            rest = &rest[end..];
            continue;
        }
        // Number
        if rest.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '.').unwrap_or(rest.len());
            out.push((rest[..end].to_string(), s(NUMBER)));
            rest = &rest[end..];
            continue;
        }
        // Word (identifier / keyword)
        if rest.chars().next().map(|c| c.is_alphabetic() || c == '_').unwrap_or(false) {
            let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
            let word = &rest[..end];
            let style = if kw.contains(&word) {
                bold(KW)
            } else if word.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                s(TYPE_C)
            } else if rest[end..].trim_start().starts_with('(') {
                s(FUNC)
            } else {
                s(NORMAL)
            };
            out.push((word.to_string(), style));
            rest = &rest[end..];
            continue;
        }
        // Punctuation / operator
        let end = rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        let ch = &rest[..end];
        let col = match ch {
            "(" | ")" | "{" | "}" | "[" | "]" => PUNCT,
            "+" | "-" | "*" | "/" | "=" | "<" | ">" | "!" | "&" | "|" => PUNCT,
            _ => NORMAL,
        };
        out.push((ch.to_string(), s(col)));
        rest = &rest[end..];
    }
}
