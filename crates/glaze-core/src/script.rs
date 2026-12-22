//! Safe per-pixel scripting language for the `pixel_script` node (v2.2.0).
//!
//! A script is parsed once, then evaluated independently for every pixel. The
//! language is deliberately small: numbers, variables, `let`, assignment,
//! arithmetic, comparisons, `if`/`else`, `while`, `return`, math functions and
//! wrapped neighbour sampling of the two graph inputs. There are no pointers,
//! arrays, file or network operations.

use std::collections::BTreeMap;
use std::fmt;

/// Maximum script source length in characters.
pub const SCRIPT_MAX_CHARS: usize = 4096;
/// Maximum syntax nesting depth.
pub const SCRIPT_MAX_DEPTH: usize = 48;
/// Maximum variable assignments per pixel.
pub const SCRIPT_MAX_STEPS: usize = 512;
/// Maximum iterations of one `while` loop per pixel.
pub const SCRIPT_MAX_LOOP: usize = 256;

/// Human readable API reference for docs and CLI/MCP help.
pub const SCRIPT_API: &str = "\
Per-pixel script API (pixel_script node):
  inputs    in_a (required gray input), in_b (optional gray input, default 0.5)
  builtins  u, v (pixel centre in 0..1), x, y (pixel index), size (resolution in pixels),
            pi, tau
  functions sin cos tan asin acos atan atan2 abs sqrt floor ceil round fract frac
            log exp sign min max pow step smoothstep clamp mix lerp hypot
            sample_a(dx, dy), sample_b(dx, dy) - wrapped neighbour lookup, dx/dy in pixels
  syntax    let name = expr;  name = expr;  if (cond) { ... } else { ... }
            while (cond) { ... }  return expr;  // line comments
  limits    script text <= 4096 characters, nesting <= 48, <= 512 statements
            per pixel, <= 256 while iterations per pixel
  errors    syntax errors are validation errors on parameter 'script'; runtime
            errors (unknown name, bad call, division by zero, limits) are evaluation
            errors attached to the node and parameter 'script'. The result is clamped to 0..1.
";

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f32),
    Ident(String),
    Sym(String),
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Num(n) => write!(f, "{n}"),
            Token::Ident(s) | Token::Sym(s) => f.write_str(s),
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    if src.trim().is_empty() {
        return Err("script is empty".to_string());
    }
    if src.chars().count() > SCRIPT_MAX_CHARS {
        return Err(format!(
            "script is too long (limit {SCRIPT_MAX_CHARS} characters)"
        ));
    }
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() {
                    i += 1;
                } else if d == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            if let Some(e @ ('e' | 'E')) = chars.get(i).copied() {
                let mut j = i + 1;
                if matches!(chars.get(j), Some('+' | '-')) {
                    j += 1;
                }
                if chars.get(j).is_some_and(|d| d.is_ascii_digit()) {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                } else {
                    let _ = e;
                }
            }
            let text: String = chars[start..i].iter().collect();
            let n = text
                .parse::<f32>()
                .map_err(|_| format!("invalid number '{text}'"))?;
            if !n.is_finite() {
                return Err(format!("number '{text}' is not finite"));
            }
            out.push(Token::Num(n));
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            out.push(Token::Ident(text));
            continue;
        }
        let two: String = chars
            .get(i..(i + 2).min(chars.len()))
            .unwrap_or(&[])
            .iter()
            .collect();
        if ["==", "!=", "<=", ">=", "&&", "||"].contains(&two.as_str()) {
            out.push(Token::Sym(two));
            i += 2;
            continue;
        }
        if "+-*/%^(){};,=<>!".contains(c) {
            out.push(Token::Sym(c.to_string()));
            i += 1;
            continue;
        }
        return Err(format!("unexpected character '{c}'"));
    }
    Ok(out)
}

#[derive(Debug, Clone)]
enum Expr {
    Num(f32),
    Var(String),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Debug, Clone)]
enum Stmt {
    Let(String, Expr),
    Assign(String, Expr),
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    Return(Expr),
    Expr(Expr),
}

/// Parsed script ready for per-pixel evaluation.
#[derive(Debug, Clone)]
pub struct ScriptProgram {
    stmts: Vec<Stmt>,
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }
    fn bump(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn sym(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Token::Sym(x)) if x == s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect_sym(&mut self, s: &str) -> Result<(), String> {
        if self.sym(s) {
            Ok(())
        } else {
            Err(format!("expected '{s}' at token {}", self.pos + 1))
        }
    }
    fn ident(&mut self) -> Result<String, String> {
        match self.bump() {
            Some(Token::Ident(s)) => Ok(s),
            Some(t) => Err(format!("expected identifier, got '{t}'")),
            None => Err("unexpected end of script".to_string()),
        }
    }
    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > SCRIPT_MAX_DEPTH {
            Err("script is nested too deeply".to_string())
        } else {
            Ok(())
        }
    }
    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
    fn block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect_sym("{")?;
        self.enter()?;
        let mut stmts = Vec::new();
        while !self.sym("}") {
            if self.pos >= self.tokens.len() {
                return Err("missing '}'".to_string());
            }
            stmts.push(self.stmt()?);
        }
        self.leave();
        Ok(stmts)
    }
    fn stmt(&mut self) -> Result<Stmt, String> {
        if let Some(Token::Ident(word)) = self.peek() {
            if word == "let" {
                self.pos += 1;
                let name = self.ident()?;
                self.expect_sym("=")?;
                let e = self.expr()?;
                self.expect_sym(";")?;
                return Ok(Stmt::Let(name, e));
            }
            if word == "if" {
                self.pos += 1;
                self.expect_sym("(")?;
                let cond = self.expr()?;
                self.expect_sym(")")?;
                let then = self.block()?;
                let other = if matches!(self.peek(), Some(Token::Ident(w)) if w == "else") {
                    self.pos += 1;
                    if matches!(self.peek(), Some(Token::Ident(w)) if w == "if") {
                        vec![self.stmt()?]
                    } else {
                        self.block()?
                    }
                } else {
                    Vec::new()
                };
                return Ok(Stmt::If(cond, then, other));
            }
            if word == "while" {
                self.pos += 1;
                self.expect_sym("(")?;
                let cond = self.expr()?;
                self.expect_sym(")")?;
                let body = self.block()?;
                return Ok(Stmt::While(cond, body));
            }
            if word == "return" {
                self.pos += 1;
                let e = self.expr()?;
                self.expect_sym(";")?;
                return Ok(Stmt::Return(e));
            }
            // Assignment: ident = expr;
            if matches!(self.tokens.get(self.pos + 1), Some(Token::Sym(s)) if s == "=") {
                let name = self.ident()?;
                self.expect_sym("=")?;
                let e = self.expr()?;
                self.expect_sym(";")?;
                return Ok(Stmt::Assign(name, e));
            }
        }
        let e = self.expr()?;
        self.expect_sym(";")?;
        Ok(Stmt::Expr(e))
    }
    fn expr(&mut self) -> Result<Expr, String> {
        self.or()
    }
    fn or(&mut self) -> Result<Expr, String> {
        let mut left = self.and()?;
        while self.sym("||") {
            let right = self.and()?;
            left = Expr::Binary("||".into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn and(&mut self) -> Result<Expr, String> {
        let mut left = self.cmp()?;
        while self.sym("&&") {
            let right = self.cmp()?;
            left = Expr::Binary("&&".into(), Box::new(left), Box::new(right));
        }
        Ok(left)
    }
    fn cmp(&mut self) -> Result<Expr, String> {
        let mut left = self.add()?;
        loop {
            let op = match self.peek() {
                Some(Token::Sym(s)) if ["==", "!=", "<", "<=", ">", ">="].contains(&s.as_str()) => {
                    s.clone()
                }
                _ => return Ok(left),
            };
            self.pos += 1;
            let right = self.add()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }
    fn add(&mut self) -> Result<Expr, String> {
        let mut left = self.mul()?;
        loop {
            let op = match self.peek() {
                Some(Token::Sym(s)) if s == "+" || s == "-" => s.clone(),
                _ => return Ok(left),
            };
            self.pos += 1;
            let right = self.mul()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }
    fn mul(&mut self) -> Result<Expr, String> {
        let mut left = self.power()?;
        loop {
            let op = match self.peek() {
                Some(Token::Sym(s)) if ["*", "/", "%"].contains(&s.as_str()) => s.clone(),
                _ => return Ok(left),
            };
            self.pos += 1;
            let right = self.power()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }
    fn power(&mut self) -> Result<Expr, String> {
        let left = self.unary()?;
        if self.sym("^") {
            self.enter()?;
            let right = self.power()?;
            self.leave();
            return Ok(Expr::Binary("^".into(), Box::new(left), Box::new(right)));
        }
        Ok(left)
    }
    fn unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Token::Sym(s)) if s == "-" || s == "+" || s == "!" => {
                let op = s.clone();
                self.pos += 1;
                self.enter()?;
                let inner = self.unary()?;
                self.leave();
                Ok(Expr::Unary(op, Box::new(inner)))
            }
            _ => self.primary(),
        }
    }
    fn primary(&mut self) -> Result<Expr, String> {
        let tok = self
            .bump()
            .ok_or_else(|| "unexpected end of expression".to_string())?;
        match tok {
            Token::Num(n) => Ok(Expr::Num(n)),
            Token::Sym(s) if s == "(" => {
                self.enter()?;
                let e = self.expr()?;
                self.leave();
                self.expect_sym(")")?;
                Ok(e)
            }
            Token::Ident(name) => {
                if self.sym("(") {
                    self.enter()?;
                    let mut args = Vec::new();
                    if !self.sym(")") {
                        loop {
                            args.push(self.expr()?);
                            if self.sym(",") {
                                continue;
                            }
                            self.expect_sym(")")?;
                            break;
                        }
                    }
                    self.leave();
                    if args.len() > 6 {
                        return Err(format!("too many arguments to '{name}'"));
                    }
                    Ok(Expr::Call(name, args))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            other => Err(format!("unexpected token '{other}'")),
        }
    }
}

/// Parse a script source string. Errors are human readable syntax messages.
pub fn parse_script(src: &str) -> Result<ScriptProgram, String> {
    let tokens = tokenize(src)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        depth: 0,
    };
    let mut stmts = Vec::new();
    while parser.pos < parser.tokens.len() {
        stmts.push(parser.stmt()?);
    }
    if stmts.is_empty() {
        return Err("script has no statements".to_string());
    }
    Ok(ScriptProgram { stmts })
}

/// Runtime inputs for one pixel.
pub struct PixelContext<'a> {
    pub in_a: f32,
    pub in_b: f32,
    pub u: f32,
    pub v: f32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub sample_a: &'a dyn Fn(f32, f32) -> f32,
    pub sample_b: &'a dyn Fn(f32, f32) -> f32,
}

struct Exec<'a> {
    ctx: &'a PixelContext<'a>,
    vars: BTreeMap<String, f32>,
    steps: usize,
    loops: usize,
    result: Option<f32>,
}

impl<'a> Exec<'a> {
    fn run_block(&mut self, stmts: &[Stmt]) -> Result<(), String> {
        for s in stmts {
            if self.result.is_some() {
                break;
            }
            self.stmt(s)?;
        }
        Ok(())
    }
    fn stmt(&mut self, stmt: &Stmt) -> Result<(), String> {
        self.steps += 1;
        if self.steps > SCRIPT_MAX_STEPS {
            return Err(format!(
                "script exceeded the {SCRIPT_MAX_STEPS} statement limit per pixel"
            ));
        }
        match stmt {
            Stmt::Let(name, e) | Stmt::Assign(name, e) => {
                if name.len() > 32
                    || !name
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                {
                    return Err(format!("invalid variable name '{name}'"));
                }
                if matches!(
                    name.as_str(),
                    "u" | "v" | "x" | "y" | "size" | "pi" | "tau" | "in_a" | "in_b"
                ) {
                    return Err(format!("cannot assign to built-in '{name}'"));
                }
                let v = self.expr(e)?;
                if !v.is_finite() {
                    return Err(format!("non-finite value assigned to '{name}'"));
                }
                self.vars.insert(name.clone(), v);
                Ok(())
            }
            Stmt::If(cond, then, other) => {
                let c = self.expr(cond)?;
                if c != 0.0 {
                    self.run_block(then)
                } else {
                    self.run_block(other)
                }
            }
            Stmt::While(cond, body) => {
                loop {
                    let c = self.expr(cond)?;
                    if c == 0.0 {
                        break;
                    }
                    self.loops += 1;
                    if self.loops > SCRIPT_MAX_LOOP {
                        return Err(format!(
                            "script exceeded the {SCRIPT_MAX_LOOP} loop iteration limit per pixel"
                        ));
                    }
                    self.run_block(body)?;
                    if self.result.is_some() {
                        break;
                    }
                }
                Ok(())
            }
            Stmt::Return(e) => {
                let v = self.expr(e)?;
                if !v.is_finite() {
                    return Err("script returned a non-finite value".to_string());
                }
                self.result = Some(v);
                Ok(())
            }
            Stmt::Expr(e) => {
                self.expr(e)?;
                Ok(())
            }
        }
    }
    fn expr(&mut self, e: &Expr) -> Result<f32, String> {
        Ok(match e {
            Expr::Num(n) => *n,
            Expr::Var(name) => match name.as_str() {
                "u" => self.ctx.u,
                "v" => self.ctx.v,
                "x" => self.ctx.x,
                "y" => self.ctx.y,
                "size" => self.ctx.size,
                "in_a" => self.ctx.in_a,
                "in_b" => self.ctx.in_b,
                "pi" => std::f32::consts::PI,
                "tau" => std::f32::consts::TAU,
                other => *self
                    .vars
                    .get(other)
                    .ok_or_else(|| format!("unknown variable '{other}'"))?,
            },
            Expr::Unary(op, a) => {
                let av = self.expr(a)?;
                match op.as_str() {
                    "-" => -av,
                    "!" => {
                        if av == 0.0 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    _ => av,
                }
            }
            Expr::Binary(op, a, b) => {
                if op == "&&" {
                    let av = self.expr(a)?;
                    if av == 0.0 {
                        0.0
                    } else if self.expr(b)? != 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                } else if op == "||" {
                    let av = self.expr(a)?;
                    let truthy = av != 0.0 || self.expr(b)? != 0.0;
                    if truthy {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    let av = self.expr(a)?;
                    let bv = self.expr(b)?;
                    match op.as_str() {
                        "+" => av + bv,
                        "-" => av - bv,
                        "*" => av * bv,
                        "/" => {
                            if bv.abs() < 1e-12 {
                                return Err("division by zero".to_string());
                            }
                            av / bv
                        }
                        "%" => {
                            if bv.abs() < 1e-12 {
                                return Err("modulo by zero".to_string());
                            }
                            av % bv
                        }
                        "^" | "pow" => av.powf(bv),
                        "==" => {
                            if (av - bv).abs() <= 1e-9 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        "!=" => {
                            if (av - bv).abs() > 1e-9 {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        "<" => {
                            if av < bv {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        "<=" => {
                            if av <= bv {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        ">" => {
                            if av > bv {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        ">=" => {
                            if av >= bv {
                                1.0
                            } else {
                                0.0
                            }
                        }
                        _ => return Err(format!("unknown operator '{op}'")),
                    }
                }
            }
            Expr::Call(name, args) => {
                let mut vals = [0.0f32; 6];
                for (i, a) in args.iter().enumerate() {
                    vals[i] = self.expr(a)?;
                }
                let n = args.len();
                let need = |n: usize, k: usize| -> Result<(), String> {
                    if n < k {
                        Err(format!("function '{name}' needs {k} argument(s), got {n}"))
                    } else {
                        Ok(())
                    }
                };
                match name.as_str() {
                    "sample_a" | "sample_b" => {
                        need(n, 2)?;
                        if n > 2 {
                            return Err(format!("function '{name}' takes 2 arguments"));
                        }
                        let f = if name == "sample_a" {
                            self.ctx.sample_a
                        } else {
                            self.ctx.sample_b
                        };
                        f(vals[0], vals[1])
                    }
                    "sin" | "cos" | "tan" | "abs" | "sqrt" | "floor" | "ceil" | "round"
                    | "fract" | "frac" | "log" | "exp" | "sign" => {
                        need(n, 1)?;
                        if n > 1 {
                            return Err(format!("function '{name}' takes 1 argument"));
                        }
                        let v = vals[0];
                        match name.as_str() {
                            "sin" => v.sin(),
                            "cos" => v.cos(),
                            "tan" => v.tan(),
                            "abs" => v.abs(),
                            "sqrt" => v.max(0.0).sqrt(),
                            "floor" => v.floor(),
                            "ceil" => v.ceil(),
                            "round" => v.round(),
                            "fract" | "frac" => v - v.floor(),
                            "log" => v.max(1e-6).ln(),
                            "exp" => v.exp(),
                            "sign" => {
                                if v > 0.0 {
                                    1.0
                                } else if v < 0.0 {
                                    -1.0
                                } else {
                                    0.0
                                }
                            }
                            _ => 0.0,
                        }
                    }
                    "asin" | "acos" | "atan" => {
                        need(n, 1)?;
                        if n > 1 {
                            return Err(format!("function '{name}' takes 1 argument"));
                        }
                        let v = vals[0];
                        match name.as_str() {
                            "asin" => v.clamp(-1.0, 1.0).asin(),
                            "acos" => v.clamp(-1.0, 1.0).acos(),
                            _ => v.atan(),
                        }
                    }
                    "atan2" | "hypot" => {
                        need(n, 2)?;
                        if n > 2 {
                            return Err(format!("function '{name}' takes 2 arguments"));
                        }
                        if name == "atan2" {
                            vals[0].atan2(vals[1])
                        } else {
                            vals[0].hypot(vals[1])
                        }
                    }
                    "min" | "max" | "pow" => {
                        need(n, 2)?;
                        if n > 2 {
                            return Err(format!("function '{name}' takes 2 arguments"));
                        }
                        match name.as_str() {
                            "min" => vals[0].min(vals[1]),
                            "max" => vals[0].max(vals[1]),
                            _ => vals[0].powf(vals[1]),
                        }
                    }
                    "step" => {
                        need(n, 2)?;
                        if n > 2 {
                            return Err("function 'step' takes 2 arguments".to_string());
                        }
                        if vals[1] >= vals[0] {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    "smoothstep" => {
                        need(n, 3)?;
                        if n > 3 {
                            return Err("function 'smoothstep' takes 3 arguments".to_string());
                        }
                        let (e0, e1, x) = (vals[0], vals[1], vals[2]);
                        if (e1 - e0).abs() < 1e-8 {
                            if x >= e1 {
                                1.0
                            } else {
                                0.0
                            }
                        } else {
                            let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
                            t * t * (3.0 - 2.0 * t)
                        }
                    }
                    "clamp" => {
                        need(n, 3)?;
                        if n > 3 {
                            return Err("function 'clamp' takes 3 arguments".to_string());
                        }
                        vals[0].clamp(vals[1].min(vals[2]), vals[2].max(vals[1]))
                    }
                    "mix" | "lerp" => {
                        need(n, 3)?;
                        if n > 3 {
                            return Err(format!("function '{name}' takes 3 arguments"));
                        }
                        vals[0] + (vals[1] - vals[0]) * vals[2]
                    }
                    other => return Err(format!("unknown function '{other}'")),
                }
            }
        })
    }
}

/// Evaluate a parsed script for one pixel. Returns the scalar value; callers
/// clamp it to 0..1 for the output image.
pub fn eval_script(program: &ScriptProgram, ctx: &PixelContext<'_>) -> Result<f32, String> {
    let mut exec = Exec {
        ctx,
        vars: BTreeMap::new(),
        steps: 0,
        loops: 0,
        result: None,
    };
    exec.run_block(&program.stmts)?;
    if let Some(v) = exec.result {
        return Ok(v);
    }
    if let Some(v) = exec.vars.get("out") {
        return Ok(*v);
    }
    Err("script finished without 'return' or assignment to 'out'".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(in_a: f32, in_b: f32) -> PixelContext<'static> {
        fn zero(_: f32, _: f32) -> f32 {
            0.0
        }
        static ZERO: fn(f32, f32) -> f32 = zero;
        PixelContext {
            in_a,
            in_b,
            u: 0.25,
            v: 0.75,
            x: 4.0,
            y: 6.0,
            size: 16.0,
            sample_a: &ZERO,
            sample_b: &ZERO,
        }
    }

    #[test]
    fn parses_and_evaluates_math_and_control_flow() {
        let p = parse_script(
            "let t = in_a * 0.5 + 0.25; if (t > 0.4) { t = t + 0.1; } else { t = 0.0; } return clamp(t + 0.1 * sin(0.0), 0, 1);",
        )
        .unwrap();
        let v = eval_script(&p, &ctx(0.4, 0.5)).unwrap();
        assert!((v - 0.55).abs() < 1e-5, "{v}");
    }

    #[test]
    fn while_loop_and_out_variable() {
        let p = parse_script("let i = 0; while (i < 4) { i = i + 1; } out = i / 8.0;").unwrap();
        let v = eval_script(&p, &ctx(0.0, 0.0)).unwrap();
        assert!((v - 0.5).abs() < 1e-6, "{v}");
    }

    #[test]
    fn syntax_and_runtime_errors_are_clear() {
        assert!(parse_script("").is_err());
        assert!(parse_script("let x = ;").is_err());
        assert!(parse_script("return 1").is_err());
        let div = parse_script("return 1 / 0;").unwrap();
        assert!(eval_script(&div, &ctx(0.0, 0.0))
            .unwrap_err()
            .contains("division by zero"));
        let unknown = parse_script("return mystery + 1;").unwrap();
        assert!(eval_script(&unknown, &ctx(0.0, 0.0))
            .unwrap_err()
            .contains("unknown variable"));
        let looped = parse_script("while (1) { } return 0;").unwrap();
        assert!(eval_script(&looped, &ctx(0.0, 0.0))
            .unwrap_err()
            .contains("loop iteration limit"));
    }
}
