//! A small JavaScript tokenizer, good enough for the static safety scan.
//!
//! It understands comments, string and template literals (including nested `${...}`
//! expressions, whose tokens are emitted normally), regex literals (heuristically, from the
//! previous significant token), identifiers (with `\u` escapes decoded), numbers and punctuation.
//! It does not build a syntax tree.

/// Kind of a token. Literal values are decoded where it matters for the scan.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    /// A `'..'` or `".."` string, with simple escapes decoded.
    Str(String),
    /// A template literal chunk. `plain` is true for a whole template without `${}`.
    Template { text: String, plain: bool },
    Num,
    Regex,
    /// Punctuation; a template substitution opens with the pseudo-punctuator `${`.
    Punct(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    /// 1-based line of the token start.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub line: usize,
    pub message: String,
}

/// Multi-character punctuators we distinguish; everything else is a single character.
const PUNCTS: &[&str] = &[
    "...", "?.", "=>", "++", "--", "&&", "||", "??", "==", "!=", "<=", ">=", "(", ")", "[", "]",
    "{", "}", ".", ",", ";", ":", "?", "=", "+", "-", "*", "/", "%", "<", ">", "!", "~", "&",
    "|", "^", "@", "#",
];

/// Keywords after which a `/` starts a regex rather than a division.
const REGEX_AFTER_KEYWORDS: &[&str] = &[
    "return", "typeof", "instanceof", "in", "of", "new", "delete", "void", "throw", "case", "do",
    "else", "yield", "await",
];

/// Tokenize `src`. Comments and whitespace are dropped.
pub fn tokenize(src: &str) -> Result<Vec<Token>, LexError> {
    Lexer { s: src.chars().collect(), i: 0, line: 1, out: Vec::new(), braces: Vec::new() }.run()
}

struct Lexer {
    s: Vec<char>,
    i: usize,
    line: usize,
    out: Vec<Token>,
    /// One entry per open `{` or `${`: true if it opened a template substitution.
    braces: Vec<bool>,
}

impl Lexer {
    fn peek(&self, k: usize) -> Option<char> {
        self.s.get(self.i + k).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.s.get(self.i).copied()?;
        self.i += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn err<T>(&self, line: usize, message: impl Into<String>) -> Result<T, LexError> {
        Err(LexError { line, message: message.into() })
    }

    fn push(&mut self, tok: Tok, line: usize) {
        self.out.push(Token { tok, line });
    }

    fn run(mut self) -> Result<Vec<Token>, LexError> {
        if self.peek(0) == Some('#') && self.peek(1) == Some('!') {
            while self.peek(0).is_some_and(|c| c != '\n') {
                self.bump();
            }
        }
        while let Some(c) = self.peek(0) {
            let line = self.line;
            if c.is_whitespace() {
                self.bump();
            } else if c == '/' && self.peek(1) == Some('/') {
                while self.peek(0).is_some_and(|c| c != '\n') {
                    self.bump();
                }
            } else if c == '/' && self.peek(1) == Some('*') {
                self.i += 2;
                loop {
                    match self.bump() {
                        None => return self.err(line, "unterminated /* comment"),
                        Some('*') if self.peek(0) == Some('/') => {
                            self.bump();
                            break;
                        }
                        _ => {}
                    }
                }
            } else if c == '"' || c == '\'' {
                let s = self.string(c)?;
                self.push(Tok::Str(s), line);
            } else if c == '`' {
                self.bump();
                self.template(true)?;
            } else if c == '}' && self.braces.last() == Some(&true) {
                self.braces.pop();
                self.bump();
                self.template(false)?;
            } else if c.is_ascii_digit() || (c == '.' && self.peek(1).is_some_and(|d| d.is_ascii_digit())) {
                self.number();
                self.push(Tok::Num, line);
            } else if is_ident_start(c) || c == '\\' {
                let id = self.ident()?;
                self.push(Tok::Ident(id), line);
            } else if c == '/' && self.regex_allowed() {
                self.regex()?;
                self.push(Tok::Regex, line);
            } else {
                let p = self.punct();
                match p {
                    "{" => self.braces.push(false),
                    "}" => {
                        self.braces.pop();
                    }
                    _ => {}
                }
                self.push(Tok::Punct(p), line);
            }
        }
        Ok(self.out)
    }

    fn punct(&mut self) -> &'static str {
        for p in PUNCTS {
            let n = p.chars().count();
            if self.s[self.i..].iter().take(n).copied().eq(p.chars()) {
                // `?.` followed by a digit is a conditional, as in `a?.5:1`.
                if *p == "?." && self.peek(2).is_some_and(|d| d.is_ascii_digit()) {
                    continue;
                }
                for _ in 0..n {
                    self.bump();
                }
                return p;
            }
        }
        // Unknown character: skip it as a generic punctuator.
        self.bump();
        "?"
    }

    fn string(&mut self, quote: char) -> Result<String, LexError> {
        let line = self.line;
        self.bump();
        let mut out = String::new();
        loop {
            match self.bump() {
                None | Some('\n') => return self.err(line, "unterminated string literal"),
                Some(c) if c == quote => return Ok(out),
                Some('\\') => self.escape(&mut out, line)?,
                Some(c) => out.push(c),
            }
        }
    }

    /// Decode one escape sequence (after the backslash) into `out`.
    fn escape(&mut self, out: &mut String, line: usize) -> Result<(), LexError> {
        let decoded = match self.bump() {
            None => return self.err(line, "unterminated escape"),
            Some('n') => Some('\n'),
            Some('t') => Some('\t'),
            Some('r') => Some('\r'),
            Some('\n') => None,
            Some('u') => self.unicode_escape(),
            Some('x') => {
                let hex: String = (0..2).filter_map(|_| self.bump()).collect();
                u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
            }
            Some(c) => Some(c),
        };
        out.extend(decoded);
        Ok(())
    }

    /// Parse the part after `\u`: `XXXX` or `{X...}`.
    fn unicode_escape(&mut self) -> Option<char> {
        let hex: String = if self.peek(0) == Some('{') {
            self.bump();
            let mut h = String::new();
            while let Some(c) = self.bump() {
                if c == '}' {
                    break;
                }
                h.push(c);
            }
            h
        } else {
            (0..4).filter_map(|_| self.bump()).collect()
        };
        u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
    }

    /// Scan a template chunk up to the closing backtick or the next `${`.
    fn template(&mut self, opening: bool) -> Result<(), LexError> {
        let line = self.line;
        let mut text = String::new();
        loop {
            match self.bump() {
                None => return self.err(line, "unterminated template literal"),
                Some('`') => {
                    self.push(Tok::Template { text, plain: opening }, line);
                    return Ok(());
                }
                Some('$') if self.peek(0) == Some('{') => {
                    self.bump();
                    self.braces.push(true);
                    self.push(Tok::Template { text, plain: false }, line);
                    let l = self.line;
                    self.push(Tok::Punct("${"), l);
                    return Ok(());
                }
                Some('\\') => self.escape(&mut text, line)?,
                Some(c) => text.push(c),
            }
        }
    }

    fn number(&mut self) {
        let hex = self.peek(0) == Some('0') && matches!(self.peek(1), Some('x' | 'X'));
        while let Some(c) = self.peek(0) {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
                self.bump();
                if !hex && matches!(c, 'e' | 'E') && matches!(self.peek(0), Some('+' | '-')) {
                    self.bump();
                }
            } else {
                break;
            }
        }
    }

    fn ident(&mut self) -> Result<String, LexError> {
        let line = self.line;
        let mut out = String::new();
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                self.bump();
                if self.bump() != Some('u') {
                    return self.err(line, "invalid escape in identifier");
                }
                match self.unicode_escape() {
                    Some(c) => out.push(c),
                    None => return self.err(line, "invalid \\u escape in identifier"),
                }
            } else if is_ident_part(c) {
                out.push(c);
                self.bump();
            } else {
                break;
            }
        }
        Ok(out)
    }

    /// Decide from the previous token whether `/` starts a regex literal.
    fn regex_allowed(&self) -> bool {
        match self.out.last().map(|t| &t.tok) {
            None => true,
            Some(Tok::Ident(id)) => REGEX_AFTER_KEYWORDS.contains(&id.as_str()),
            Some(Tok::Punct(p)) => !matches!(*p, ")" | "]" | "}" | "++" | "--"),
            Some(Tok::Str(_) | Tok::Template { .. } | Tok::Num | Tok::Regex) => false,
        }
    }

    fn regex(&mut self) -> Result<(), LexError> {
        let line = self.line;
        self.bump();
        let mut in_class = false;
        loop {
            match self.bump() {
                None | Some('\n') => return self.err(line, "unterminated regular expression"),
                Some('\\') => {
                    self.bump();
                }
                Some('[') => in_class = true,
                Some(']') => in_class = false,
                Some('/') if !in_class => break,
                _ => {}
            }
        }
        while self.peek(0).is_some_and(is_ident_part) {
            self.bump();
        }
        Ok(())
    }
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

fn is_ident_part(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || c == '\u{200c}' || c == '\u{200d}'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idents(src: &str) -> Vec<String> {
        tokenize(src)
            .unwrap()
            .into_iter()
            .filter_map(|t| match t.tok {
                Tok::Ident(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn comments_and_strings_hide_words() {
        let src = "// fetch(x)\n/* eval\n document */ const a = 'window' + \"Date\" + `globalThis`;";
        assert_eq!(idents(src), vec!["const", "a"]);
    }

    #[test]
    fn template_substitutions_are_tokenized() {
        let src = "const s = `a ${fetch(`inner ${x}`)} b ${ {k: 1}.k } c`;";
        let ids = idents(src);
        assert_eq!(ids, vec!["const", "s", "fetch", "x", "k", "k"]);
        let toks = tokenize(src).unwrap();
        let last_template = toks.iter().rev().find_map(|t| match &t.tok {
            Tok::Template { text, .. } => Some(text.clone()),
            _ => None,
        });
        assert_eq!(last_template.as_deref(), Some(" c"));
    }

    #[test]
    fn regex_vs_division() {
        // A regex containing a quote and a comment-like sequence must not derail the lexer.
        let ids = idents("const r = /'[/]\\/\"/g; const d = a / b / c; x = (1) / 2; // eval");
        assert_eq!(ids, vec!["const", "r", "const", "d", "a", "b", "c", "x"]);
        let ids = idents("if (ok) return /fetch/.test(s);");
        assert!(!ids.contains(&"fetch".to_string()));
    }

    #[test]
    fn lines_and_escapes() {
        let toks = tokenize("a\n'b\\'c'\n\\u0066etch").unwrap();
        assert_eq!(toks[0].line, 1);
        assert_eq!(toks[1], Token { tok: Tok::Str("b'c".into()), line: 2 });
        assert_eq!(toks[2], Token { tok: Tok::Ident("fetch".into()), line: 3 });
    }

    #[test]
    fn line_counting_through_multiline_tokens() {
        let toks = tokenize("/* a\nb */ `x\ny` z").unwrap();
        assert_eq!(toks.last().unwrap().line, 3);
    }

    #[test]
    fn punctuators() {
        let toks = tokenize("a?.b ...c a?.5:1 1.5e-3").unwrap();
        let p: Vec<_> = toks
            .iter()
            .filter_map(|t| match t.tok {
                Tok::Punct(p) => Some(p),
                _ => None,
            })
            .collect();
        assert_eq!(p, vec!["?.", "...", "?", ":"]);
    }

    #[test]
    fn errors() {
        assert_eq!(tokenize("'abc").unwrap_err().line, 1);
        assert!(tokenize("/* x").is_err());
        assert!(tokenize("`abc ${x}").is_err());
        assert!(tokenize("\n\nx = /abc").unwrap_err().line == 3);
    }
}
