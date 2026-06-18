// TUI Calculator Parser and Evaluator
use core::fmt;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CalcErrorKind {
    DivisionByZero,
    MismatchedParens,
    MultipleDecimals,
    IncompleteNumber,
    InvalidNumber,
    UnexpectedChar,
    ExpectedNumber,
    EmptyExpr,
    InvalidExpr,
    UnknownFunction,
}

#[derive(Debug, Clone)]
pub struct CalcError {
    pub kind: CalcErrorKind,
    pub message: String,
    pub position: Option<usize>,
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token {
    Number(f64),
    Plus,
    Minus,
    Mul,
    Div,
    Mod,
    Pow,
    Sqrt,
    LParen,
    RParen,
}

pub fn evaluate(input: &str) -> Result<f64, CalcError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(CalcError { kind: CalcErrorKind::EmptyExpr, message: "Enter an expression".into(), position: None });
    }
    let raw_tokens = tokenize(input)?;
    if raw_tokens.is_empty() {
        return Err(CalcError { kind: CalcErrorKind::EmptyExpr, message: "Empty expression".into(), position: None });
    }
    let tokens = insert_implicit_mul(&raw_tokens);
    let rpn = shunting_yard(&tokens)?;
    eval_rpn(&rpn)
}

fn err(kind: CalcErrorKind, msg: &str, pos: Option<usize>) -> CalcError {
    CalcError { kind, message: msg.into(), position: pos }
}

fn tokenize(input: &str) -> Result<Vec<Token>, CalcError> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let c = chars[i];

        if c.is_whitespace() { i += 1; continue; }

        if c.is_ascii_digit() || c == '.' {
            let mut num_str = String::new();
            let mut has_dot = false;
            let start = i;
            while i < len {
                let ch = chars[i];
                if ch == '.' {
                    if has_dot { return Err(err(CalcErrorKind::MultipleDecimals, "Multiple decimal points", Some(i))); }
                    has_dot = true; num_str.push('.');
                } else if ch.is_ascii_digit() { num_str.push(ch); }
                else { break; }
                i += 1;
            }
            if num_str == "." || num_str.is_empty() {
                return Err(err(CalcErrorKind::IncompleteNumber, "Incomplete number", Some(start)));
            }
            let num: f64 = num_str.parse()
                .map_err(|_| err(CalcErrorKind::InvalidNumber, "Invalid number", Some(start)))?;
            tokens.push(Token::Number(num));
            continue;
        }

        // Identifiers: pi, e, sqrt
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < len && chars[i].is_ascii_alphabetic() { i += 1; }
            let ident: String = chars[start..i].iter().collect();
            match ident.as_str() {
                "pi" => tokens.push(Token::Number(core::f64::consts::PI)),
                "e"  => tokens.push(Token::Number(core::f64::consts::E)),
                "sqrt" => tokens.push(Token::Sqrt),
                _ => return Err(err(CalcErrorKind::UnknownFunction, &alloc::format!("Unknown identifier '{}'", ident), Some(start))),
            }
            continue;
        }

        // Unary +/-
        if c == '-' || c == '+' {
            let is_unary = c == '-' && (i == 0
                || tokens.last().map_or(true, |t| matches!(t,
                    Token::Plus | Token::Minus | Token::Mul | Token::Div | Token::Mod | Token::Pow | Token::LParen | Token::Sqrt)));

            if is_unary {
                i += 1;
                while i < len && chars[i].is_whitespace() { i += 1; }
                if i < len && chars[i] == '(' {
                    tokens.push(Token::Number(0.0));
                    tokens.push(Token::Minus);
                    continue;
                }
                let num_start = i;
                let mut neg_has_dot = false;
                while i < len {
                    let ch = chars[i];
                    if ch == '.' {
                        if neg_has_dot { return Err(err(CalcErrorKind::MultipleDecimals, "Multiple decimal points", Some(i))); }
                        neg_has_dot = true;
                    } else if !ch.is_ascii_digit() { break; }
                    i += 1;
                }
                if i == num_start {
                    return Err(err(CalcErrorKind::ExpectedNumber, "Expected number after '-'", Some(i.saturating_sub(1))));
                }
                let num_str: String = chars[num_start..i].iter().collect();
                let val: f64 = alloc::format!("-{}", num_str).parse()
                    .map_err(|_| err(CalcErrorKind::InvalidNumber, "Invalid number", Some(num_start)))?;
                tokens.push(Token::Number(val));
                continue;
            }
        }

        match c {
            '+' => tokens.push(Token::Plus),
            '-' => tokens.push(Token::Minus),
            '*' => tokens.push(Token::Mul),
            '/' => tokens.push(Token::Div),
            '%' => tokens.push(Token::Mod),
            '^' => tokens.push(Token::Pow),
            '(' => tokens.push(Token::LParen),
            ')' => tokens.push(Token::RParen),
            _ => return Err(err(CalcErrorKind::UnexpectedChar, &alloc::format!("Unexpected character '{}'", c), Some(i))),
        }
        i += 1;
    }

    Ok(tokens)
}

fn insert_implicit_mul(tokens: &[Token]) -> Vec<Token> {
    let mut result = Vec::with_capacity(tokens.len() * 2);
    let mut prev: Option<Token> = None;

    for &token in tokens {
        let needs_mul = match (prev, token) {
            (Some(Token::Number(_)), Token::LParen)
            | (Some(Token::RParen), Token::Number(_))
            | (Some(Token::RParen), Token::LParen)
            | (Some(Token::Number(_)), Token::Number(_))
            | (Some(Token::RParen), Token::RParen)
            | (Some(Token::Number(_)), Token::Sqrt)
            | (Some(Token::RParen), Token::Sqrt) => true,
            _ => false,
        };
        if needs_mul { result.push(Token::Mul); }
        result.push(token);
        prev = Some(token);
    }
    result
}

fn precedence(op: &Token) -> i32 {
    match op {
        Token::Plus | Token::Minus => 1,
        Token::Mul | Token::Div | Token::Mod => 2,
        Token::Pow => 3,
        _ => 0,
    }
}

fn is_right_assoc(op: &Token) -> bool {
    matches!(op, Token::Pow)
}

fn shunting_yard(tokens: &[Token]) -> Result<Vec<Token>, CalcError> {
    let mut output = Vec::new();
    let mut op_stack: Vec<Token> = Vec::new();

    for &token in tokens {
        match token {
            Token::Number(_) => output.push(token),
            Token::Sqrt => op_stack.push(token),
            Token::LParen => op_stack.push(token),
            Token::RParen => {
                loop {
                    match op_stack.pop() {
                        Some(Token::LParen) => break,
                        Some(op) => output.push(op),
                        None => return Err(err(CalcErrorKind::MismatchedParens, "Mismatched parentheses", None)),
                    }
                }
                if let Some(Token::Sqrt) = op_stack.last() {
                    output.push(op_stack.pop().unwrap());
                }
            }
            op @ (Token::Plus | Token::Minus | Token::Mul | Token::Div | Token::Mod | Token::Pow) => {
                while let Some(&top) = op_stack.last() {
                    if top == Token::LParen || top == Token::Sqrt { break; }
                    let should_pop = if is_right_assoc(&op) {
                        precedence(&top) > precedence(&op)
                    } else {
                        precedence(&top) >= precedence(&op)
                    };
                    if !should_pop { break; }
                    output.push(op_stack.pop().unwrap());
                }
                op_stack.push(op);
            }
        }
    }

    while let Some(op) = op_stack.pop() {
        if op == Token::LParen || op == Token::Sqrt {
            return Err(err(CalcErrorKind::MismatchedParens, "Unclosed parenthesis or function", None));
        }
        output.push(op);
    }

    Ok(output)
}

fn eval_rpn(rpn: &[Token]) -> Result<f64, CalcError> {
    let mut stack: Vec<f64> = Vec::new();

    for &token in rpn {
        match token {
            Token::Number(n) => stack.push(n),
            Token::Sqrt => {
                let a = stack.pop()
                    .ok_or_else(|| err(CalcErrorKind::InvalidExpr, "Invalid expression", None))?;
                if a < 0.0 {
                    return Err(err(CalcErrorKind::InvalidExpr, "Square root of negative number", None));
                }
                stack.push(libm::sqrt(a));
            }
            Token::Plus | Token::Minus | Token::Mul | Token::Div | Token::Mod | Token::Pow => {
                let b = stack.pop()
                    .ok_or_else(|| err(CalcErrorKind::InvalidExpr, "Invalid expression", None))?;
                let a = stack.pop()
                    .ok_or_else(|| err(CalcErrorKind::InvalidExpr, "Invalid expression", None))?;
                let result = match token {
                    Token::Plus => a + b,
                    Token::Minus => a - b,
                    Token::Mul => a * b,
                    Token::Div if b == 0.0 => {
                        return Err(err(CalcErrorKind::DivisionByZero, "Division by zero", None));
                    }
                    Token::Div => a / b,
                    Token::Mod => a % b,
                    Token::Pow => libm::pow(a, b),
                    _ => unreachable!(),
                };
                stack.push(result);
            }
            _ => return Err(err(CalcErrorKind::InvalidExpr, "Invalid token in evaluation", None)),
        }
    }

    if stack.len() != 1 {
        return Err(err(CalcErrorKind::InvalidExpr, "Invalid expression", None));
    }
    Ok(stack[0])
}
