//! A small, dependency-free syntax highlighter for the languages karcode edits.
//!
//! It returns byte ranges and colors, ready for `CodeEditor::colors`. It is deliberately a
//! lexer, not a parser: enough to make code readable, never a reason to refuse to open a file.

use std::ops::Range;
use std::path::Path;

use kargui::{Color, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Rust,
    JavaScript,
    TypeScript,
    Python,
    Json,
    Html,
    Css,
    Markdown,
    Toml,
    Yaml,
    C,
    Cpp,
    Shell,
    Go,
    Java,
    CSharp,
    Php,
    Ruby,
    Sql,
    Xml,
    Plain,
}

impl Language {
    pub fn from_path(path: &Path) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(lang) = Self::from_file_name(&name) {
            return lang;
        }
        match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "rs" => Self::Rust,
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "ts" | "mts" | "cts" | "tsx" => Self::TypeScript,
            "py" | "pyw" => Self::Python,
            "json" | "jsonc" => Self::Json,
            "html" | "htm" => Self::Html,
            "css" | "scss" | "less" => Self::Css,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "toml" => Self::Toml,
            "yaml" | "yml" => Self::Yaml,
            "c" | "h" => Self::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Self::Cpp,
            "sh" | "bash" | "zsh" | "fish" => Self::Shell,
            "go" => Self::Go,
            "java" => Self::Java,
            "cs" => Self::CSharp,
            "php" => Self::Php,
            "rb" => Self::Ruby,
            "sql" => Self::Sql,
            "xml" | "svg" | "xhtml" => Self::Xml,
            _ => Self::Plain,
        }
    }

    pub fn from_file_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        Some(match name.as_str() {
            "cargo.toml" | "cargo.lock" | "pyproject.toml" | "rust-toolchain.toml" => Self::Toml,
            "dockerfile" | "makefile" | "justfile" | "rakefile" | "gemfile" => Self::Plain,
            "package.json" | "tsconfig.json" | "settings.json" => Self::Json,
            ".gitignore" | ".dockerignore" | ".editorconfig" => Self::Plain,
            _ if name.ends_with(".d.ts") => Self::TypeScript,
            _ => return None,
        })
    }

    /// The name shown in the status bar and the language picker.
    pub fn display(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::Json => "JSON",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Markdown => "Markdown",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Shell => "Shell スクリプト",
            Self::Go => "Go",
            Self::Java => "Java",
            Self::CSharp => "C#",
            Self::Php => "PHP",
            Self::Ruby => "Ruby",
            Self::Sql => "SQL",
            Self::Xml => "XML",
            Self::Plain => "プレーンテキスト",
        }
    }
}

#[derive(Clone, Copy)]
struct Palette {
    keyword: Color,
    control: Color,
    ty: Color,
    function: Color,
    string: Color,
    number: Color,
    comment: Color,
    variable: Color,
    constant: Color,
    macro_: Color,
    attribute: Color,
    tag: Color,
    property: Color,
}

fn palette(dark: bool) -> Palette {
    if dark {
        // VS Code Dark+ (the colors of the default dark theme).
        Palette {
            keyword: rgb(0x569cd6),
            control: rgb(0xc586c0),
            ty: rgb(0x4ec9b0),
            function: rgb(0xdcdcaa),
            string: rgb(0xce9178),
            number: rgb(0xb5cea8),
            comment: rgb(0x6a9955),
            variable: rgb(0x9cdcfe),
            constant: rgb(0x4fc1ff),
            macro_: rgb(0xd7ba7d),
            attribute: rgb(0xd7ba7d),
            tag: rgb(0x569cd6),
            property: rgb(0x9cdcfe),
        }
    } else {
        // VS Code Light+.
        Palette {
            keyword: rgb(0x0000ff),
            control: rgb(0xaf00db),
            ty: rgb(0x267f99),
            function: rgb(0x795e26),
            string: rgb(0xa31515),
            number: rgb(0x098658),
            comment: rgb(0x008000),
            variable: rgb(0x001080),
            constant: rgb(0x0070c1),
            macro_: rgb(0xaf00db),
            attribute: rgb(0xff0000),
            tag: rgb(0x800000),
            property: rgb(0x001080),
        }
    }
}

/// Colors every part of `text` the highlighter understands. The ranges are sorted, do not
/// overlap, and always fall on character boundaries.
pub fn highlight(text: &str, language: Language, dark: bool) -> Vec<(Range<usize>, Color)> {
    if text.is_empty() || language == Language::Plain {
        return Vec::new();
    }
    let p = palette(dark);
    let mut out = match language {
        Language::Markdown => markdown(text, p, dark),
        Language::Html | Language::Xml => markup(text, language, p),
        Language::Json => json(text, p),
        Language::Css => css(text, p),
        Language::Toml | Language::Yaml => key_values(text, language, p),
        Language::Sql => sql(text, p),
        _ => code(text, language, p),
    };
    clean(text, &mut out);
    out
}

/// The language of a fenced code block in Markdown (` ```rust `).
fn fence_language(info: &str) -> Option<Language> {
    let word = info.split_whitespace().next()?.to_ascii_lowercase();
    Some(match word.as_str() {
        "rust" | "rs" => Language::Rust,
        "js" | "javascript" => Language::JavaScript,
        "ts" | "typescript" => Language::TypeScript,
        "py" | "python" => Language::Python,
        "json" => Language::Json,
        "html" => Language::Html,
        "css" => Language::Css,
        "toml" => Language::Toml,
        "yaml" | "yml" => Language::Yaml,
        "c" => Language::C,
        "cpp" | "c++" => Language::Cpp,
        "sh" | "bash" | "shell" => Language::Shell,
        "go" => Language::Go,
        "java" => Language::Java,
        "cs" | "csharp" => Language::CSharp,
        "php" => Language::Php,
        "rb" | "ruby" => Language::Ruby,
        "sql" => Language::Sql,
        "xml" => Language::Xml,
        "md" | "markdown" => Language::Markdown,
        _ => Language::Plain,
    })
}

fn clean(text: &str, out: &mut Vec<(Range<usize>, Color)>) {
    out.retain(|(r, _)| r.start < r.end && r.end <= text.len());
    out.sort_by_key(|(r, _)| (r.start, r.end));
    let mut last = 0;
    let mut kept = Vec::with_capacity(out.len());
    for (mut r, color) in out.drain(..) {
        if r.start < last {
            r.start = last;
        }
        while r.start < r.end && !text.is_char_boundary(r.start) {
            r.start += 1;
        }
        while r.end > r.start && !text.is_char_boundary(r.end) {
            r.end -= 1;
        }
        if r.start < r.end && r.start >= last {
            last = r.end;
            kept.push((r, color));
        }
    }
    *out = kept;
}

fn byte(text: &str, i: usize) -> u8 {
    text.as_bytes().get(i).copied().unwrap_or(0)
}

fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..)?.chars().next()
}

fn starts(text: &str, i: usize, needle: &str) -> bool {
    text.as_bytes().get(i..i + needle.len()) == Some(needle.as_bytes())
}

fn next_non_space(text: &str, mut i: usize) -> Option<u8> {
    while i < text.len() {
        let c = byte(text, i);
        if c.is_ascii_whitespace() {
            i += 1;
        } else {
            return Some(c);
        }
    }
    None
}

fn ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

fn scan_ident(text: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(text, i) {
        if ident_continue(c) {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    i
}

fn scan_quoted(text: &str, mut i: usize, quote: u8, multiline: bool) -> usize {
    i += 1;
    while i < text.len() {
        let c = byte(text, i);
        if c == b'\\' {
            i += 2;
        } else if c == quote {
            return i + 1;
        } else if c == b'\n' && !multiline {
            return i;
        } else {
            i += 1;
        }
    }
    text.len()
}

fn scan_triple(text: &str, i: usize, quote: u8) -> usize {
    let needle = [quote, quote, quote];
    let mut j = i + 3;
    while j + 2 < text.len() {
        if text.as_bytes()[j..j + 3] == needle {
            return j + 3;
        }
        j += 1;
    }
    text.len()
}

fn scan_raw_rust(text: &str, i: usize) -> Option<usize> {
    // r"..." / r#"..."# / br"..." / br#"..."#
    let mut j = i;
    if starts(text, j, "br") || starts(text, j, "rb") {
        j += 2;
    } else if starts(text, j, "r") {
        j += 1;
    } else {
        return None;
    }
    let mut hashes = 0;
    while byte(text, j) == b'#' {
        hashes += 1;
        j += 1;
    }
    if byte(text, j) != b'"' {
        return None;
    }
    j += 1;
    let mut end = j;
    while end < text.len() {
        if byte(text, end) == b'"' {
            let mut k = end + 1;
            let mut n = 0;
            while n < hashes && byte(text, k) == b'#' {
                n += 1;
                k += 1;
            }
            if n == hashes {
                return Some(k);
            }
        }
        end += 1;
    }
    Some(text.len())
}

fn scan_number(text: &str, mut i: usize) -> usize {
    let n = text.len();
    while i < n {
        let c = byte(text, i);
        if c.is_ascii_alphanumeric() || c == b'.' || c == b'_' {
            i += 1;
        } else if (c == b'+' || c == b'-') && i > 0 && matches!(byte(text, i - 1), b'e' | b'E') {
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn code(text: &str, lang: Language, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    let n = text.len();
    let mut line_start = true;
    while i < n {
        let c = char_at(text, i).unwrap_or(' ');
        if c == '\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        let at_line_start = line_start;
        line_start = false;

        // Comments.
        let line_comment = match lang {
            Language::Rust
            | Language::JavaScript
            | Language::TypeScript
            | Language::C
            | Language::Cpp
            | Language::Go
            | Language::Java
            | Language::CSharp
            | Language::Php => starts(text, i, "//"),
            Language::Python
            | Language::Shell
            | Language::Ruby
            | Language::Toml
            | Language::Yaml => byte(text, i) == b'#',
            Language::Sql => starts(text, i, "--"),
            _ => false,
        };
        if line_comment {
            let end = text[i..].find('\n').map_or(n, |k| i + k);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if starts(text, i, "/*") {
            let end = text[i + 2..].find("*/").map_or(n, |k| i + 2 + k + 2);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }

        // C/C++ preprocessor lines.
        if matches!(lang, Language::C | Language::Cpp) && c == '#' && at_line_start {
            let end = text[i..].find('\n').map_or(n, |k| i + k);
            out.push((i..end, p.macro_));
            i = end;
            continue;
        }

        // Rust attributes (#[..] and #![..]).
        if lang == Language::Rust && c == '#' {
            let mut j = i + 1;
            if byte(text, j) == b'!' {
                j += 1;
            }
            if byte(text, j) == b'[' {
                let mut depth = 0;
                let mut k = j;
                while k < n {
                    match byte(text, k) {
                        b'[' => depth += 1,
                        b']' => {
                            depth -= 1;
                            if depth == 0 {
                                k += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    k += 1;
                }
                out.push((i..k.min(n), p.attribute));
                i = k.min(n);
                continue;
            }
        }

        // Rust raw and byte strings.
        if lang == Language::Rust {
            if let Some(end) = scan_raw_rust(text, i) {
                out.push((i..end, p.string));
                i = end;
                continue;
            }
            if (c == 'b' || c == 'c') && byte(text, i + 1) == b'"' {
                let end = scan_quoted(text, i + 1, b'"', false);
                out.push((i..end, p.string));
                i = end;
                continue;
            }
        }

        // Strings.
        let triple = matches!(lang, Language::Python)
            && (starts(text, i, "\"\"\"") || starts(text, i, "'''"));
        if triple {
            let end = scan_triple(text, i, byte(text, i));
            out.push((i..end, p.string));
            i = end;
            continue;
        }
        let quote = match c {
            '"' => Some(b'"'),
            '\'' => Some(b'\''),
            '`' if matches!(
                lang,
                Language::JavaScript | Language::TypeScript | Language::Sql
            ) =>
            {
                Some(b'`')
            }
            _ => None,
        };
        if let Some(q) = quote {
            // Rust lifetimes ('a) are not strings; a char literal has a closing quote.
            if lang == Language::Rust && q == b'\'' {
                let after = scan_ident(text, i + 1);
                if after > i + 1 && byte(text, after) != b'\'' {
                    out.push((i..after, p.ty));
                    i = after;
                    continue;
                }
            }
            let multiline = matches!(
                lang,
                Language::JavaScript | Language::TypeScript | Language::Python | Language::Php
            );
            let end = scan_quoted(text, i, q, multiline);
            out.push((i..end, p.string));
            i = end;
            continue;
        }

        // Numbers.
        if c.is_ascii_digit() {
            let end = scan_number(text, i);
            out.push((i..end, p.number));
            i = end;
            continue;
        }

        // Shell variables.
        if lang == Language::Shell && c == '$' {
            let end = if byte(text, i + 1) == b'{' {
                text[i + 2..].find('}').map_or(n, |k| i + 2 + k + 1)
            } else if byte(text, i + 1) == b'(' {
                let mut depth = 0;
                let mut k = i + 1;
                while k < n {
                    match byte(text, k) {
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                k += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    k += 1;
                }
                k
            } else {
                scan_ident(text, i + 1)
            };
            if end > i + 1 {
                out.push((i..end, p.variable));
                i = end;
                continue;
            }
        }

        // Words.
        if ident_start(c) {
            let end = scan_ident(text, i);
            let word = &text[i..end];
            let next = next_non_space(text, end);
            let color = if is_control(lang, word) {
                p.control
            } else if is_keyword(lang, word) {
                p.keyword
            } else if is_constant(lang, word) {
                p.constant
            } else if is_type(lang, word) || looks_like_type(word) {
                p.ty
            } else if lang == Language::Rust && next == Some(b'!') {
                p.macro_
            } else if next == Some(b'(') {
                p.function
            } else {
                p.variable
            };
            out.push((i..end, color));
            i = end;
            continue;
        }

        i += c.len_utf8();
    }
    out
}

fn is_control(lang: Language, w: &str) -> bool {
    let common = matches!(
        w,
        "if" | "else"
            | "for"
            | "while"
            | "loop"
            | "match"
            | "switch"
            | "case"
            | "default"
            | "return"
            | "break"
            | "continue"
            | "throw"
            | "try"
            | "catch"
            | "finally"
            | "do"
            | "in"
            | "yield"
            | "await"
            | "async"
            | "select"
            | "defer"
            | "go"
            | "guard"
            | "unless"
            | "until"
            | "when"
    );
    match lang {
        Language::Python => {
            common
                || matches!(
                    w,
                    "elif"
                        | "except"
                        | "raise"
                        | "with"
                        | "pass"
                        | "assert"
                        | "del"
                        | "global"
                        | "nonlocal"
                        | "lambda"
                )
        }
        Language::Shell => {
            common || matches!(w, "then" | "fi" | "done" | "esac" | "elif" | "function")
        }
        Language::Ruby => {
            common
                || matches!(
                    w,
                    "elsif" | "rescue" | "ensure" | "begin" | "end" | "redo" | "retry"
                )
        }
        Language::Sql => matches!(
            w.to_ascii_lowercase().as_str(),
            "select"
                | "from"
                | "where"
                | "insert"
                | "update"
                | "delete"
                | "join"
                | "on"
                | "group"
                | "order"
                | "having"
                | "limit"
                | "offset"
                | "union"
                | "case"
                | "when"
                | "then"
                | "else"
                | "end"
        ),
        _ => common,
    }
}

fn is_keyword(lang: Language, w: &str) -> bool {
    match lang {
        Language::Rust => matches!(
            w,
            "as" | "const"
                | "crate"
                | "dyn"
                | "enum"
                | "extern"
                | "fn"
                | "impl"
                | "let"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "self"
                | "Self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "type"
                | "unsafe"
                | "use"
                | "where"
                | "union"
                | "macro_rules"
                | "macro"
                | "abstract"
                | "become"
                | "box"
                | "final"
                | "override"
                | "priv"
                | "typeof"
                | "unsized"
                | "virtual"
        ),
        Language::JavaScript | Language::TypeScript => matches!(
            w,
            "var"
                | "let"
                | "const"
                | "function"
                | "class"
                | "extends"
                | "implements"
                | "interface"
                | "type"
                | "enum"
                | "namespace"
                | "module"
                | "import"
                | "export"
                | "from"
                | "as"
                | "of"
                | "new"
                | "this"
                | "super"
                | "static"
                | "get"
                | "set"
                | "public"
                | "private"
                | "protected"
                | "readonly"
                | "abstract"
                | "declare"
                | "keyof"
                | "infer"
                | "is"
                | "satisfies"
                | "instanceof"
                | "typeof"
                | "void"
                | "delete"
        ),
        Language::Python => matches!(
            w,
            "def"
                | "class"
                | "import"
                | "from"
                | "as"
                | "with"
                | "lambda"
                | "global"
                | "nonlocal"
                | "and"
                | "or"
                | "not"
                | "is"
                | "in"
                | "None"
                | "True"
                | "False"
        ),
        Language::C | Language::Cpp => matches!(
            w,
            "auto"
                | "break"
                | "case"
                | "char"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "double"
                | "else"
                | "enum"
                | "extern"
                | "float"
                | "for"
                | "goto"
                | "if"
                | "inline"
                | "int"
                | "long"
                | "register"
                | "restrict"
                | "return"
                | "short"
                | "signed"
                | "sizeof"
                | "static"
                | "struct"
                | "switch"
                | "typedef"
                | "union"
                | "unsigned"
                | "void"
                | "volatile"
                | "while"
                | "class"
                | "namespace"
                | "template"
                | "typename"
                | "public"
                | "private"
                | "protected"
                | "virtual"
                | "override"
                | "using"
                | "new"
                | "delete"
                | "this"
                | "nullptr"
                | "constexpr"
                | "concept"
                | "requires"
                | "noexcept"
                | "throw"
                | "try"
                | "catch"
        ),
        Language::Go => matches!(
            w,
            "package"
                | "import"
                | "func"
                | "type"
                | "struct"
                | "interface"
                | "map"
                | "chan"
                | "var"
                | "const"
                | "range"
                | "go"
                | "defer"
                | "select"
                | "fallthrough"
                | "nil"
                | "true"
                | "false"
        ),
        Language::Java | Language::CSharp => matches!(
            w,
            "abstract"
                | "class"
                | "const"
                | "enum"
                | "extends"
                | "final"
                | "implements"
                | "import"
                | "interface"
                | "namespace"
                | "new"
                | "package"
                | "private"
                | "protected"
                | "public"
                | "static"
                | "struct"
                | "this"
                | "throw"
                | "throws"
                | "try"
                | "using"
                | "var"
                | "virtual"
                | "override"
                | "readonly"
                | "async"
                | "await"
                | "void"
                | "int"
                | "string"
                | "bool"
                | "double"
                | "float"
                | "long"
                | "char"
                | "byte"
                | "short"
                | "decimal"
                | "object"
                | "dynamic"
        ),
        Language::Php => matches!(
            w,
            "abstract"
                | "and"
                | "array"
                | "as"
                | "break"
                | "callable"
                | "case"
                | "catch"
                | "class"
                | "clone"
                | "const"
                | "continue"
                | "declare"
                | "default"
                | "do"
                | "echo"
                | "else"
                | "elseif"
                | "empty"
                | "enddeclare"
                | "endfor"
                | "endforeach"
                | "endif"
                | "endswitch"
                | "endwhile"
                | "eval"
                | "exit"
                | "extends"
                | "final"
                | "finally"
                | "fn"
                | "for"
                | "foreach"
                | "function"
                | "global"
                | "goto"
                | "if"
                | "implements"
                | "include"
                | "include_once"
                | "instanceof"
                | "insteadof"
                | "interface"
                | "isset"
                | "list"
                | "match"
                | "namespace"
                | "new"
                | "or"
                | "print"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "require"
                | "require_once"
                | "return"
                | "static"
                | "switch"
                | "throw"
                | "trait"
                | "try"
                | "unset"
                | "use"
                | "var"
                | "while"
                | "xor"
                | "yield"
        ),
        Language::Ruby => matches!(
            w,
            "alias"
                | "and"
                | "begin"
                | "break"
                | "case"
                | "class"
                | "def"
                | "defined?"
                | "do"
                | "else"
                | "elsif"
                | "end"
                | "ensure"
                | "false"
                | "for"
                | "if"
                | "in"
                | "module"
                | "next"
                | "nil"
                | "not"
                | "or"
                | "redo"
                | "rescue"
                | "retry"
                | "return"
                | "self"
                | "super"
                | "then"
                | "true"
                | "undef"
                | "unless"
                | "until"
                | "when"
                | "while"
                | "yield"
                | "attr_accessor"
                | "attr_reader"
                | "attr_writer"
                | "require"
                | "require_relative"
                | "include"
                | "extend"
                | "prepend"
                | "private"
                | "protected"
                | "public"
        ),
        Language::Sql => false,
        Language::Shell => matches!(
            w,
            "if" | "then"
                | "else"
                | "elif"
                | "fi"
                | "for"
                | "in"
                | "do"
                | "done"
                | "case"
                | "esac"
                | "while"
                | "until"
                | "function"
                | "select"
                | "time"
                | "coproc"
                | "export"
                | "local"
                | "readonly"
                | "declare"
                | "typeset"
                | "unset"
                | "shift"
                | "source"
                | "alias"
                | "unalias"
                | "eval"
                | "exec"
                | "trap"
                | "set"
                | "return"
                | "exit"
                | "break"
                | "continue"
        ),
        _ => false,
    }
}

fn is_type(lang: Language, w: &str) -> bool {
    match lang {
        Language::Rust => matches!(
            w,
            "bool"
                | "char"
                | "str"
                | "String"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "f32"
                | "f64"
                | "Vec"
                | "Option"
                | "Result"
                | "Box"
                | "Rc"
                | "Arc"
                | "RefCell"
                | "Cell"
                | "HashMap"
                | "HashSet"
                | "BTreeMap"
                | "BTreeSet"
                | "Cow"
                | "Path"
                | "PathBuf"
                | "OsStr"
                | "OsString"
                | "Self"
        ),
        Language::JavaScript | Language::TypeScript => matches!(
            w,
            "string"
                | "number"
                | "boolean"
                | "any"
                | "unknown"
                | "never"
                | "object"
                | "symbol"
                | "bigint"
                | "void"
                | "Array"
                | "Promise"
                | "Map"
                | "Set"
                | "Date"
                | "RegExp"
                | "Error"
        ),
        Language::Python => matches!(
            w,
            "int"
                | "float"
                | "str"
                | "bool"
                | "list"
                | "dict"
                | "set"
                | "tuple"
                | "bytes"
                | "object"
                | "type"
                | "Exception"
                | "BaseException"
        ),
        Language::C | Language::Cpp => matches!(
            w,
            "bool"
                | "char"
                | "short"
                | "int"
                | "long"
                | "float"
                | "double"
                | "void"
                | "size_t"
                | "ssize_t"
                | "int8_t"
                | "int16_t"
                | "int32_t"
                | "int64_t"
                | "uint8_t"
                | "uint16_t"
                | "uint32_t"
                | "uint64_t"
                | "string"
                | "vector"
                | "map"
                | "set"
                | "unique_ptr"
                | "shared_ptr"
                | "optional"
        ),
        Language::Go => matches!(
            w,
            "bool"
                | "byte"
                | "complex64"
                | "complex128"
                | "error"
                | "float32"
                | "float64"
                | "int"
                | "int8"
                | "int16"
                | "int32"
                | "int64"
                | "rune"
                | "string"
                | "uint"
                | "uint8"
                | "uint16"
                | "uint32"
                | "uint64"
                | "uintptr"
        ),
        Language::Java => matches!(
            w,
            "boolean"
                | "byte"
                | "char"
                | "double"
                | "float"
                | "int"
                | "long"
                | "short"
                | "void"
                | "String"
                | "Object"
                | "List"
                | "Map"
                | "Set"
                | "Optional"
        ),
        Language::CSharp => matches!(
            w,
            "bool"
                | "byte"
                | "char"
                | "decimal"
                | "double"
                | "float"
                | "int"
                | "long"
                | "object"
                | "sbyte"
                | "short"
                | "string"
                | "uint"
                | "ulong"
                | "ushort"
                | "void"
                | "var"
                | "List"
                | "Dictionary"
                | "Task"
        ),
        Language::Php => matches!(
            w,
            "bool"
                | "int"
                | "float"
                | "string"
                | "array"
                | "object"
                | "callable"
                | "iterable"
                | "void"
                | "mixed"
                | "never"
        ),
        Language::Ruby => matches!(
            w,
            "Integer"
                | "Float"
                | "String"
                | "Array"
                | "Hash"
                | "Symbol"
                | "Proc"
                | "Class"
                | "Module"
        ),
        Language::Sql => matches!(
            w.to_ascii_lowercase().as_str(),
            "int"
                | "integer"
                | "bigint"
                | "smallint"
                | "varchar"
                | "char"
                | "text"
                | "date"
                | "timestamp"
                | "boolean"
                | "bool"
                | "decimal"
                | "numeric"
                | "real"
                | "double"
                | "float"
                | "blob"
                | "json"
                | "uuid"
        ),
        _ => false,
    }
}

fn is_constant(lang: Language, w: &str) -> bool {
    match lang {
        Language::Rust => matches!(w, "true" | "false" | "None" | "Some" | "Ok" | "Err"),
        Language::Python => matches!(w, "True" | "False" | "None" | "NotImplemented" | "Ellipsis"),
        Language::JavaScript | Language::TypeScript => matches!(
            w,
            "true" | "false" | "null" | "undefined" | "NaN" | "Infinity"
        ),
        Language::C | Language::Cpp => matches!(w, "true" | "false" | "NULL" | "nullptr"),
        Language::Go => matches!(w, "true" | "false" | "nil" | "iota"),
        Language::Java | Language::CSharp => matches!(w, "true" | "false" | "null"),
        Language::Php => matches!(w, "true" | "false" | "null" | "TRUE" | "FALSE" | "NULL"),
        Language::Ruby => matches!(w, "true" | "false" | "nil"),
        Language::Sql => matches!(w.to_ascii_lowercase().as_str(), "true" | "false" | "null"),
        _ => false,
    }
}

fn looks_like_type(w: &str) -> bool {
    let mut chars = w.chars();
    match chars.next() {
        Some(c) if c.is_uppercase() => {
            // ALL_CAPS names are constants, not types.
            !w.chars().any(|c| c.is_lowercase())
        }
        _ => false,
    }
}

fn json(text: &str, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let c = char_at(text, i).unwrap_or(' ');
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if starts(text, i, "//") {
            let end = text[i..].find('\n').map_or(text.len(), |k| i + k);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if starts(text, i, "/*") {
            let end = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |k| i + 2 + k + 2);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if c == '"' {
            let end = scan_quoted(text, i, b'"', false);
            let color = if next_non_space(text, end) == Some(b':') {
                p.property
            } else {
                p.string
            };
            out.push((i..end, color));
            i = end;
            continue;
        }
        if c.is_ascii_digit() || (c == '-' && byte(text, i + 1).is_ascii_digit()) {
            let end = scan_number(text, i + 1);
            out.push((i..end, p.number));
            i = end;
            continue;
        }
        if ident_start(c) {
            let end = scan_ident(text, i);
            let word = &text[i..end];
            let color = if is_constant(Language::JavaScript, word) {
                p.constant
            } else {
                p.variable
            };
            out.push((i..end, color));
            i = end;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

fn key_values(text: &str, lang: Language, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let line_end = line_start + line.len();
        let body = line.strip_suffix('\n').unwrap_or(line);
        let body_end = line_start + body.len();
        let mut i = 0;
        while i < body.len() {
            let c = char_at(body, i).unwrap_or(' ');
            if c.is_whitespace() {
                i += c.len_utf8();
                continue;
            }
            if c == '#' {
                out.push((line_start + i..body_end, p.comment));
                break;
            }
            if c == '"' || c == '\'' {
                let end = scan_quoted(body, i, c as u8, false);
                out.push((line_start + i..line_start + end, p.string));
                i = end;
                continue;
            }
            if lang == Language::Toml && c == '[' {
                let end = body[i..].find(']').map_or(body.len(), |k| i + k + 1);
                out.push((line_start + i..line_start + end, p.ty));
                i = end;
                continue;
            }
            if c.is_ascii_digit() || (c == '-' && byte(body, i + 1).is_ascii_digit()) {
                let end = scan_number(body, i + 1);
                out.push((line_start + i..line_start + end, p.number));
                i = end;
                continue;
            }
            if ident_start(c) {
                let end = scan_ident(body, i);
                let word = &body[i..end];
                let mut k = end;
                while k < body.len() && byte(body, k).is_ascii_whitespace() {
                    k += 1;
                }
                let is_key = match lang {
                    Language::Yaml => byte(body, k) == b':',
                    Language::Toml => byte(body, k) == b'=',
                    _ => false,
                };
                let color = if is_key {
                    p.property
                } else if is_constant(Language::Yaml, word) || is_constant(Language::Toml, word) {
                    p.constant
                } else {
                    p.string
                };
                out.push((line_start + i..line_start + end, color));
                i = end;
                continue;
            }
            i += c.len_utf8();
        }
        line_start = line_end;
    }
    out
}

fn css(text: &str, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut depth = 0usize;
    while i < text.len() {
        let c = char_at(text, i).unwrap_or(' ');
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if starts(text, i, "/*") {
            let end = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |k| i + 2 + k + 2);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if c == '"' || c == '\'' {
            let end = scan_quoted(text, i, c as u8, false);
            out.push((i..end, p.string));
            i = end;
            continue;
        }
        if c == '{' {
            depth += 1;
            i += 1;
            continue;
        }
        if c == '}' {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if c == '@' {
            let end = scan_ident(text, i + 1);
            out.push((i..end, p.keyword));
            i = end;
            continue;
        }
        if c == '#' {
            let end = scan_ident(text, i + 1);
            out.push((i..end, p.constant));
            i = end;
            continue;
        }
        if c.is_ascii_digit() {
            let end = scan_number(text, i);
            out.push((i..end, p.number));
            i = end;
            continue;
        }
        if ident_start(c) {
            let end = scan_ident(text, i);
            let word = &text[i..end];
            let mut k = end;
            while k < text.len() && byte(text, k).is_ascii_whitespace() {
                k += 1;
            }
            let color = if byte(text, k) == b':' && depth > 0 {
                p.property
            } else if matches!(
                word,
                "important"
                    | "inherit"
                    | "initial"
                    | "unset"
                    | "none"
                    | "auto"
                    | "flex"
                    | "grid"
                    | "block"
                    | "inline"
                    | "absolute"
                    | "relative"
                    | "fixed"
                    | "solid"
                    | "dashed"
                    | "transparent"
            ) {
                p.constant
            } else if depth == 0 {
                p.tag
            } else {
                p.variable
            };
            out.push((i..end, color));
            i = end;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

fn sql(text: &str, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let c = char_at(text, i).unwrap_or(' ');
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if starts(text, i, "--") {
            let end = text[i..].find('\n').map_or(text.len(), |k| i + k);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if starts(text, i, "/*") {
            let end = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |k| i + 2 + k + 2);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if c == '\'' || c == '"' || c == '`' {
            let end = scan_quoted(text, i, c as u8, true);
            out.push((i..end, p.string));
            i = end;
            continue;
        }
        if c.is_ascii_digit() {
            let end = scan_number(text, i);
            out.push((i..end, p.number));
            i = end;
            continue;
        }
        if ident_start(c) {
            let end = scan_ident(text, i);
            let word = text[i..end].to_ascii_lowercase();
            let color = if is_control(Language::Sql, &word) {
                p.control
            } else if is_keyword_sql(&word) {
                p.keyword
            } else if is_type(Language::Sql, &word) {
                p.ty
            } else if is_constant(Language::Sql, &word) {
                p.constant
            } else if next_non_space(text, end) == Some(b'(') {
                p.function
            } else {
                p.variable
            };
            out.push((i..end, color));
            i = end;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

fn is_keyword_sql(w: &str) -> bool {
    matches!(
        w,
        "create"
            | "table"
            | "alter"
            | "drop"
            | "index"
            | "view"
            | "trigger"
            | "primary"
            | "key"
            | "foreign"
            | "references"
            | "unique"
            | "not"
            | "null"
            | "and"
            | "or"
            | "as"
            | "distinct"
            | "all"
            | "into"
            | "values"
            | "set"
            | "by"
            | "asc"
            | "desc"
            | "inner"
            | "left"
            | "right"
            | "full"
            | "outer"
            | "cross"
            | "natural"
            | "using"
            | "exists"
            | "between"
            | "like"
            | "ilike"
            | "is"
            | "in"
            | "with"
            | "recursive"
            | "window"
            | "partition"
            | "over"
            | "returning"
            | "conflict"
            | "do"
            | "nothing"
            | "if"
            | "begin"
            | "commit"
            | "rollback"
            | "transaction"
            | "grant"
            | "revoke"
            | "schema"
            | "database"
            | "constraint"
            | "check"
            | "default"
            | "auto_increment"
            | "serial"
            | "sequence"
            | "cast"
            | "interval"
            | "extract"
    )
}

fn markup(text: &str, lang: Language, p: Palette) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if starts(text, i, "<!--") {
            let end = text[i + 4..]
                .find("-->")
                .map_or(text.len(), |k| i + 4 + k + 3);
            out.push((i..end, p.comment));
            i = end;
            continue;
        }
        if starts(text, i, "<![CDATA[") {
            let end = text[i + 9..]
                .find("]]>")
                .map_or(text.len(), |k| i + 9 + k + 3);
            out.push((i..end, p.string));
            i = end;
            continue;
        }
        if byte(text, i) == b'<' {
            let tag_start = i;
            let mut j = i + 1;
            let closing = byte(text, j) == b'/';
            if closing {
                j += 1;
            }
            if byte(text, j) == b'!' || byte(text, j) == b'?' {
                let end = text[j..].find('>').map_or(text.len(), |k| j + k + 1);
                out.push((tag_start..end, p.attribute));
                i = end;
                continue;
            }
            let name_start = j;
            j = scan_ident(text, j);
            if j == name_start {
                i += 1;
                continue;
            }
            let name = text[name_start..j].to_ascii_lowercase();
            out.push((name_start..j, p.tag));
            let mut tag_end = j;
            while j < text.len() {
                let c = char_at(text, j).unwrap_or(' ');
                if c.is_whitespace() {
                    j += c.len_utf8();
                    continue;
                }
                if c == '>' {
                    tag_end = j + 1;
                    break;
                }
                if c == '/' && byte(text, j + 1) == b'>' {
                    tag_end = j + 2;
                    break;
                }
                if ident_start(c) {
                    let end = scan_ident(text, j);
                    out.push((j..end, p.attribute));
                    j = end;
                    continue;
                }
                if c == '=' {
                    j += 1;
                    while j < text.len() && byte(text, j).is_ascii_whitespace() {
                        j += 1;
                    }
                    if byte(text, j) == b'"' || byte(text, j) == b'\'' {
                        let q = byte(text, j);
                        let end = scan_quoted(text, j, q, true);
                        out.push((j..end, p.string));
                        j = end;
                    } else {
                        let end = j;
                        while j < text.len()
                            && !byte(text, j).is_ascii_whitespace()
                            && byte(text, j) != b'>'
                        {
                            j += 1;
                        }
                        out.push((end..j, p.string));
                    }
                    continue;
                }
                j += c.len_utf8();
            }
            i = tag_end;
            // Script and style bodies get their own language.
            if !closing && (name == "script" || name == "style") {
                let close = format!("</{name}");
                if let Some(k) = text[i..].to_ascii_lowercase().find(&close) {
                    let inner_end = i + k;
                    let inner_lang = if name == "script" {
                        Language::JavaScript
                    } else {
                        Language::Css
                    };
                    let mut inner = if inner_lang == Language::Css {
                        css(&text[i..inner_end], p)
                    } else {
                        code(&text[i..inner_end], inner_lang, p)
                    };
                    for (r, _) in &mut inner {
                        r.start += i;
                        r.end += i;
                    }
                    out.append(&mut inner);
                    i = inner_end;
                }
            }
            continue;
        }
        if lang == Language::Html && byte(text, i) == b'&' {
            if let Some(k) = text[i..].find(';') {
                if k <= 12 {
                    out.push((i..i + k + 1, p.constant));
                    i += k + 1;
                    continue;
                }
            }
        }
        i += char_at(text, i).map_or(1, char::len_utf8);
    }
    out
}

fn markdown(text: &str, p: Palette, dark: bool) -> Vec<(Range<usize>, Color)> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut in_fence: Option<(Language, usize)> = None;
    for line in text.split_inclusive('\n') {
        let start = i;
        let body = line.strip_suffix('\n').unwrap_or(line);
        let end = start + body.len();
        let trimmed = body.trim_start();
        let indent = body.len() - trimmed.len();
        if let Some((lang, fence_start)) = in_fence {
            let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
            if is_fence {
                let mut inner = highlight(&text[fence_start..start], lang, dark);
                for (r, _) in &mut inner {
                    r.start += fence_start;
                    r.end += fence_start;
                }
                out.append(&mut inner);
                out.push((start + indent..end, p.comment));
                in_fence = None;
            }
            i += line.len();
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let info = trimmed.trim_start_matches(['`', '~']).trim();
            let lang = fence_language(info).unwrap_or(Language::Plain);
            out.push((start + indent..end, p.comment));
            in_fence = Some((lang, i + line.len()));
            i += line.len();
            continue;
        }
        if trimmed.starts_with('#') {
            out.push((start + indent..end, p.keyword));
            i += line.len();
            continue;
        }
        if trimmed.starts_with('>') {
            out.push((start + indent..end, p.comment));
            i += line.len();
            continue;
        }
        if trimmed.starts_with("---") || trimmed.starts_with("***") || trimmed.starts_with("___") {
            out.push((start + indent..end, p.comment));
            i += line.len();
            continue;
        }
        if let Some(marker) = list_marker(trimmed) {
            out.push((start + indent..start + indent + marker, p.keyword));
        }
        // Inline code, emphasis, links and HTML comments.
        let mut j = 0;
        while j < body.len() {
            let c = char_at(body, j).unwrap_or(' ');
            if c == '`' {
                let end_code = body[j + 1..]
                    .find('`')
                    .map_or(body.len(), |k| j + 1 + k + 1);
                out.push((start + j..start + end_code, p.string));
                j = end_code;
                continue;
            }
            if c == '<' {
                if starts(body, j, "<!--") {
                    let end_c = body[j + 4..]
                        .find("-->")
                        .map_or(body.len(), |k| j + 4 + k + 3);
                    out.push((start + j..start + end_c, p.comment));
                    j = end_c;
                    continue;
                }
                let end_tag = body[j..].find('>').map_or(body.len(), |k| j + k + 1);
                out.push((start + j..start + end_tag, p.tag));
                j = end_tag;
                continue;
            }
            if c == '[' {
                if let Some(close) = body[j..].find("](") {
                    let text_end = j + close;
                    if let Some(paren) = body[text_end + 2..].find(')') {
                        let url_end = text_end + 2 + paren;
                        out.push((start + j + 1..start + text_end, p.variable));
                        out.push((start + text_end + 2..start + url_end, p.string));
                        j = url_end + 1;
                        continue;
                    }
                }
            }
            if c == '*' || c == '_' {
                let marker = if starts(body, j, "**") || starts(body, j, "__") {
                    2
                } else {
                    1
                };
                let needle = &body[j..j + marker];
                if let Some(k) = body[j + marker..].find(needle) {
                    let inner_end = j + marker + k;
                    out.push((start + j..start + inner_end + marker, p.function));
                    j = inner_end + marker;
                    continue;
                }
            }
            j += c.len_utf8();
        }
        i += line.len();
    }
    if let Some((lang, fence_start)) = in_fence {
        let mut inner = highlight(&text[fence_start..], lang, dark);
        for (r, _) in &mut inner {
            r.start += fence_start;
            r.end += fence_start;
        }
        out.append(&mut inner);
    }
    out
}

fn list_marker(line: &str) -> Option<usize> {
    let b = line.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1] == b' ' {
        return Some(1);
    }
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && b.get(i) == Some(&b'.') && b.get(i + 1) == Some(&b' ') {
        return Some(i + 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges_ok(text: &str, ranges: &[(Range<usize>, Color)]) {
        let mut last = 0;
        for (r, _) in ranges {
            assert!(r.start < r.end, "empty range {r:?}");
            assert!(r.end <= text.len(), "range past end {r:?} > {}", text.len());
            assert!(
                text.is_char_boundary(r.start) && text.is_char_boundary(r.end),
                "not a boundary: {r:?}"
            );
            assert!(r.start >= last, "overlap at {r:?}");
            last = r.end;
        }
    }

    #[test]
    fn rust_keywords_strings_and_comments() {
        let src = "fn main() {\n    // hi\n    let x = \"a\";\n    println!(\"{x}\");\n}\n";
        let h = highlight(src, Language::Rust, true);
        ranges_ok(src, &h);
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "fn" && *c == palette(true).keyword)
        );
        assert!(h.iter().any(|(r, _)| &src[r.clone()] == "\"a\""));
        assert!(h.iter().any(|(r, _)| src[r.clone()].contains("// hi")));
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "println" && *c == palette(true).macro_)
        );
    }

    #[test]
    fn rust_raw_string_and_lifetime() {
        let src = "let s = r#\"a \" b\"#; fn f<'a>(x: &'a str) {}\n";
        let h = highlight(src, Language::Rust, true);
        ranges_ok(src, &h);
        assert!(h.iter().any(|(r, _)| &src[r.clone()] == "r#\"a \" b\"#"));
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "'a" && *c == palette(true).ty)
        );
    }

    #[test]
    fn json_keys_and_values_differ() {
        let src = "{\"name\": \"karcode\", \"n\": 12, \"ok\": true}";
        let h = highlight(src, Language::Json, true);
        ranges_ok(src, &h);
        let p = palette(true);
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "\"name\"" && *c == p.property)
        );
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "\"karcode\"" && *c == p.string)
        );
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "12" && *c == p.number)
        );
    }

    #[test]
    fn markdown_fence_uses_the_fence_language() {
        let src = "# Title\n\n```rust\nfn main() {}\n```\n";
        let h = highlight(src, Language::Markdown, true);
        ranges_ok(src, &h);
        let p = palette(true);
        assert!(
            h.iter()
                .any(|(r, c)| src[r.clone()].starts_with("# Title") && *c == p.keyword)
        );
        assert!(
            h.iter()
                .any(|(r, c)| &src[r.clone()] == "fn" && *c == p.keyword)
        );
    }

    #[test]
    fn html_tags_attributes_and_script_body() {
        let src = "<div class=\"x\">hi</div>\n<script>let x = 1;</script>\n";
        let h = highlight(src, Language::Html, true);
        ranges_ok(src, &h);
        assert!(h.iter().any(|(r, _)| &src[r.clone()] == "div"));
        assert!(h.iter().any(|(r, _)| &src[r.clone()] == "class"));
        assert!(h.iter().any(|(r, _)| &src[r.clone()] == "let"));
    }

    #[test]
    fn every_language_keeps_ranges_sorted() {
        let samples = [
            ("fn main() { let x: Vec<u8> = vec![]; }", Language::Rust),
            ("const f = (x) => `a${x}`; // c", Language::JavaScript),
            ("def f(x):\n    return x + 1\n", Language::Python),
            ("body { color: #fff; } /* c */", Language::Css),
            ("key = \"value\" # c\n[table]\na = 1\n", Language::Toml),
            ("key: value\nlist:\n  - a\n", Language::Yaml),
            ("SELECT * FROM t WHERE a = 'x';", Language::Sql),
            ("<a href='x'>t</a>", Language::Xml),
            ("# h\n**b** `c` [l](u)", Language::Markdown),
            ("echo \"$HOME\" # c", Language::Shell),
        ];
        for (src, lang) in samples {
            ranges_ok(src, &highlight(src, lang, true));
            ranges_ok(src, &highlight(src, lang, false));
        }
    }
}
