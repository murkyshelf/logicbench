use crate::model::Expression;
use thiserror::Error;

#[derive(Debug, Error)]
#[error("expression parse error at position {pos}: {message}")]
pub struct ParseError {
    pub pos: usize,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Ident(String, usize),
    Const(bool, usize),
    NotPrefix(usize),
    NotPostfix(usize),
    And(usize),
    Or(usize),
    Xor(usize),
    Xnor(usize),
    Eq(usize),
    Assign(usize),
    LParen(usize),
    RParen(usize),
}

impl Token {
    fn pos(&self) -> usize {
        match self {
            Self::Ident(_, p)
            | Self::Const(_, p)
            | Self::NotPrefix(p)
            | Self::NotPostfix(p)
            | Self::And(p)
            | Self::Or(p)
            | Self::Xor(p)
            | Self::Xnor(p)
            | Self::Eq(p)
            | Self::Assign(p)
            | Self::LParen(p)
            | Self::RParen(p) => *p,
        }
    }
}

/// Parses an optional assignment (`out = expr` or `out := expr`) returning `(Option<lhs>, rhs)`.
pub fn parse_maybe_assignment(input: &str) -> Result<(Option<String>, Expression), ParseError> {
    let tokens = tokenize(input)?;
    if tokens.len() >= 3 {
        if let Token::Ident(lhs, _) = &tokens[0] {
            if matches!(tokens[1], Token::Assign(_) | Token::Eq(_)) {
                let expr = parse_tokens(&tokens[2..])?;
                return Ok((Some(lhs.clone()), expr));
            }
        }
    }
    let expr = parse_tokens(&tokens)?;
    Ok((None, expr))
}

/// Parses a Boolean expression string.
pub fn parse_expression(input: &str) -> Result<Expression, ParseError> {
    let tokens = tokenize(input)?;
    parse_tokens(&tokens)
}

fn tokenize(input: &str) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let (pos, ch) = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        // Multi-char operators first
        let rest = &input[pos..];
        if rest.starts_with(":=") {
            tokens.push(Token::Assign(pos));
            i += 2;
            continue;
        }
        if rest.starts_with("&&") {
            tokens.push(Token::And(pos));
            i += 2;
            continue;
        }
        if rest.starts_with("||") {
            tokens.push(Token::Or(pos));
            i += 2;
            continue;
        }
        if rest.starts_with("!=") {
            tokens.push(Token::Xor(pos));
            i += 2;
            continue;
        }
        if rest.starts_with("^~") {
            tokens.push(Token::Xnor(pos));
            i += 2;
            continue;
        }
        if rest.starts_with("==") {
            tokens.push(Token::Eq(pos));
            i += 2;
            continue;
        }

        match ch {
            '(' => {
                tokens.push(Token::LParen(pos));
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen(pos));
                i += 1;
            }
            ':' => {
                tokens.push(Token::Assign(pos));
                i += 1;
            }
            '0' | '⊥' => {
                tokens.push(Token::Const(false, pos));
                i += 1;
            }
            '1' | '⊤' => {
                tokens.push(Token::Const(true, pos));
                i += 1;
            }
            '\'' => {
                tokens.push(Token::NotPostfix(pos));
                i += 1;
            }
            '!' | '~' | '-' | '¬' | '˜' => {
                tokens.push(Token::NotPrefix(pos));
                i += 1;
            }
            '*' | '&' | '∧' | '⋀' | '⋅' | '∙' | '·' => {
                tokens.push(Token::And(pos));
                i += 1;
            }
            '+' | '|' | '∨' | '⋁' => {
                tokens.push(Token::Or(pos));
                i += 1;
            }
            '^' | '⊕' | '⊻' | '≢' | '≠' => {
                tokens.push(Token::Xor(pos));
                i += 1;
            }
            '⊙' | '⇔' | '≡' | '↔' => {
                tokens.push(Token::Xnor(pos));
                i += 1;
            }
            '=' => {
                tokens.push(Token::Eq(pos));
                i += 1;
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start_i = i;
                i += 1;
                while i < chars.len() && (chars[i].1.is_ascii_alphanumeric() || chars[i].1 == '_') {
                    i += 1;
                }
                let word: String = chars[start_i..i].iter().map(|&(_, ch)| ch).collect();
                // Check keyword operators
                match word.to_ascii_uppercase().as_str() {
                    "NOT" => {
                        tokens.push(Token::NotPrefix(pos));
                        continue;
                    }
                    "AND" => {
                        tokens.push(Token::And(pos));
                        continue;
                    }
                    "OR" => {
                        tokens.push(Token::Or(pos));
                        continue;
                    }
                    "XOR" => {
                        tokens.push(Token::Xor(pos));
                        continue;
                    }
                    "EQUALS" => {
                        tokens.push(Token::Eq(pos));
                        continue;
                    }
                    _ => {}
                }
                // Optional bit subscript `:N` or `[N]`
                let mut full = word;
                if i < chars.len() && chars[i].1 == '[' {
                    let save_i = i;
                    i += 1;
                    let dstart = i;
                    while i < chars.len() && chars[i].1.is_ascii_digit() {
                        i += 1;
                    }
                    if i > dstart && i < chars.len() && chars[i].1 == ']' {
                        let idx: String = chars[dstart..i].iter().map(|&(_, ch)| ch).collect();
                        full = format!("{full}[{idx}]");
                        i += 1;
                    } else {
                        i = save_i;
                    }
                } else if i < chars.len()
                    && chars[i].1 == ':'
                    && i + 1 < chars.len()
                    && chars[i + 1].1.is_ascii_digit()
                {
                    i += 1;
                    let dstart = i;
                    while i < chars.len() && chars[i].1.is_ascii_digit() {
                        i += 1;
                    }
                    let idx: String = chars[dstart..i].iter().map(|&(_, ch)| ch).collect();
                    full = format!("{full}[{idx}]");
                }
                tokens.push(Token::Ident(full, pos));
            }
            other => {
                return Err(ParseError {
                    pos,
                    message: format!("unexpected character '{other}'"),
                });
            }
        }
    }

    Ok(tokens)
}

fn parse_tokens(tokens: &[Token]) -> Result<Expression, ParseError> {
    if tokens.is_empty() {
        return Err(ParseError {
            pos: 0,
            message: "empty expression".to_string(),
        });
    }
    let mut p = Parser { tokens, idx: 0 };
    let expr = p.parse_bp(0)?;
    if p.idx < p.tokens.len() {
        return Err(ParseError {
            pos: p.tokens[p.idx].pos(),
            message: format!("unexpected trailing token {:?}", p.tokens[p.idx]),
        });
    }
    Ok(expr)
}

struct Parser<'a> {
    tokens: &'a [Token],
    idx: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.idx)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.idx).cloned();
        if t.is_some() {
            self.idx += 1;
        }
        t
    }

    fn parse_bp(&mut self, min_bp: u8) -> Result<Expression, ParseError> {
        let mut lhs = match self.next() {
            Some(Token::Ident(name, _)) => Expression::Variable(name),
            Some(Token::Const(b, _)) => Expression::Constant(b),
            Some(Token::NotPrefix(_)) => {
                let rhs = self.parse_bp(9)?;
                Expression::Not(Box::new(rhs))
            }
            Some(Token::LParen(pos)) => {
                let inner = self.parse_bp(0)?;
                match self.next() {
                    Some(Token::RParen(_)) => inner,
                    _ => {
                        return Err(ParseError {
                            pos,
                            message: "missing closing ')'".to_string(),
                        });
                    }
                }
            }
            Some(tok) => {
                return Err(ParseError {
                    pos: tok.pos(),
                    message: format!("expected operand, found {tok:?}"),
                });
            }
            None => {
                return Err(ParseError {
                    pos: 0,
                    message: "unexpected end of expression".to_string(),
                });
            }
        };

        loop {
            // Postfix NOT (`'`) binds tightly
            while matches!(self.peek(), Some(Token::NotPostfix(_))) {
                self.next();
                lhs = Expression::Not(Box::new(lhs));
            }

            let (op_bp, is_juxtaposition, op_kind) = match self.peek() {
                Some(Token::Eq(_)) => (1, false, InfixKind::Eq),
                Some(Token::Xnor(_)) => (2, false, InfixKind::Xnor),
                Some(Token::Or(_)) => (3, false, InfixKind::Or),
                Some(Token::Xor(_)) => (5, false, InfixKind::Xor),
                Some(Token::And(_)) => (7, false, InfixKind::And),
                // Implicit juxtaposition AND
                Some(Token::Ident(_, _) | Token::Const(_, _) | Token::NotPrefix(_) | Token::LParen(_)) => {
                    (7, true, InfixKind::And)
                }
                _ => break,
            };

            if op_bp < min_bp {
                break;
            }
            if !is_juxtaposition {
                self.next();
            }
            let rhs = self.parse_bp(op_bp + 1)?;
            lhs = match op_kind {
                InfixKind::And => match lhs {
                    Expression::And(mut v) => {
                        v.push(rhs);
                        Expression::And(v)
                    }
                    other => Expression::And(vec![other, rhs]),
                },
                InfixKind::Or => match lhs {
                    Expression::Or(mut v) => {
                        v.push(rhs);
                        Expression::Or(v)
                    }
                    other => Expression::Or(vec![other, rhs]),
                },
                InfixKind::Xor => match lhs {
                    Expression::Xor(mut v) => {
                        v.push(rhs);
                        Expression::Xor(v)
                    }
                    other => Expression::Xor(vec![other, rhs]),
                },
                InfixKind::Xnor => match lhs {
                    Expression::Xnor(mut v) => {
                        v.push(rhs);
                        Expression::Xnor(v)
                    }
                    other => Expression::Xnor(vec![other, rhs]),
                },
                InfixKind::Eq => Expression::Eq(Box::new(lhs), Box::new(rhs)),
            };
        }

        Ok(lhs)
    }
}

enum InfixKind {
    And,
    Or,
    Xor,
    Xnor,
    Eq,
}
