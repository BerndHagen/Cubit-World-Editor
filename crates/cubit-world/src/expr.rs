//! WorldEdit's expression language, as its grammar (`Expression.g4`) and its
//! evaluator read it: what masks (`=y<64`), generated shapes and
//! deformations compute for each block.
//!
//! Operators, from the loosest: assignments (`=`, `+=`, `-=`, `*=`, `/=`,
//! `%=`, `^=`), `?:`, `||`, `&&`, `== != ~=`, `< > <= >=`, `<< >>`, `+ -`,
//! `* / %`, `^` (powers, from the left: `2^3^2` is 64), then the signs `-`,
//! `+`, `!`, `~` and `++`, `--` (so `-2^2` is 4), and `!` after a number for
//! its factorial. True is anything but 0; `a && b` is b where a is true,
//! `a || b` is a where a is true.
//!
//! Statements are parted by `;` or grouped by `{ }`: `if`/`else`, `while`,
//! `do`/`while`, `for (init; condition; update)`, `for (i = first, last)`,
//! `switch`, `break`, `continue` and `return`. The value of a program is its
//! last statement's. A variable starts at 0 and must be set somewhere in the
//! program. A loop running more than 256 times has no result, as WorldEdit
//! stops it; so does a program of more than a million loop runs.
//!
//! `random()` and `randint(n)` draw by the block's position, the same each
//! time, so a preview shows what its apply does. Not built, each named when
//! used: the block numbers of before 1.13 (`query`, `type`, `data`), the
//! noise functions and the shared buffers (`megabuf`).

use std::fmt;

/// Why an expression's text is not one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError(pub String);

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ExprError {}

fn fail<T>(why: impl Into<String>) -> Result<T, ExprError> {
    Err(ExprError(why.into()))
}

/// The most variables of a program, x, y and z among them.
const VARIABLES: usize = 64;
/// The most times a loop runs, as in WorldEdit.
const LOOP_MAX: u32 = 256;
/// The most loop runs of one evaluation, loops within loops counted together.
const STEPS_MAX: u32 = 1_000_000;

/// A program of WorldEdit's expression language, read and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    body: Vec<St>,
}

/// What a program computed for a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Computed {
    /// Its last statement's value, or what it returned.
    pub value: f64,
    /// x, y and z as it left them.
    pub at: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
enum St {
    Value(Ex),
    Block(Vec<St>),
    If(Ex, Box<St>, Option<Box<St>>),
    While(Ex, Box<St>),
    DoWhile(Box<St>, Ex),
    For(Ex, Ex, Ex, Box<St>),
    Range(usize, Ex, Ex, Box<St>),
    /// Cases in order, then the default's body.
    Switch(Ex, Vec<(f64, Vec<St>)>, Option<Vec<St>>),
    Break,
    Continue,
    Return(Ex),
    Empty,
}

/// A switch's cases in order, and its default.
type Cases = (Vec<(f64, Vec<St>)>, Option<Vec<St>>);

#[derive(Clone, Debug, PartialEq)]
enum Ex {
    Number(f64),
    Var(usize),
    Unary(char, Box<Ex>),
    Factorial(Box<Ex>),
    Binary(&'static str, Box<Ex>, Box<Ex>),
    Ternary(Box<Ex>, Box<Ex>, Box<Ex>),
    Call(&'static str, Vec<Ex>),
    /// A variable set to the value, or with an operator to what it makes of both.
    Assign(usize, Option<&'static str>, Box<Ex>),
    /// A variable stepped by 1 or -1; `true` gives its value from before.
    Step(usize, f64, bool),
    /// `rotate(a, b, angle)`: two variables turned about 0.
    Rotate(usize, usize, Box<Ex>),
    Swap(usize, usize),
}

// ----- Reading -----------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Op(&'static str),
}

/// Longer ones first, where one starts another.
const OPERATORS: &[&str] = &[
    "<<", ">>", "<=", ">=", "==", "!=", "~=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "^=",
    "+", "-", "*", "/", "%", "^", "<", ">", "!", "~", "?", ":", "(", ")", "{", "}", ",", ";", "=",
];

const FUNCTIONS: &[(&str, usize)] = &[
    ("abs", 1),
    ("acos", 1),
    ("asin", 1),
    ("atan2", 2),
    ("atan", 1),
    ("cbrt", 1),
    ("ceil", 1),
    ("cos", 1),
    ("cosh", 1),
    ("exp", 1),
    ("floor", 1),
    ("ln", 1),
    ("log", 1),
    ("log10", 1),
    ("rint", 1),
    ("round", 1),
    ("sin", 1),
    ("sinh", 1),
    ("sqrt", 1),
    ("tan", 1),
    ("tanh", 1),
    ("random", 0),
    ("randint", 1),
];

const KEYWORDS: &[&str] =
    &["if", "else", "while", "do", "for", "break", "continue", "return", "switch", "case", "default"];

fn tokens(text: &str) -> Result<Vec<Tok>, ExprError> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let c = bytes[i] as char;
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < text.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            if i < text.len() && matches!(bytes[i], b'e' | b'E') {
                let mut j = i + 1;
                if j < text.len() && matches!(bytes[j], b'+' | b'-') {
                    j += 1;
                }
                if j < text.len() && bytes[j].is_ascii_digit() {
                    i = j;
                    while i < text.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let n = text[start..i]
                .parse()
                .map_err(|_| ExprError(format!("\"{}\" is not a number.", &text[start..i])))?;
            out.push(Tok::Num(n));
        } else if c.is_ascii_alphabetic() {
            let start = i;
            while i < text.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Ident(text[start..i].to_owned()));
        } else if let Some(op) = OPERATORS.iter().find(|o| text[i..].starts_with(**o)) {
            out.push(Tok::Op(op));
            i += op.len();
        } else {
            let c = text[i..].chars().next().unwrap_or(c);
            return fail(format!("\"{c}\" cannot be in an expression."));
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    /// Names by slot; x, y and z first.
    names: Vec<String>,
    /// Which slots the program sets.
    set: Vec<bool>,
    /// How many loops are open (break and continue), and switches (break).
    loops: usize,
    switches: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn is(&self, ahead: usize, op: &str) -> bool {
        matches!(self.toks.get(self.at + ahead), Some(Tok::Op(o)) if *o == op)
    }

    fn eat(&mut self, op: &str) -> bool {
        let hit = self.is(0, op);
        self.at += usize::from(hit);
        hit
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Ident(w)) if w == word);
        self.at += usize::from(hit);
        hit
    }

    fn need(&mut self, op: &str, after: &str) -> Result<(), ExprError> {
        if self.eat(op) { Ok(()) } else { fail(format!("A {op} is missing {after}.")) }
    }

    fn slot(&mut self, name: &str) -> Result<usize, ExprError> {
        if let Some(i) = self.names.iter().position(|n| n == name) {
            return Ok(i);
        }
        if matches!(name, "type" | "data") {
            return fail(format!(
                "\"{name}\" is a block's number from before 1.13, which these worlds do not have."
            ));
        }
        if self.names.len() == VARIABLES {
            return fail(format!("An expression has at most {VARIABLES} variables."));
        }
        self.names.push(name.to_owned());
        self.set.push(false);
        Ok(self.names.len() - 1)
    }

    /// The slot of a variable being set.
    fn target(&mut self, name: &str) -> Result<usize, ExprError> {
        if matches!(name, "e" | "pi" | "true" | "false") || KEYWORDS.contains(&name) {
            return fail(format!("\"{name}\" cannot be set."));
        }
        let slot = self.slot(name)?;
        self.set[slot] = true;
        Ok(slot)
    }

    /// Statements up to a `}`, a `case`, a `default` or the end.
    fn statements(&mut self) -> Result<Vec<St>, ExprError> {
        let mut out: Vec<St> = Vec::new();
        loop {
            match self.peek() {
                None | Some(Tok::Op("}")) => break,
                Some(Tok::Ident(w)) if w == "case" || w == "default" => break,
                _ => {}
            }
            // The grammar takes two values side by side as two statements;
            // it is almost always a missing operator.
            let parted = self.at == 0 || matches!(self.toks[self.at - 1], Tok::Op(";" | "{" | "}" | ":"));
            if !parted && matches!(out.last(), Some(St::Value(_))) {
                return fail("Two values stand side by side: join them with && or ||, or part them with ;.");
            }
            out.push(self.statement()?);
        }
        Ok(out)
    }

    fn condition(&mut self, word: &str) -> Result<Ex, ExprError> {
        self.need("(", &format!("after {word}"))?;
        let c = self.expression()?;
        self.need(")", &format!("after the condition of {word}"))?;
        Ok(c)
    }

    fn looped(&mut self) -> Result<Box<St>, ExprError> {
        self.loops += 1;
        let body = self.statement();
        self.loops -= 1;
        Ok(Box::new(body?))
    }

    fn statement(&mut self) -> Result<St, ExprError> {
        if self.eat(";") {
            return Ok(St::Empty);
        }
        let st = if self.eat("{") {
            let body = self.statements()?;
            self.need("}", "at the end of a block")?;
            St::Block(body)
        } else if self.eat_word("if") {
            let c = self.condition("if")?;
            let yes = Box::new(self.statement()?);
            let no = if self.eat_word("else") { Some(Box::new(self.statement()?)) } else { None };
            St::If(c, yes, no)
        } else if self.eat_word("while") {
            let c = self.condition("while")?;
            St::While(c, self.looped()?)
        } else if self.eat_word("do") {
            let body = self.looped()?;
            if !self.eat_word("while") {
                return fail("A do needs its while after the body.");
            }
            St::DoWhile(body, self.condition("while")?)
        } else if self.eat_word("for") {
            self.for_loop()?
        } else if self.eat_word("switch") {
            self.switch()?
        } else if self.eat_word("break") {
            if self.loops + self.switches == 0 {
                return fail("A break needs a loop or a switch around it.");
            }
            St::Break
        } else if self.eat_word("continue") {
            if self.loops == 0 {
                return fail("A continue needs a loop around it.");
            }
            St::Continue
        } else if self.eat_word("return") {
            St::Return(self.expression()?)
        } else {
            St::Value(self.expression()?)
        };
        self.eat(";");
        Ok(st)
    }

    fn for_loop(&mut self) -> Result<St, ExprError> {
        self.need("(", "after for")?;
        // `for (i = first, last)` counts; `for (init; condition; update)` is the general one.
        if let (Some(Tok::Ident(name)), true) = (self.peek().cloned(), self.is(1, "=")) {
            let back = self.at;
            self.at += 2;
            let first = self.expression()?;
            if self.eat(",") {
                let slot = self.target(&name)?;
                let last = self.expression()?;
                self.need(")", "after the bounds of for")?;
                return Ok(St::Range(slot, first, last, self.looped()?));
            }
            self.at = back;
        }
        let init = self.expression()?;
        self.need(";", "after the start of for")?;
        let condition = self.expression()?;
        self.need(";", "after the condition of for")?;
        let update = self.expression()?;
        self.need(")", "after the update of for")?;
        Ok(St::For(init, condition, update, self.looped()?))
    }

    fn switch(&mut self) -> Result<St, ExprError> {
        let target = self.condition("switch")?;
        self.need("{", "after switch")?;
        // WorldEdit refuses a continue in a switch, whatever loop is around it.
        let loops = std::mem::take(&mut self.loops);
        self.switches += 1;
        let held = self.cases();
        self.switches -= 1;
        self.loops = loops;
        let (cases, default) = held?;
        Ok(St::Switch(target, cases, default))
    }

    /// A switch's cases and its default, the { before them read.
    fn cases(&mut self) -> Result<Cases, ExprError> {
        let (mut cases, mut default): Cases = (Vec::new(), None);
        while !self.eat("}") {
            if self.eat_word("case") {
                let Some(Tok::Num(key)) = self.peek().cloned() else {
                    return fail("A case needs a number.");
                };
                self.at += 1;
                self.need(":", "after a case")?;
                #[allow(clippy::float_cmp)]
                if cases.iter().any(|(k, _)| *k == key) {
                    return fail(format!("The case {key} is there twice."));
                }
                let body = self.statements()?;
                cases.push((key, body));
            } else if self.eat_word("default") {
                self.need(":", "after default")?;
                if default.is_some() {
                    return fail("A switch has one default.");
                }
                default = Some(self.statements()?);
            } else {
                return fail("A switch holds cases: case 1: ... default: ...");
            }
        }
        Ok((cases, default))
    }

    fn expression(&mut self) -> Result<Ex, ExprError> {
        const ASSIGN: &[(&str, Option<&str>)] = &[
            ("=", None),
            ("^=", Some("^")),
            ("*=", Some("*")),
            ("/=", Some("/")),
            ("%=", Some("%")),
            ("+=", Some("+")),
            ("-=", Some("-")),
        ];
        if let (Some(Tok::Ident(name)), Some(Tok::Op(op))) =
            (self.peek().cloned(), self.toks.get(self.at + 1).cloned())
            && let Some((_, how)) = ASSIGN.iter().find(|(o, _)| *o == op)
        {
            self.at += 2;
            let slot = self.target(&name)?;
            return Ok(Ex::Assign(slot, *how, Box::new(self.expression()?)));
        }
        self.ternary()
    }

    fn ternary(&mut self) -> Result<Ex, ExprError> {
        let cond = self.binary(0)?;
        if self.eat("?") {
            let yes = self.expression()?;
            if !self.eat(":") {
                return fail("A ? in an expression needs its :.");
            }
            let no = self.ternary()?;
            return Ok(Ex::Ternary(Box::new(cond), Box::new(yes), Box::new(no)));
        }
        if self.is(0, "=") {
            return fail("Only a variable can be set with =; == compares.");
        }
        Ok(cond)
    }

    fn binary(&mut self, level: usize) -> Result<Ex, ExprError> {
        const LEVELS: &[&[&str]] = &[
            &["||"],
            &["&&"],
            &["==", "!=", "~="],
            &["<", ">", "<=", ">="],
            &["<<", ">>"],
            &["+", "-"],
            &["*", "/", "%"],
            &["^"],
        ];
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        while let Some(Tok::Op(op)) = self.peek() {
            let op = *op;
            if !LEVELS[level].contains(&op) {
                break;
            }
            self.at += 1;
            let right = self.binary(level + 1)?;
            left = Ex::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Ex, ExprError> {
        for (op, by) in [("++", 1.0), ("--", -1.0)] {
            if self.eat(op) {
                let Some(Tok::Ident(name)) = self.peek().cloned() else {
                    return fail(format!("{op} steps a variable."));
                };
                self.at += 1;
                return Ok(Ex::Step(self.target(&name)?, by, false));
            }
        }
        for op in ["-", "+", "!", "~"] {
            if self.eat(op) {
                let inner = self.unary()?;
                return Ok(if op == "+" {
                    inner
                } else {
                    Ex::Unary(op.chars().next().unwrap_or('-'), Box::new(inner))
                });
            }
        }
        let mut e = self.primary()?;
        while self.eat("!") {
            e = Ex::Factorial(Box::new(e));
        }
        Ok(e)
    }

    fn primary(&mut self) -> Result<Ex, ExprError> {
        let tok = self.peek().cloned();
        self.at += 1;
        match tok {
            Some(Tok::Num(n)) => Ok(Ex::Number(n)),
            Some(Tok::Op("(")) => {
                let e = self.expression()?;
                if !self.eat(")") {
                    return fail("A ( in the expression is not closed.");
                }
                Ok(e)
            }
            Some(Tok::Ident(name)) => {
                if KEYWORDS.contains(&name.as_str()) {
                    return fail(format!("\"{name}\" starts a statement; it cannot stand inside a value."));
                }
                if self.eat("(") {
                    return self.call(&name);
                }
                for (op, by) in [("++", 1.0), ("--", -1.0)] {
                    if self.eat(op) {
                        return Ok(Ex::Step(self.target(&name)?, by, true));
                    }
                }
                Ok(match name.as_str() {
                    "e" => Ex::Number(std::f64::consts::E),
                    "pi" => Ex::Number(std::f64::consts::PI),
                    "true" => Ex::Number(1.0),
                    "false" => Ex::Number(0.0),
                    _ => Ex::Var(self.slot(&name)?),
                })
            }
            Some(Tok::Op(op)) => fail(format!("\"{op}\" cannot stand here in the expression.")),
            None => fail("The expression ends too soon."),
        }
    }

    /// A function with its arguments, the ( after its name read.
    fn call(&mut self, name: &str) -> Result<Ex, ExprError> {
        let mut args = Vec::new();
        if !self.eat(")") {
            loop {
                args.push(self.expression()?);
                if self.eat(")") {
                    break;
                }
                if !self.eat(",") {
                    return fail(format!("The arguments of {name} need commas and a closing )."));
                }
            }
        }
        if let Some((f, arity)) = FUNCTIONS.iter().find(|(f, _)| *f == name) {
            if args.len() != *arity {
                let word = if *arity == 1 { "argument" } else { "arguments" };
                return fail(format!("{name} takes {arity} {word}."));
            }
            return Ok(Ex::Call(f, args));
        }
        if let Some(f) = ["max", "min"].into_iter().find(|f| *f == name) {
            if args.is_empty() {
                return fail(format!("{name} takes 1 argument or more."));
            }
            return Ok(Ex::Call(f, args));
        }
        match (name, args.as_slice()) {
            ("rotate", [Ex::Var(a), Ex::Var(b), angle]) => {
                (self.set[*a], self.set[*b]) = (true, true);
                return Ok(Ex::Rotate(*a, *b, Box::new(angle.clone())));
            }
            ("swap", [Ex::Var(a), Ex::Var(b)]) => {
                (self.set[*a], self.set[*b]) = (true, true);
                return Ok(Ex::Swap(*a, *b));
            }
            _ => {}
        }
        fail(match name {
            "rotate" => "rotate takes two variables and an angle, such as rotate(x, z, pi/4).".to_owned(),
            "swap" => "swap takes two variables, such as swap(x, z).".to_owned(),
            "query" | "queryAbs" | "queryRel" => format!(
                "{name} asks for blocks by their numbers from before 1.13, which these worlds do not have; a mask such as >stone looks at blocks."
            ),
            "perlin" | "voronoi" | "ridgedmulti" | "megabuf" | "gmegabuf" | "closest" | "gclosest" => {
                format!("{name} is not built.")
            }
            _ => format!("\"{name}\" is not a function of expressions."),
        })
    }
}

// ----- Computing ---------------------------------------------------------

/// How a statement ended: with its value, or leaving what is around it.
enum Flow {
    Next(Option<f64>),
    Break,
    Continue,
    Return(f64),
    /// A loop ran too often: the program has no result.
    Stopped,
}

struct Env {
    vars: [f64; VARIABLES],
    block: [i32; 3],
    draws: u64,
    steps: u32,
}

fn truth(v: f64) -> bool {
    v != 0.0
}

fn flag(b: bool) -> f64 {
    if b { 1.0 } else { 0.0 }
}

#[allow(clippy::cast_possible_truncation)]
fn long(v: f64) -> i64 {
    v as i64
}

/// WorldEdit's `~=`: at most 450,359,963 steps of a double apart.
fn near(a: f64, b: f64) -> bool {
    let ordered = |v: f64| {
        let bits = v.to_bits().cast_signed();
        if bits < 0 { i64::MIN.wrapping_sub(bits) } else { bits }
    };
    ordered(a).wrapping_sub(ordered(b)).wrapping_abs() <= 450_359_963
}

#[allow(clippy::float_cmp, clippy::cast_precision_loss)]
fn binary(op: &str, a: f64, b: f64) -> f64 {
    // Java shifts by the low six bits of the distance.
    let distance = |b: f64| u32::try_from(long(b) & 63).unwrap_or(0);
    match op {
        "+" => a + b,
        "-" => a - b,
        "*" => a * b,
        "/" => a / b,
        "%" => a % b,
        "^" => a.powf(b),
        "<<" => long(a).wrapping_shl(distance(b)) as f64,
        ">>" => long(a).wrapping_shr(distance(b)) as f64,
        "<" => flag(a < b),
        ">" => flag(a > b),
        "<=" => flag(a <= b),
        ">=" => flag(a >= b),
        // Exactly, as Java compares.
        "==" => flag(a == b),
        "!=" => flag(a != b),
        _ => flag(near(a, b)),
    }
}

impl Expr {
    /// A program from its text.
    pub fn parse(text: &str) -> Result<Self, ExprError> {
        if text.trim().is_empty() {
            return fail("An expression is missing, such as y<64.");
        }
        let names: Vec<String> = ["x", "y", "z"].map(str::to_owned).to_vec();
        let mut p = Parser { toks: tokens(text)?, at: 0, names, set: vec![true; 3], loops: 0, switches: 0 };
        let body = p.statements()?;
        match p.peek() {
            None => {}
            Some(Tok::Op("}")) => return fail("A } has no { before it."),
            _ => return fail("A case or default needs a switch around it."),
        }
        if let Some(i) = p.set.iter().position(|s| !s) {
            return fail(format!(
                "\"{}\" is not known in an expression: it has x, y, z, e, pi, true and false, and the variables it sets.",
                p.names[i]
            ));
        }
        if body.iter().all(|s| matches!(s, St::Empty)) {
            return fail("The expression says nothing.");
        }
        Ok(Self { body })
    }

    /// Whether the whole program is one plain `a = b`, which in a condition
    /// is almost always a mistyped `==`.
    pub fn only_sets(&self) -> bool {
        matches!(self.body.as_slice(), [St::Value(Ex::Assign(_, None, _))])
    }

    /// What it computes with x, y and z at `at`, for the block at `block`
    /// (whose position draws its random numbers); `None` for a program
    /// without a result.
    pub fn run(&self, at: [f64; 3], block: [i32; 3]) -> Option<Computed> {
        let mut env = Env { vars: [0.0; VARIABLES], block, draws: 0, steps: 0 };
        env.vars[..3].copy_from_slice(&at);
        let value = match env.all(&self.body) {
            Flow::Next(v) => v.unwrap_or(0.0),
            Flow::Return(v) => v,
            _ => return None,
        };
        Some(Computed { value, at: [env.vars[0], env.vars[1], env.vars[2]] })
    }

    /// Its value for a block at its own place; NaN without a result.
    pub fn eval(&self, block: [i32; 3]) -> f64 {
        self.run(block.map(f64::from), block).map_or(f64::NAN, |c| c.value)
    }
}

impl Env {
    fn all(&mut self, body: &[St]) -> Flow {
        let mut last = None;
        for st in body {
            match self.statement(st) {
                // An empty statement leaves the value of the one before.
                Flow::Next(v) => last = v.or(last),
                other => return other,
            }
        }
        Flow::Next(last)
    }

    /// Counts a run of a loop; false past the most.
    fn step(&mut self, runs: &mut u32) -> bool {
        *runs += 1;
        self.steps += 1;
        *runs <= LOOP_MAX && self.steps <= STEPS_MAX
    }

    /// Runs a loop's body once: `Some` when the loop ends with it.
    fn body(&mut self, st: &St, last: &mut Option<f64>) -> Option<Flow> {
        match self.statement(st) {
            Flow::Next(v) => {
                *last = v;
                None
            }
            Flow::Continue => None,
            Flow::Break => Some(Flow::Next(*last)),
            other => Some(other),
        }
    }

    fn statement(&mut self, st: &St) -> Flow {
        let (mut runs, mut last) = (0, None);
        match st {
            St::Empty => Flow::Next(None),
            St::Value(e) => Flow::Next(Some(self.value(e))),
            St::Block(body) => self.all(body),
            St::If(c, yes, no) => {
                if truth(self.value(c)) {
                    self.statement(yes)
                } else {
                    no.as_ref().map_or(Flow::Next(None), |n| self.statement(n))
                }
            }
            St::While(c, body) => {
                while truth(self.value(c)) {
                    if !self.step(&mut runs) {
                        return Flow::Stopped;
                    }
                    if let Some(end) = self.body(body, &mut last) {
                        return end;
                    }
                }
                Flow::Next(last)
            }
            St::DoWhile(body, c) => loop {
                if !self.step(&mut runs) {
                    return Flow::Stopped;
                }
                if let Some(end) = self.body(body, &mut last) {
                    return end;
                }
                if !truth(self.value(c)) {
                    return Flow::Next(last);
                }
            },
            St::For(init, c, update, body) => {
                self.value(init);
                while truth(self.value(c)) {
                    if !self.step(&mut runs) {
                        return Flow::Stopped;
                    }
                    if let Some(end) = self.body(body, &mut last) {
                        return end;
                    }
                    self.value(update);
                }
                Flow::Next(last)
            }
            St::Range(slot, first, to, body) => {
                let mut i = self.value(first);
                let to = self.value(to);
                while i <= to {
                    if !self.step(&mut runs) {
                        return Flow::Stopped;
                    }
                    self.vars[*slot] = i;
                    if let Some(end) = self.body(body, &mut last) {
                        return end;
                    }
                    i += 1.0;
                }
                Flow::Next(last)
            }
            St::Switch(target, cases, default) => {
                let v = self.value(target);
                let mut falling = false;
                for (key, body) in cases {
                    #[allow(clippy::float_cmp)]
                    if falling || *key == v {
                        match self.all(body) {
                            Flow::Next(r) => last = r,
                            Flow::Break => return Flow::Next(last),
                            other => return other,
                        }
                        falling = true;
                    }
                }
                // The default runs where no case does, or the last one falls into it.
                match default {
                    Some(body) => match self.all(body) {
                        Flow::Break => Flow::Next(last),
                        other => other,
                    },
                    None => Flow::Next(last),
                }
            }
            St::Break => Flow::Break,
            St::Continue => Flow::Continue,
            St::Return(e) => Flow::Return(self.value(e)),
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn value(&mut self, e: &Ex) -> f64 {
        match e {
            Ex::Number(n) => *n,
            Ex::Var(i) => self.vars[*i],
            Ex::Unary(op, e) => {
                let v = self.value(e);
                match op {
                    '-' => -v,
                    '!' => flag(!truth(v)),
                    _ => !long(v) as f64,
                }
            }
            Ex::Factorial(e) => {
                let n = self.value(e).trunc();
                if n < 0.0 {
                    0.0
                } else if n > 170.0 {
                    f64::INFINITY
                } else {
                    (1..=long(n)).map(|i| i as f64).product()
                }
            }
            Ex::Binary("&&", a, b) => {
                if truth(self.value(a)) {
                    self.value(b)
                } else {
                    0.0
                }
            }
            Ex::Binary("||", a, b) => {
                let a = self.value(a);
                if truth(a) { a } else { self.value(b) }
            }
            Ex::Binary(op, a, b) => {
                let a = self.value(a);
                binary(op, a, self.value(b))
            }
            Ex::Ternary(c, yes, no) => {
                if truth(self.value(c)) {
                    self.value(yes)
                } else {
                    self.value(no)
                }
            }
            Ex::Assign(slot, op, e) => {
                let v = self.value(e);
                self.vars[*slot] = op.map_or(v, |op| binary(op, self.vars[*slot], v));
                self.vars[*slot]
            }
            Ex::Step(slot, by, before) => {
                let was = self.vars[*slot];
                self.vars[*slot] = was + by;
                if *before { was } else { was + by }
            }
            Ex::Rotate(a, b, angle) => {
                let (sin, cos) = self.value(angle).sin_cos();
                let (x, y) = (self.vars[*a], self.vars[*b]);
                self.vars[*a] = x * cos - y * sin;
                self.vars[*b] = x * sin + y * cos;
                0.0
            }
            Ex::Swap(a, b) => {
                self.vars.swap(*a, *b);
                0.0
            }
            Ex::Call(f, args) => self.call(f, args),
        }
    }

    fn call(&mut self, f: &str, args: &[Ex]) -> f64 {
        if matches!(f, "max" | "min") {
            let pick = if f == "max" { f64::max } else { f64::min };
            return args.iter().map(|a| self.value(a)).reduce(pick).unwrap_or(0.0);
        }
        let x = args.first().map_or(0.0, |a| self.value(a));
        match f {
            "abs" => x.abs(),
            "acos" => x.acos(),
            "asin" => x.asin(),
            "atan2" => {
                let over = args.get(1).map_or(0.0, |a| self.value(a));
                x.atan2(over)
            }
            "atan" => x.atan(),
            "cbrt" => x.cbrt(),
            "ceil" => x.ceil(),
            "cos" => x.cos(),
            "cosh" => x.cosh(),
            "exp" => x.exp(),
            "floor" => x.floor(),
            "ln" | "log" => x.ln(),
            "log10" => x.log10(),
            "rint" => x.round_ties_even(),
            // Java's Math.round: halves up.
            "round" => (x + 0.5).floor(),
            "sin" => x.sin(),
            "sinh" => x.sinh(),
            "sqrt" => x.sqrt(),
            "tan" => x.tan(),
            "tanh" => x.tanh(),
            _ => {
                // Each draw of a program its own, the same for the block each time.
                self.draws += 1;
                let r = crate::mask::position_noise(self.block, 0x5EED ^ (self.draws << 20));
                if f == "random" { r } else { (r * x.floor().max(0.0)).floor() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, p: [f64; 3]) -> Computed {
        Expr::parse(text).expect(text).run(p, [2, 3, 4]).expect(text)
    }

    fn value(text: &str) -> f64 {
        at(text, [2.0, 3.0, 4.0]).value
    }

    fn close(text: &str, want: f64) {
        let got = value(text);
        assert!((got - want).abs() < 1e-9, "{text}: {got}, not {want}");
    }

    #[test]
    fn operators_bind_as_worldedits_grammar_has_them() {
        close("2^3^2", 64.0);
        close("-2^2", 4.0);
        close("1 - 2^2", -3.0);
        close("3! + 1", 7.0);
        close("(0-1)!", 0.0);
        close("1 << 4 >> 1", 8.0);
        close("~0", -1.0);
        close("7 % 3 + 1.5e1", 16.0);
        close("x != 2 ? 10 : 20", 20.0);
        // True is anything but 0, and the sides' own values come out.
        close("(0-3) && 5", 5.0);
        close("0 || 7", 7.0);
        close("0.5 || 7", 0.5);
        close("!0.5", 0.0);
        close("1.001 ~= 1", 0.0);
        close("0.1 + 0.2 == 0.3", 0.0);
        close("0.1 + 0.2 ~= 0.3", 1.0);
    }

    #[test]
    fn functions_compute_as_javas() {
        close("max(x, y, z, 1) + min(1, 2)", 5.0);
        close("sqrt(16) + abs(-1) + floor(2.7) + round(2.5) + rint(2.5)", 12.0);
        close("round(-2.5)", -2.0);
        let r = value("random()");
        assert!((0.0..1.0).contains(&r) && (value("random()") - r).abs() < 1e-12, "the same each time");
        assert!(value("random() - random()").abs() > 1e-9, "two draws differ");
        assert!((0..50).all(|i| {
            let v = Expr::parse("randint(3)").unwrap().eval([i, 0, 0]);
            [0.0, 1.0, 2.0].contains(&v)
        }));
    }

    #[test]
    fn variables_and_statements_run() {
        close("a = 3; a += x; a * 2", 10.0);
        close("a = b = 2; a + b", 4.0);
        close("i = 5; j = i++; k = ++i; i * 100 + j * 10 + k", 757.0);
        close("if (x > 1) 5; else 6;", 5.0);
        close("if (x > 3) { 5 } else if (x > 1) { 6 } else 7", 6.0);
        close("s = 0; for (i = 1, 4) s += i; s", 10.0);
        close("s = 0; for (i = 0; i < 10; i++) { if (i == 2) continue; if (i == 5) break; s += i; } s", 8.0);
        close("n = 0; while (n < 7) n++; n", 7.0);
        close("n = 0; do { n += 3; } while (n < 7); n", 9.0);
        close(
            "switch (x) { case 1: 10; break; case 2: r = 20; case 3: r += 1; break; default: r = 99; } r",
            21.0,
        );
        close("switch (9) { case 1: 10; default: 30; }", 30.0);
        close("return x * 10; 5", 20.0);
        close("5;;", 5.0);
        let runs = |t: &str| Expr::parse(t).unwrap().run([0.0; 3], [0; 3]).is_some();
        assert!(!runs("i = 0; while (1) i++; i"));
        assert!(runs("for (i = 1, 256) 1") && !runs("for (i = 1, 257) 1"));
    }

    #[test]
    fn positions_are_left_changed() {
        let turned = at("rotate(x, z, pi / 2)", [1.0, 5.0, 0.0]);
        assert!(turned.at[0].abs() < 1e-12 && (turned.at[2] - 1.0).abs() < 1e-12);
        assert_eq!(at("swap(x, y); z *= 2", [1.0, 5.0, 3.0]).at, [5.0, 1.0, 6.0]);
        assert_eq!(at("y -= 0.2 * sin(x * 5)", [0.0, 0.5, 0.0]).at, [0.0, 0.5, 0.0]);
    }

    #[test]
    fn mistakes_are_named() {
        let err = |t: &str| Expr::parse(t).unwrap_err().0;
        assert!(err("y<").contains("ends too soon"));
        assert!(err("y<3 z").contains("&&"));
        assert!(err("w > 1").contains("\"w\" is not known"));
        assert!(err("(x").contains("not closed"));
        assert!(err("x + 1 = 2").contains("=="));
        assert!(err("pi = 3").contains("cannot be set"));
        assert!(err("break").contains("loop"));
        assert!(err("for (i = 1, 3) { switch (i) { case 1: continue; } }").contains("loop"));
        assert!(err("if x 1").contains('('));
        assert!(err("data = 3").contains("before 1.13"));
        assert!(err("perlin(1, x, y, z, 1, 1, 1)").contains("not built"));
        assert!(err("rotate(x, 2, 1)").contains("two variables"));
        assert!(err("sin()").contains("takes 1 argument."));
        assert!(err("{ x").contains('}'));
        assert!(err("x }").contains("no {"));
        assert!(err("switch (x) { case 1: 1; case 1: 2; }").contains("twice"));
        assert!(err(";").contains("says nothing"));
        assert!(err("x @ 2").contains("\"@\""));
    }
}
