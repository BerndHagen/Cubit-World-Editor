//! A script's tokens as a tree.
//!
//! The syntax is JavaScript's, without what a script for a world has no use
//! for: classes, regular expressions, modules, generators and promises.
//! Each of those is named where it is met.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::ScriptError;
use crate::lex::{Kind, Token};
use crate::tree::{
    Binary, Block, Catch, Declare, Expr, ExprKind, For, ForOf, Function, Item, Key, Logical, Member, Name,
    Part, Pattern, PatternKind, Statement, StatementKind, Try, Unary, UpdateBy,
};
use crate::value::{Value, fixed_text, number_text};

type Result<T> = std::result::Result<T, ScriptError>;

/// How deep expressions and blocks may stand in one another.
const DEEPEST: usize = 400;
/// How many operators, members and calls may follow one another: each stands
/// in the next.
const LONGEST: usize = 4_000;

struct Parser<'a> {
    tokens: &'a [Token],
    /// By token: where the bracket that opens there closes.
    closing: Vec<Option<usize>>,
    i: usize,
    depth: usize,
    /// Whether `in` is the language's operator here: not in the head of a `for`.
    allow_in: bool,
    /// The tokens of the last brackets read, from `(` to after `)`.
    brackets: (usize, usize),
    /// What `break` and `continue` may leave here.
    within: Within,
}

/// The loops and names around a statement, within its function.
#[derive(Clone, Default)]
struct Within {
    looped: bool,
    switched: bool,
    /// The names given to statements, and whether each is a loop.
    labels: Vec<(Rc<str>, bool)>,
}

/// Where each bracket closes, found once: looked for from each, a script of
/// nothing but brackets would be read through again for every one.
fn closing(tokens: &[Token]) -> Vec<Option<usize>> {
    let mut found = vec![None; tokens.len()];
    let mut open = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            Kind::Sign("(" | "[" | "{") => open.push(i),
            Kind::Sign(")" | "]" | "}") => {
                if let Some(start) = open.pop() {
                    found[start] = Some(i);
                }
            }
            _ => {}
        }
    }
    found
}

/// The whole script, as the body of a function without parameters.
pub(crate) fn parse(tokens: &[Token]) -> Result<Function> {
    let closing = closing(tokens);
    let mut p = Parser {
        tokens,
        closing,
        i: 0,
        depth: 0,
        allow_in: true,
        brackets: (0, 0),
        within: Within::default(),
    };
    let mut body = Block::default();
    while p.kind() != &Kind::End {
        p.statement_into(&mut body)?;
    }
    Ok(function("script", 0, Vec::new(), None, body, false))
}

fn function(
    name: &str,
    at: u32,
    params: Vec<Part>,
    rest: Option<Pattern>,
    body: Block,
    arrow: bool,
) -> Function {
    Function {
        name: name.into(),
        at,
        params,
        rest,
        body,
        arrow,
        own_name: None,
        scope: RefCell::default(),
        slots: Cell::new(0),
        captures: RefCell::default(),
    }
}

fn expr(at: u32, kind: ExprKind) -> Expr {
    Expr { at, kind }
}

impl Parser<'_> {
    fn token(&self) -> &Token {
        &self.tokens[self.i.min(self.tokens.len() - 1)]
    }

    fn kind(&self) -> &Kind {
        &self.token().kind
    }

    fn ahead(&self, n: usize) -> &Kind {
        &self.tokens[(self.i + n).min(self.tokens.len() - 1)].kind
    }

    fn at(&self) -> u32 {
        self.token().at
    }

    fn next(&mut self) -> Token {
        let t = self.token().clone();
        self.i += 1;
        t
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T> {
        Err(ScriptError::new(message, self.at()))
    }

    /// What stands here, for messages.
    fn found(&self) -> String {
        match self.kind() {
            Kind::Number(n) => number_text(*n),
            Kind::Text(_) => "a text".to_owned(),
            Kind::Template(..) => "a template".to_owned(),
            Kind::Name(n) => n.clone(),
            Kind::Word(w) | Kind::Sign(w) => (*w).to_owned(),
            Kind::End => "the end".to_owned(),
        }
    }

    fn is(&self, sign: &str) -> bool {
        matches!(self.kind(), Kind::Sign(s) if *s == sign)
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.kind(), Kind::Word(w) if *w == word)
    }

    /// A name that has a meaning only in its place, such as `of`.
    fn is_name(&self, name: &str) -> bool {
        matches!(self.kind(), Kind::Name(n) if n == name)
    }

    fn eat(&mut self, sign: &str) -> bool {
        let there = self.is(sign);
        self.i += usize::from(there);
        there
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let there = self.is_word(word);
        self.i += usize::from(there);
        there
    }

    fn expect(&mut self, sign: &str) -> Result<()> {
        if self.eat(sign) { Ok(()) } else { self.fail(format!("{sign} is missing before {}", self.found())) }
    }

    fn name(&mut self) -> Result<String> {
        match self.kind() {
            Kind::Name(n) => {
                let n = n.clone();
                self.i += 1;
                Ok(n)
            }
            Kind::Word(w) => self.fail(format!("{w} is a word of the language, not a name")),
            _ => self.fail(format!("a name is missing before {}", self.found())),
        }
    }

    /// A statement ends with `;`, or where a line or the block does.
    fn end(&mut self) -> Result<()> {
        if self.eat(";") || self.is("}") || self.token().newline {
            return Ok(());
        }
        self.fail(format!("{} does not go on from here; is a ; or an operator missing?", self.found()))
    }

    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return self.fail("this stands too deep in other expressions or blocks");
        }
        let out = f(self);
        self.depth -= 1;
        out
    }

    // ----- Statements

    /// Reads a statement into a block; a function's declaration goes to its functions.
    fn statement_into(&mut self, block: &mut Block) -> Result<()> {
        if self.is_word("function") {
            let at = self.next().at;
            if self.is("*") {
                return self.fail("generators (function*) are not part of Cubit's scripts");
            }
            let name = self.name()?;
            let f = self.function_rest(&name, at)?;
            block.functions.push((Name::new(&name), Rc::new(f)));
            return Ok(());
        }
        let s = self.statement()?;
        block.statements.push(s);
        Ok(())
    }

    fn block(&mut self) -> Result<Block> {
        self.expect("{")?;
        let mut block = Block::default();
        while !self.eat("}") {
            if self.kind() == &Kind::End {
                return self.fail("a block { has no }");
            }
            self.deeper(|p| p.statement_into(&mut block))?;
        }
        Ok(block)
    }

    /// The statement after `if (...)`, a loop's head and the like.
    fn body(&mut self) -> Result<Statement> {
        if matches!(self.kind(), Kind::Word("let" | "const" | "function")) {
            return self.fail("a declaration here needs { } around it");
        }
        self.deeper(Self::statement)
    }

    /// A loop's body, which `break` and `continue` may leave.
    fn looped(&mut self) -> Result<Statement> {
        let around = self.within.clone();
        self.within.looped = true;
        let body = self.body()?;
        self.within = around;
        Ok(body)
    }

    /// Whether `break` or `continue` has something to leave here.
    fn may_leave(&self, word: &str, label: Option<&Rc<str>>) -> std::result::Result<(), String> {
        let goes_on = word == "continue";
        if let Some(label) = label {
            return match self.within.labels.iter().rev().find(|(l, _)| l == label) {
                None => Err(format!("nothing around this {word} is named {label}")),
                Some((_, false)) if goes_on => Err(format!("{label} is no loop, so there is no next pass")),
                Some(_) => Ok(()),
            };
        }
        match (self.within.looped, self.within.switched) {
            (true, _) => Ok(()),
            (false, true) if !goes_on => Ok(()),
            _ if goes_on => Err("continue stands in no loop".to_owned()),
            _ => Err("break stands in no loop or switch; return ends a script early".to_owned()),
        }
    }

    fn condition(&mut self) -> Result<Expr> {
        self.expect("(")?;
        let e = self.expression()?;
        self.expect(")")?;
        Ok(e)
    }

    fn statement(&mut self) -> Result<Statement> {
        let at = self.at();
        let kind = match self.kind().clone() {
            Kind::Sign(";") => {
                self.i += 1;
                StatementKind::Empty
            }
            Kind::Sign("{") => StatementKind::Block(self.block()?),
            Kind::Word(word) => match word {
                "let" | "const" | "var" => {
                    self.i += 1;
                    let declare = match word {
                        "let" => Declare::Let,
                        "const" => Declare::Const,
                        _ => Declare::Var,
                    };
                    let parts = self.declared(declare)?;
                    self.end()?;
                    StatementKind::Declare(declare, parts)
                }
                "if" => {
                    self.i += 1;
                    let test = self.condition()?;
                    let then = self.body()?;
                    let other = if self.eat_word("else") { Some(Box::new(self.body()?)) } else { None };
                    StatementKind::If(test, Box::new(then), other)
                }
                "for" => {
                    self.i += 1;
                    self.for_loop()?
                }
                "while" => {
                    self.i += 1;
                    let test = self.condition()?;
                    StatementKind::While(test, Box::new(self.looped()?))
                }
                "do" => {
                    self.i += 1;
                    let body = self.looped()?;
                    if !self.eat_word("while") {
                        return self.fail("do { } is followed by while (...)");
                    }
                    let test = self.condition()?;
                    self.eat(";");
                    StatementKind::DoWhile(Box::new(body), test)
                }
                "return" => {
                    self.i += 1;
                    let none = self.is(";") || self.is("}") || self.token().newline;
                    let value = if none { None } else { Some(self.expression()?) };
                    self.end()?;
                    StatementKind::Return(value)
                }
                "break" | "continue" => {
                    self.i += 1;
                    let label = match self.kind().clone() {
                        Kind::Name(n) if !self.token().newline => {
                            self.i += 1;
                            Some(n.as_str().into())
                        }
                        _ => None,
                    };
                    if let Err(why) = self.may_leave(word, label.as_ref()) {
                        return Err(ScriptError::new(why, at));
                    }
                    self.end()?;
                    if word == "break" { StatementKind::Break(label) } else { StatementKind::Continue(label) }
                }
                "throw" => {
                    self.i += 1;
                    let value = self.expression()?;
                    self.end()?;
                    StatementKind::Throw(value)
                }
                "try" => {
                    self.i += 1;
                    self.try_block()?
                }
                "switch" => {
                    self.i += 1;
                    self.switch()?
                }
                "class" => {
                    return self.fail("classes are not part of Cubit's scripts; use functions and objects");
                }
                "async" | "await" => {
                    return self.fail(format!(
                        "{word} is not needed: everything a script asks for is answered at once"
                    ));
                }
                "import" | "export" => {
                    return self
                        .fail("a script stands alone: it takes in no other files and gives nothing out");
                }
                "debugger" => {
                    self.i += 1;
                    self.end()?;
                    StatementKind::Empty
                }
                _ => self.expression_statement()?,
            },
            Kind::Name(label) if self.ahead(1) == &Kind::Sign(":") => {
                self.i += 2;
                let label: Rc<str> = label.as_str().into();
                let is_loop = matches!(self.kind(), Kind::Word("for" | "while" | "do"));
                self.within.labels.push((label.clone(), is_loop));
                let body = self.body()?;
                self.within.labels.pop();
                StatementKind::Label(label, Box::new(body))
            }
            _ => self.expression_statement()?,
        };
        Ok(Statement { at, kind })
    }

    fn expression_statement(&mut self) -> Result<StatementKind> {
        let e = self.expression()?;
        self.end()?;
        Ok(StatementKind::Expr(e))
    }

    fn declared(&mut self, declare: Declare) -> Result<Vec<Part>> {
        let mut parts = Vec::new();
        loop {
            let pattern = self.pattern()?;
            let value = if self.eat("=") { Some(self.assignment()?) } else { None };
            if value.is_none() && (declare == Declare::Const || !matches!(pattern.kind, PatternKind::Name(_)))
            {
                return self.fail("this declaration needs a value, = ...");
            }
            parts.push((pattern, value));
            if !self.eat(",") {
                return Ok(parts);
            }
        }
    }

    fn for_loop(&mut self) -> Result<StatementKind> {
        if self.is_word("await") {
            return self.fail("await is not needed: everything a script asks for is answered at once");
        }
        self.expect("(")?;
        let declare = match self.kind() {
            Kind::Word("let") => Some(Declare::Let),
            Kind::Word("const") => Some(Declare::Const),
            Kind::Word("var") => Some(Declare::Var),
            _ => None,
        };
        let at = self.at();
        self.allow_in = false;
        let start = if let Some(declare) = declare {
            self.i += 1;
            let pattern = self.pattern()?;
            if self.is_name("of") || self.is_word("in") {
                return self.for_of(Some(declare), pattern);
            }
            let value = if self.eat("=") { Some(self.assignment()?) } else { None };
            let mut parts = vec![(pattern, value)];
            if self.eat(",") {
                parts.extend(self.declared(declare)?);
            }
            Some(Statement { at, kind: StatementKind::Declare(declare, parts) })
        } else if self.is(";") {
            None
        } else {
            let e = self.expression()?;
            if self.is_name("of") || self.is_word("in") {
                let pattern = self.to_pattern(e)?;
                return self.for_of(None, pattern);
            }
            Some(Statement { at, kind: StatementKind::Expr(e) })
        };
        self.allow_in = true;
        self.expect(";")?;
        let test = if self.is(";") { None } else { Some(self.expression()?) };
        self.expect(";")?;
        let step = if self.is(")") { None } else { Some(self.expression()?) };
        self.expect(")")?;
        let body = self.looped()?;
        Ok(StatementKind::For(Box::new(For { start, test, step, body, scope: RefCell::default() })))
    }

    fn for_of(&mut self, declare: Option<Declare>, pattern: Pattern) -> Result<StatementKind> {
        self.allow_in = true;
        let keys = self.is_word("in");
        self.i += 1;
        let of = if keys { self.expression()? } else { self.assignment()? };
        self.expect(")")?;
        let body = self.looped()?;
        let scope = RefCell::default();
        Ok(StatementKind::ForOf(Box::new(ForOf { declare, pattern, of, keys, body, scope })))
    }

    fn try_block(&mut self) -> Result<StatementKind> {
        let body = self.block()?;
        let catch = if self.eat_word("catch") {
            let pattern = if self.eat("(") {
                let p = self.pattern()?;
                self.expect(")")?;
                Some(p)
            } else {
                None
            };
            Some(Catch { pattern, body: self.block()?, scope: RefCell::default() })
        } else {
            None
        };
        let finally = if self.eat_word("finally") { Some(self.block()?) } else { None };
        if catch.is_none() && finally.is_none() {
            return self.fail("try { } is followed by catch or finally");
        }
        Ok(StatementKind::Try(Box::new(Try { body, catch, finally })))
    }

    fn switch(&mut self) -> Result<StatementKind> {
        let on = self.condition()?;
        self.expect("{")?;
        let (mut cases, mut body) = (Vec::new(), Block::default());
        let around = self.within.clone();
        self.within.switched = true;
        while !self.eat("}") {
            if self.eat_word("case") {
                cases.push((Some(self.expression()?), body.statements.len()));
                self.expect(":")?;
            } else if self.eat_word("default") {
                if cases.iter().any(|(test, _)| test.is_none()) {
                    return self.fail("a switch has one default");
                }
                cases.push((None, body.statements.len()));
                self.expect(":")?;
            } else if cases.is_empty() || self.kind() == &Kind::End {
                return self.fail(format!("case or default is missing before {}", self.found()));
            } else {
                self.deeper(|p| p.statement_into(&mut body))?;
            }
        }
        self.within = around;
        Ok(StatementKind::Switch(on, cases, body))
    }

    // ----- Patterns

    /// A name, or a list or an object of them, in a declaration.
    fn pattern(&mut self) -> Result<Pattern> {
        let at = self.at();
        if self.eat("[") {
            let (mut items, mut rest) = (Vec::new(), None);
            while !self.eat("]") {
                if self.eat(",") {
                    items.push(None);
                    continue;
                }
                if self.eat("...") {
                    rest = Some(Box::new(self.pattern()?));
                    self.expect("]")?;
                    break;
                }
                items.push(Some(self.part()?));
                if !self.is("]") {
                    self.expect(",")?;
                }
            }
            return Ok(Pattern { at, kind: PatternKind::List(items, rest) });
        }
        if self.eat("{") {
            let (mut members, mut rest) = (Vec::new(), None);
            while !self.eat("}") {
                if self.eat("...") {
                    rest = Some(Box::new(self.pattern()?));
                    self.expect("}")?;
                    break;
                }
                let name_at = self.at();
                let short = matches!(self.kind(), Kind::Name(_));
                let key = self.key()?;
                let part = if self.eat(":") {
                    self.part()?
                } else if let (true, Key::Fixed(name)) = (short, &key) {
                    let pattern = Pattern { at: name_at, kind: PatternKind::Name(Name::new(name)) };
                    (pattern, if self.eat("=") { Some(self.assignment()?) } else { None })
                } else {
                    return self.fail(format!(": is missing before {}", self.found()));
                };
                members.push((key, part));
                if !self.is("}") {
                    self.expect(",")?;
                }
            }
            return Ok(Pattern { at, kind: PatternKind::Object(members, rest) });
        }
        let name = self.name()?;
        Ok(Pattern { at, kind: PatternKind::Name(Name::new(&name)) })
    }

    fn part(&mut self) -> Result<Part> {
        let pattern = self.deeper(Self::pattern)?;
        Ok((pattern, if self.eat("=") { Some(self.assignment()?) } else { None }))
    }

    /// An expression on the left of `=` as what it assigns to.
    fn to_pattern(&self, e: Expr) -> Result<Pattern> {
        let at = e.at;
        let wrong = || ScriptError::new("that cannot be assigned to", at);
        let kind = match e.kind {
            ExprKind::Name(n) => PatternKind::Name(n),
            ExprKind::Get(..) | ExprKind::Index(..) => {
                PatternKind::Place(Box::new(Expr { at, kind: e.kind }))
            }
            ExprKind::List(items) => {
                let (mut parts, mut rest) = (Vec::new(), None);
                let count = items.len();
                for (i, item) in items.into_iter().enumerate() {
                    match item {
                        Item::One(Expr { kind: ExprKind::Constant(Value::Unset), .. }) => parts.push(None),
                        Item::One(e) => parts.push(Some(self.to_part(e)?)),
                        Item::Spread(e) if i + 1 == count => rest = Some(Box::new(self.to_pattern(e)?)),
                        Item::Spread(_) => return Err(wrong()),
                    }
                }
                PatternKind::List(parts, rest)
            }
            ExprKind::Object(members) => {
                let (mut parts, mut rest) = (Vec::new(), None);
                for m in members {
                    match m {
                        Member::Pair(key, e) => parts.push((key, self.to_part(e)?)),
                        Member::Spread(e) => rest = Some(Box::new(self.to_pattern(e)?)),
                    }
                }
                PatternKind::Object(parts, rest)
            }
            _ => return Err(wrong()),
        };
        Ok(Pattern { at, kind })
    }

    fn to_part(&self, e: Expr) -> Result<Part> {
        match e.kind {
            ExprKind::Assign(pattern, value) => Ok((*pattern, Some(*value))),
            kind => Ok((self.to_pattern(Expr { at: e.at, kind })?, None)),
        }
    }

    // ----- Expressions

    fn expression(&mut self) -> Result<Expr> {
        let first = self.assignment()?;
        if !self.is(",") {
            return Ok(first);
        }
        let at = first.at;
        let mut all = vec![first];
        while self.eat(",") {
            all.push(self.assignment()?);
        }
        Ok(expr(at, ExprKind::Sequence(all)))
    }

    fn assignment(&mut self) -> Result<Expr> {
        self.deeper(|p| {
            if let Some(f) = p.arrow()? {
                return Ok(f);
            }
            let left = p.choice()?;
            let at = p.at();
            if p.eat("=") {
                // `{a = 1} = b` was read as an object with a = 1 in it.
                let pattern = Box::new(p.to_pattern(left)?);
                let mut value = p.assignment()?;
                if let PatternKind::Name(n) = &pattern.kind {
                    name_function(&mut value, &n.name);
                }
                return Ok(expr(at, ExprKind::Assign(pattern, Box::new(value))));
            }
            let Kind::Sign(sign) = p.kind() else { return Ok(left) };
            let by = match *sign {
                "+=" => UpdateBy::Binary(Binary::Add),
                "-=" => UpdateBy::Binary(Binary::Sub),
                "*=" => UpdateBy::Binary(Binary::Mul),
                "/=" => UpdateBy::Binary(Binary::Div),
                "%=" => UpdateBy::Binary(Binary::Rem),
                "**=" => UpdateBy::Binary(Binary::Pow),
                "<<=" => UpdateBy::Binary(Binary::Shl),
                ">>=" => UpdateBy::Binary(Binary::Shr),
                ">>>=" => UpdateBy::Binary(Binary::UShr),
                "&=" => UpdateBy::Binary(Binary::BitAnd),
                "|=" => UpdateBy::Binary(Binary::BitOr),
                "^=" => UpdateBy::Binary(Binary::BitXor),
                "&&=" => UpdateBy::Logical(Logical::And),
                "||=" => UpdateBy::Logical(Logical::Or),
                "??=" => UpdateBy::Logical(Logical::Nullish),
                _ => return Ok(left),
            };
            p.i += 1;
            p.assignable(&left)?;
            let value = p.assignment()?;
            Ok(expr(at, ExprKind::Update(Box::new(left), by, Box::new(value))))
        })
    }

    fn assignable(&self, e: &Expr) -> Result<()> {
        match e.kind {
            ExprKind::Name(_) | ExprKind::Get(..) | ExprKind::Index(..) => Ok(()),
            _ => Err(ScriptError::new("that cannot be assigned to", e.at)),
        }
    }

    /// An arrow function, where one starts here.
    fn arrow(&mut self) -> Result<Option<Expr>> {
        let at = self.at();
        let (params, rest) = match self.kind().clone() {
            Kind::Name(n) if self.ahead(1) == &Kind::Sign("=>") => {
                self.i += 1;
                (vec![(Pattern { at, kind: PatternKind::Name(Name::new(&n)) }, None)], None)
            }
            Kind::Sign("(") if self.arrow_after_brackets() => self.params()?,
            _ => return Ok(None),
        };
        self.expect("=>")?;
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let body = if self.is("{") {
            let around = std::mem::take(&mut self.within);
            let body = self.block()?;
            self.within = around;
            body
        } else {
            self.allow_in = allow_in;
            let at = self.at();
            let value = self.assignment()?;
            Block {
                statements: vec![Statement { at, kind: StatementKind::Return(Some(value)) }],
                ..Block::default()
            }
        };
        self.allow_in = allow_in;
        let f = function("", at, params, rest, body, true);
        Ok(Some(expr(at, ExprKind::Function(Rc::new(f)))))
    }

    /// Whether the brackets that open here close before `=>`.
    fn arrow_after_brackets(&self) -> bool {
        let end = self.closing.get(self.i).copied().flatten();
        end.is_some_and(|end| self.ahead(end - self.i + 1) == &Kind::Sign("=>"))
    }

    fn params(&mut self) -> Result<(Vec<Part>, Option<Pattern>)> {
        self.expect("(")?;
        let (mut params, mut rest) = (Vec::new(), None);
        while !self.eat(")") {
            if self.eat("...") {
                rest = Some(self.pattern()?);
                self.expect(")")?;
                break;
            }
            params.push(self.part()?);
            if !self.is(")") {
                self.expect(",")?;
            }
        }
        Ok((params, rest))
    }

    /// A function from its parameters on.
    fn function_rest(&mut self, name: &str, at: u32) -> Result<Function> {
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let (params, rest) = self.params()?;
        let around = std::mem::take(&mut self.within);
        let body = self.block()?;
        self.within = around;
        self.allow_in = allow_in;
        Ok(function(name, at, params, rest, body, false))
    }

    fn choice(&mut self) -> Result<Expr> {
        let test = self.binary(0)?;
        let at = self.at();
        if !self.eat("?") {
            return Ok(test);
        }
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let yes = self.assignment()?;
        self.allow_in = allow_in;
        self.expect(":")?;
        let no = self.assignment()?;
        Ok(expr(at, ExprKind::Choice(Box::new(test), Box::new(yes), Box::new(no))))
    }

    /// Operators of at least a strength, the stronger ones inside.
    fn binary(&mut self, weakest: u8) -> Result<Expr> {
        let start = self.i;
        let signed = matches!(
            self.kind(),
            Kind::Sign("-" | "+" | "!" | "~") | Kind::Word("typeof" | "void" | "delete")
        );
        let mut left = self.unary()?;
        let mut first = true;
        for length in 0.. {
            if length > LONGEST {
                return self.fail("this goes on too long; put a part of it in a variable");
            }
            let at = self.at();
            let (strength, op) = match self.kind() {
                Kind::Sign(sign) => match *sign {
                    "??" => (1, Err(Logical::Nullish)),
                    "||" => (2, Err(Logical::Or)),
                    "&&" => (3, Err(Logical::And)),
                    "|" => (4, Ok(Binary::BitOr)),
                    "^" => (5, Ok(Binary::BitXor)),
                    "&" => (6, Ok(Binary::BitAnd)),
                    "===" => (7, Ok(Binary::Same)),
                    "!==" => (7, Ok(Binary::NotSame)),
                    "==" => (7, Ok(Binary::Equal)),
                    "!=" => (7, Ok(Binary::NotEqual)),
                    "<" => (8, Ok(Binary::Less)),
                    ">" => (8, Ok(Binary::Greater)),
                    "<=" => (8, Ok(Binary::LessEq)),
                    ">=" => (8, Ok(Binary::GreaterEq)),
                    "<<" => (9, Ok(Binary::Shl)),
                    ">>" => (9, Ok(Binary::Shr)),
                    ">>>" => (9, Ok(Binary::UShr)),
                    "+" => (10, Ok(Binary::Add)),
                    "-" => (10, Ok(Binary::Sub)),
                    "*" => (11, Ok(Binary::Mul)),
                    "/" => (11, Ok(Binary::Div)),
                    "%" => (11, Ok(Binary::Rem)),
                    "**" => (12, Ok(Binary::Pow)),
                    _ => return Ok(left),
                },
                Kind::Word("in") if self.allow_in => (8, Ok(Binary::In)),
                Kind::Word("instanceof") => {
                    return self
                        .fail("instanceof is not part of Cubit's scripts; use Array.isArray or typeof");
                }
                _ => return Ok(left),
            };
            if strength < weakest {
                return Ok(left);
            }
            if strength == 12 && signed && first {
                return self.fail("-a ** b can be read two ways; put brackets around one of them");
            }
            first = false;
            let left_bare = self.brackets != (start, self.i);
            self.i += 1;
            let right_start = self.i;
            // ** goes from the right, all others from the left.
            let right = self.deeper(|p| p.binary(if strength == 12 { 12 } else { strength + 1 }))?;
            if let Err(op) = op {
                // `a ?? b || c` has no meaning of its own in the language.
                let right_bare = self.brackets != (right_start, self.i);
                let other = |e: &Expr, bare: bool| {
                    let nullish = |op: Logical| matches!(op, Logical::Nullish);
                    bare && matches!(e.kind, ExprKind::Logical(of, ..) if nullish(of) != nullish(op))
                };
                if other(&left, left_bare) || other(&right, right_bare) {
                    let why = "?? beside || or && can be read two ways; put brackets around one of them";
                    return Err(ScriptError::new(why, at));
                }
            }
            let (a, b) = (Box::new(left), Box::new(right));
            left = match op {
                Ok(op) => expr(at, ExprKind::Binary(op, a, b)),
                Err(op) => expr(at, ExprKind::Logical(op, a, b)),
            };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr> {
        let at = self.at();
        let op = match self.kind() {
            Kind::Sign("-") => Unary::Minus,
            Kind::Sign("+") => Unary::Plus,
            Kind::Sign("!") => Unary::Not,
            Kind::Sign("~") => Unary::BitNot,
            Kind::Word("typeof") => Unary::TypeOf,
            Kind::Word("void") => Unary::Void,
            Kind::Word("delete") => {
                self.i += 1;
                let e = self.deeper(Self::unary)?;
                if !matches!(e.kind, ExprKind::Get(..) | ExprKind::Index(..)) {
                    return Err(ScriptError::new("delete takes a member of an object out", at));
                }
                return Ok(expr(at, ExprKind::Delete(Box::new(e))));
            }
            Kind::Sign("++" | "--") => {
                let by = if self.is("++") { 1.0 } else { -1.0 };
                self.i += 1;
                let e = self.deeper(Self::unary)?;
                self.assignable(&e)?;
                return Ok(expr(at, ExprKind::Step(Box::new(e), by, false)));
            }
            _ => return self.postfix(),
        };
        self.i += 1;
        let e = self.deeper(Self::unary)?;
        // A number with its sign is a number.
        if let (Unary::Minus, ExprKind::Constant(Value::Number(n))) = (op, &e.kind) {
            return Ok(expr(at, ExprKind::Constant(Value::Number(-n))));
        }
        Ok(expr(at, ExprKind::Unary(op, Box::new(e))))
    }

    fn postfix(&mut self) -> Result<Expr> {
        let e = self.chain()?;
        let at = self.at();
        if (self.is("++") || self.is("--")) && !self.token().newline {
            let by = if self.is("++") { 1.0 } else { -1.0 };
            self.assignable(&e)?;
            self.i += 1;
            return Ok(expr(at, ExprKind::Step(Box::new(e), by, true)));
        }
        Ok(e)
    }

    /// Members, places and calls after a value.
    fn chain(&mut self) -> Result<Expr> {
        let mut e = self.primary()?;
        let mut maybe = false;
        for length in 0.. {
            if length > LONGEST {
                return self.fail("this goes on too long; put a part of it in a variable");
            }
            let at = self.at();
            let Kind::Sign(sign) = self.kind().clone() else {
                if matches!(self.kind(), Kind::Template(..)) {
                    return self.fail("a template cannot be called with a function's name before it");
                }
                break;
            };
            match sign {
                "." => {
                    self.i += 1;
                    e = self.member(e, at)?;
                }
                "?." => {
                    self.i += 1;
                    maybe = true;
                    let before = Expr { at, kind: ExprKind::Maybe(Box::new(e)) };
                    e = match self.kind() {
                        Kind::Sign("(") => {
                            Expr { at, kind: ExprKind::Call(Box::new(before), self.arguments()?) }
                        }
                        Kind::Sign("[") => self.index(before, at)?,
                        _ => self.member(before, at)?,
                    };
                }
                "[" => e = self.index(e, at)?,
                "(" => e = Expr { at: e.at, kind: ExprKind::Call(Box::new(e), self.arguments()?) },
                _ => break,
            }
        }
        Ok(if maybe { expr(e.at, ExprKind::Chain(Box::new(e))) } else { e })
    }

    fn member(&mut self, of: Expr, at: u32) -> Result<Expr> {
        let name: Rc<str> = match self.next().kind {
            Kind::Name(n) => n.as_str().into(),
            Kind::Word(w) => w.into(),
            _ => {
                self.i -= 1;
                return self.fail(format!("a member's name is missing before {}", self.found()));
            }
        };
        Ok(expr(at, ExprKind::Get(Box::new(of), name)))
    }

    fn index(&mut self, of: Expr, at: u32) -> Result<Expr> {
        self.expect("[")?;
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let i = self.expression()?;
        self.allow_in = allow_in;
        self.expect("]")?;
        Ok(expr(at, ExprKind::Index(Box::new(of), Box::new(i))))
    }

    fn arguments(&mut self) -> Result<Vec<Item>> {
        self.expect("(")?;
        self.items(")")
    }

    /// The items up to a closing sign.
    fn items(&mut self, close: &str) -> Result<Vec<Item>> {
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let mut items = Vec::new();
        while !self.eat(close) {
            if close == "]" && self.is(",") {
                // A place left out: nothing, and in an assignment a place passed over.
                let at = self.next().at;
                items.push(Item::One(expr(at, ExprKind::Constant(Value::Unset))));
                continue;
            }
            items.push(if self.eat("...") {
                Item::Spread(self.assignment()?)
            } else {
                Item::One(self.assignment()?)
            });
            if !self.is(close) {
                self.expect(",")?;
            }
        }
        self.allow_in = allow_in;
        Ok(items)
    }

    fn key(&mut self) -> Result<Key> {
        Ok(match self.next().kind {
            Kind::Name(n) => Key::Fixed(n.as_str().into()),
            Kind::Word(w) => Key::Fixed(w.into()),
            Kind::Text(t) => Key::Fixed(t.as_str().into()),
            Kind::Number(n) => Key::Fixed(number_text(n).as_str().into()),
            Kind::Sign("[") => {
                let e = self.assignment()?;
                self.expect("]")?;
                Key::Computed(e)
            }
            _ => {
                self.i -= 1;
                return self.fail(format!("a member's name is missing before {}", self.found()));
            }
        })
    }

    fn object(&mut self) -> Result<Vec<Member>> {
        self.expect("{")?;
        let allow_in = std::mem::replace(&mut self.allow_in, true);
        let mut members = Vec::new();
        while !self.eat("}") {
            let at = self.at();
            if self.eat("...") {
                members.push(Member::Spread(self.assignment()?));
            } else {
                let short = matches!(self.kind(), Kind::Name(_));
                if matches!(self.kind(), Kind::Name(n) if n == "get" || n == "set")
                    && matches!(self.ahead(1), Kind::Name(_) | Kind::Text(_))
                {
                    return self.fail("get and set members are not part of Cubit's scripts");
                }
                let key = self.key()?;
                if self.is("(") {
                    let name = if let Key::Fixed(n) = &key { n.to_string() } else { String::new() };
                    let f = self.function_rest(&name, at)?;
                    members.push(Member::Pair(key, expr(at, ExprKind::Function(Rc::new(f)))));
                } else if self.eat(":") {
                    let mut value = self.assignment()?;
                    if let Key::Fixed(n) = &key {
                        name_function(&mut value, n);
                    }
                    members.push(Member::Pair(key, value));
                } else if let (true, Key::Fixed(name)) = (short, &key) {
                    let name = name.clone();
                    let own = expr(at, ExprKind::Name(Name::new(&name)));
                    // `{a = 1}`, which is only a pattern: taken apart in to_pattern.
                    let value = if self.eat("=") {
                        let pattern = Pattern { at, kind: PatternKind::Name(Name::new(&name)) };
                        expr(at, ExprKind::Assign(Box::new(pattern), Box::new(self.assignment()?)))
                    } else {
                        own
                    };
                    members.push(Member::Pair(key, value));
                } else {
                    return self.fail(format!(": is missing before {}", self.found()));
                }
            }
            if !self.is("}") {
                self.expect(",")?;
            }
        }
        self.allow_in = allow_in;
        Ok(members)
    }

    fn primary(&mut self) -> Result<Expr> {
        let at = self.at();
        let constant = |v: Value| Ok(expr(at, ExprKind::Constant(v)));
        match self.kind().clone() {
            Kind::Number(n) => {
                self.i += 1;
                constant(Value::Number(n))
            }
            Kind::Text(t) => {
                self.i += 1;
                constant(fixed_text(&t))
            }
            Kind::Template(texts, parts) => {
                self.i += 1;
                let mut each = Vec::new();
                for tokens in &parts {
                    let mut p = Parser {
                        tokens,
                        closing: closing(tokens),
                        i: 0,
                        depth: self.depth,
                        allow_in: true,
                        brackets: (0, 0),
                        within: Within::default(),
                    };
                    each.push(p.expression()?);
                    if p.kind() != &Kind::End {
                        return p.fail(format!("{} does not go on from here", p.found()));
                    }
                }
                let texts = texts.iter().map(|t| t.as_str().into()).collect();
                Ok(expr(at, ExprKind::Template(texts, each)))
            }
            Kind::Name(n) => {
                self.i += 1;
                match n.as_str() {
                    "undefined" => constant(Value::Undefined),
                    "NaN" => constant(Value::Number(f64::NAN)),
                    "Infinity" => constant(Value::Number(f64::INFINITY)),
                    _ => Ok(expr(at, ExprKind::Name(Name::new(&n)))),
                }
            }
            Kind::Sign("(") => {
                let start = self.i;
                self.i += 1;
                let allow_in = std::mem::replace(&mut self.allow_in, true);
                let e = self.expression()?;
                self.allow_in = allow_in;
                self.expect(")")?;
                self.brackets = (start, self.i);
                Ok(e)
            }
            Kind::Sign("[") => {
                self.i += 1;
                Ok(expr(at, ExprKind::List(self.items("]")?)))
            }
            Kind::Sign("{") => Ok(expr(at, ExprKind::Object(self.object()?))),
            Kind::Sign("/" | "/=") => self.fail(
                "regular expressions are not part of Cubit's scripts; use includes, startsWith or split",
            ),
            Kind::Word(word) => {
                self.i += 1;
                match word {
                    "true" => constant(Value::Bool(true)),
                    "false" => constant(Value::Bool(false)),
                    "null" => constant(Value::Null),
                    "this" => Ok(expr(at, ExprKind::This)),
                    "function" => {
                        if self.is("*") {
                            return self.fail("generators (function*) are not part of Cubit's scripts");
                        }
                        let name = if self.is("(") { String::new() } else { self.name()? };
                        let mut f = self.function_rest(&name, at)?;
                        f.own_name = Some(Name::new(&name)).filter(|n| !n.name.is_empty());
                        Ok(expr(at, ExprKind::Function(Rc::new(f))))
                    }
                    "new" => {
                        let name = self.name()?;
                        let arguments = if self.is("(") { self.arguments()? } else { Vec::new() };
                        Ok(expr(at, ExprKind::New(name.as_str().into(), arguments)))
                    }
                    "class" => {
                        self.i -= 1;
                        self.fail("classes are not part of Cubit's scripts; use functions and objects")
                    }
                    "async" | "await" => {
                        self.i -= 1;
                        self.fail(format!(
                            "{word} is not needed: everything a script asks for is answered at once"
                        ))
                    }
                    _ => {
                        self.i -= 1;
                        self.fail(format!("a value is missing before {word}"))
                    }
                }
            }
            Kind::Sign(_) | Kind::End => self.fail(format!("a value is missing before {}", self.found())),
        }
    }
}

/// A function without a name of its own takes that of what it is given to.
fn name_function(value: &mut Expr, name: &Rc<str>) {
    if let ExprKind::Function(f) = &mut value.kind
        && let Some(f) = Rc::get_mut(f)
        && f.name.is_empty()
    {
        f.name = name.clone();
    }
}
