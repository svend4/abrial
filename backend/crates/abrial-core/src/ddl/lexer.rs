use crate::ddl::ast::Span;
use crate::error::{AbrialError, AbrialResult};

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Word(String),
    Int(i64),
    Num(f64),
    Str(String),
    StructId(u64),
    Colon,
    ColonDash,
    FatArrow,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semicolon,
    Dot,
    Backslash,
    Pipe,
    Amp,
    Star,
    Eq,
    Tilde,
    Caret,
    At,
    Newline,
    Eof,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// True if horizontal whitespace preceded this token on the same line.
    pub leading_space: bool,
}

/// UTF-8 lexer for Abrial `.AB` DDL sources (supports Cyrillic, Latin, apostrophes, hyphens, paths, literals).
pub fn tokenize(input: &str) -> AbrialResult<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();
    let mut saw_space = false;

    while i < len {
        let ch = chars[i];

        // Horizontal whitespace
        if ch == ' ' || ch == '\t' || ch == '\r' {
            saw_space = true;
            i += 1;
            if ch != '\r' {
                col += 1;
            }
            continue;
        }

        // Line break
        if ch == '\n' {
            tokens.push(Token {
                kind: TokenKind::Newline,
                span: Span { line, col },
                leading_space: saw_space,
            });
            i += 1;
            line += 1;
            col = 1;
            saw_space = false;
            continue;
        }

        // Line comment `// ...`
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            col += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
                col += 1;
            }
            saw_space = true;
            continue;
        }

        // Block comment `/* ... */`
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let mut closed = false;
            while i + 1 < len {
                if chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                if chars[i] == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += 1;
            }
            if !closed {
                return Err(AbrialError::Parse {
                    line: start_line,
                    col: start_col,
                    message: "unterminated block comment".to_string(),
                });
            }
            saw_space = true;
            continue;
        }

        let span = Span { line, col };
        let leading_space = saw_space;
        saw_space = false;

        // String literal `"..."`
        if ch == '"' {
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < len {
                let c = chars[i];
                if c == '\\' && i + 1 < len {
                    let next = chars[i + 1];
                    match next {
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        other => {
                            s.push('\\');
                            s.push(other);
                        }
                    }
                    i += 2;
                    col += 2;
                    continue;
                }
                if c == '"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                s.push(c);
                i += 1;
            }
            if !closed {
                return Err(AbrialError::Parse {
                    line: span.line,
                    col: span.col,
                    message: "unterminated string literal".to_string(),
                });
            }
            tokens.push(Token {
                kind: TokenKind::Str(s),
                span,
                leading_space,
            });
            continue;
        }

        // Structural object reference `#123`
        if ch == '#' {
            i += 1;
            col += 1;
            let start = i;
            while i < len && chars[i].is_ascii_digit() {
                i += 1;
                col += 1;
            }
            if i == start {
                return Err(AbrialError::Parse {
                    line: span.line,
                    col: span.col,
                    message: "expected digits after '#'".to_string(),
                });
            }
            let num_str: String = chars[start..i].iter().collect();
            let id = num_str.parse::<u64>().map_err(|e| AbrialError::Parse {
                line: span.line,
                col: span.col,
                message: format!("invalid structural id '#{num_str}': {e}"),
            })?;
            tokens.push(Token {
                kind: TokenKind::StructId(id),
                span,
                leading_space,
            });
            continue;
        }

        // Two-character operators `:-` and `=>`
        if ch == ':' && i + 1 < len && chars[i + 1] == '-' {
            tokens.push(Token {
                kind: TokenKind::ColonDash,
                span,
                leading_space,
            });
            i += 2;
            col += 2;
            continue;
        }
        if ch == '=' && i + 1 < len && chars[i + 1] == '>' {
            tokens.push(Token {
                kind: TokenKind::FatArrow,
                span,
                leading_space,
            });
            i += 2;
            col += 2;
            continue;
        }

        // Single-character punctuation
        let punct = match ch {
            ':' => Some(TokenKind::Colon),
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '{' => Some(TokenKind::LBrace),
            '}' => Some(TokenKind::RBrace),
            '[' => Some(TokenKind::LBracket),
            ']' => Some(TokenKind::RBracket),
            ',' => Some(TokenKind::Comma),
            ';' => Some(TokenKind::Semicolon),
            '.' => Some(TokenKind::Dot),
            '\\' => Some(TokenKind::Backslash),
            '|' => Some(TokenKind::Pipe),
            '&' => Some(TokenKind::Amp),
            '*' => Some(TokenKind::Star),
            '=' => Some(TokenKind::Eq),
            '~' => Some(TokenKind::Tilde),
            '^' => Some(TokenKind::Caret),
            '@' => Some(TokenKind::At),
            _ => None,
        };
        if let Some(kind) = punct {
            tokens.push(Token {
                kind,
                span,
                leading_space,
            });
            i += 1;
            col += 1;
            continue;
        }

        // Number literal (integer or float), including negative numbers `-1`, `-3.14`
        let is_signed_num = ch == '-' && i + 1 < len && chars[i + 1].is_ascii_digit();
        if ch.is_ascii_digit() || is_signed_num {
            let start = i;
            if ch == '-' {
                i += 1;
                col += 1;
            }
            while i < len && chars[i].is_ascii_digit() {
                i += 1;
                col += 1;
            }
            // Check if followed by letters/underscore (e.g., `22a` -> treat as Word)
            if i < len && is_ident_continue(chars[i]) && chars[i] != '-' {
                while i < len && is_ident_continue(chars[i]) {
                    i += 1;
                    col += 1;
                }
                let word: String = chars[start..i].iter().collect();
                tokens.push(Token {
                    kind: TokenKind::Word(word),
                    span,
                    leading_space,
                });
                continue;
            }
            // Check float decimal point `.` followed by digit
            if i + 1 < len && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                col += 1;
                while i < len && chars[i].is_ascii_digit() {
                    i += 1;
                    col += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let val = s.parse::<f64>().map_err(|e| AbrialError::Parse {
                    line: span.line,
                    col: span.col,
                    message: format!("invalid float literal '{s}': {e}"),
                })?;
                tokens.push(Token {
                    kind: TokenKind::Num(val),
                    span,
                    leading_space,
                });
            } else {
                let s: String = chars[start..i].iter().collect();
                let val = s.parse::<i64>().map_err(|e| AbrialError::Parse {
                    line: span.line,
                    col: span.col,
                    message: format!("invalid integer literal '{s}': {e}"),
                })?;
                tokens.push(Token {
                    kind: TokenKind::Int(val),
                    span,
                    leading_space,
                });
            }
            continue;
        }

        // Identifier word (Unicode alphanumeric, `_`, `'`, `-`)
        if is_ident_start(ch) {
            let start = i;
            i += 1;
            col += 1;
            while i < len && is_ident_continue(chars[i]) {
                i += 1;
                col += 1;
            }
            let word: String = chars[start..i].iter().collect();
            tokens.push(Token {
                kind: TokenKind::Word(word),
                span,
                leading_space,
            });
            continue;
        }

        return Err(AbrialError::Parse {
            line: span.line,
            col: span.col,
            message: format!("unexpected character '{ch}'"),
        });
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: Span { line, col },
        leading_space: false,
    });
    Ok(tokens)
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '\''
}

fn is_ident_continue(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\'' || c == '-'
}
