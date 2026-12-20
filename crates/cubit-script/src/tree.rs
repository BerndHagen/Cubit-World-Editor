//! A script as a tree, as [`crate::parse`] reads it and [`crate::resolve`]
//! completes it: where each variable is kept is worked out before it runs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::value::Value;

/// An expression and where it stands.
#[derive(Debug)]
pub(crate) struct Expr {
    pub at: u32,
    pub kind: ExprKind,
}

#[derive(Debug)]
pub(crate) enum ExprKind {
    Constant(Value),
    Template(Vec<Rc<str>>, Vec<Expr>),
    Name(Name),
    This,
    List(Vec<Item>),
    Object(Vec<Member>),
    Function(Rc<Function>),
    Unary(Unary, Box<Expr>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    /// `&&`, `||` and `??`: the right side only where it is asked for.
    Logical(Logical, Box<Expr>, Box<Expr>),
    Choice(Box<Expr>, Box<Expr>, Box<Expr>),
    Assign(Box<Pattern>, Box<Expr>),
    /// `x += y` and its like.
    Update(Box<Expr>, UpdateBy, Box<Expr>),
    /// `++x`, `x++` and down: the step, and whether the value before is the result.
    Step(Box<Expr>, f64, bool),
    Get(Box<Expr>, Rc<str>),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Item>),
    New(Rc<str>, Vec<Item>),
    Delete(Box<Expr>),
    /// `?.`: the whole chain is undefined where the part before it is nothing.
    Chain(Box<Expr>),
    /// What stands before a `?.`.
    Maybe(Box<Expr>),
    Sequence(Vec<Expr>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum UpdateBy {
    Binary(Binary),
    Logical(Logical),
}

/// An item of a list, or of a call's arguments.
#[derive(Debug)]
pub(crate) enum Item {
    One(Expr),
    Spread(Expr),
}

#[derive(Debug)]
pub(crate) enum Member {
    Pair(Key, Expr),
    Spread(Expr),
}

#[derive(Debug)]
pub(crate) enum Key {
    Fixed(Rc<str>),
    Computed(Expr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unary {
    Minus,
    Plus,
    Not,
    BitNot,
    TypeOf,
    Void,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    UShr,
    Less,
    Greater,
    LessEq,
    GreaterEq,
    Same,
    NotSame,
    Equal,
    NotEqual,
    In,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Logical {
    And,
    Or,
    Nullish,
}

/// Where a variable is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Not worked out yet.
    Unknown,
    /// A slot of the function's frame.
    Slot(u32),
    /// One of the cells the function took along when it was made.
    Captured(u32),
    /// One of the names every script has.
    Global(u32),
    /// A name nothing has: only `typeof` may ask for it.
    Nowhere,
}

/// A variable's use.
#[derive(Debug)]
pub(crate) struct Name {
    pub name: Rc<str>,
    pub place: Cell<Place>,
}

impl Name {
    pub fn new(name: &str) -> Self {
        Self { name: name.into(), place: Cell::new(Place::Unknown) }
    }
}

/// What a value is taken apart into.
#[derive(Debug)]
pub(crate) struct Pattern {
    pub at: u32,
    pub kind: PatternKind,
}

/// A part of a pattern, with what it is where the value has nothing there.
pub(crate) type Part = (Pattern, Option<Expr>);

#[derive(Debug)]
pub(crate) enum PatternKind {
    Name(Name),
    /// A place of a list or an object, in an assignment.
    Place(Box<Expr>),
    List(Vec<Option<Part>>, Option<Box<Pattern>>),
    Object(Vec<(Key, Part)>, Option<Box<Pattern>>),
}

/// The variables a block has, each with its slot and whether a function
/// made in it takes it along, so that it is kept in a cell.
pub(crate) type Scope = RefCell<Vec<(u32, Rc<Cell<bool>>)>>;

#[derive(Debug)]
pub(crate) struct Function {
    pub name: Rc<str>,
    pub at: u32,
    pub params: Vec<Part>,
    pub rest: Option<Pattern>,
    pub body: Block,
    /// An arrow function, whose `this` is that around it.
    pub arrow: bool,
    /// A function's expression with a name, by which it can call itself.
    pub own_name: Option<Name>,
    /// Its parameters and `var`s.
    pub scope: Scope,
    /// How many slots its frame has.
    pub slots: Cell<u32>,
    /// The cells it takes along, each from the frame it is made in.
    pub captures: RefCell<Vec<Place>>,
}

#[derive(Debug, Default)]
pub(crate) struct Block {
    pub statements: Vec<Statement>,
    /// Functions declared in it, there from its start.
    pub functions: Vec<(Name, Rc<Function>)>,
    pub scope: Scope,
}

#[derive(Debug)]
pub(crate) struct Statement {
    pub at: u32,
    pub kind: StatementKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Declare {
    Let,
    Const,
    Var,
}

/// A `for (;;)`: its declaration in a scope of its own.
#[derive(Debug)]
pub(crate) struct For {
    pub start: Option<Statement>,
    pub test: Option<Expr>,
    pub step: Option<Expr>,
    pub body: Statement,
    pub scope: Scope,
}

/// A `for (... of ...)`, or over the keys with `in`.
#[derive(Debug)]
pub(crate) struct ForOf {
    pub declare: Option<Declare>,
    pub pattern: Pattern,
    pub of: Expr,
    pub keys: bool,
    pub body: Statement,
    pub scope: Scope,
}

#[derive(Debug)]
pub(crate) struct Catch {
    pub pattern: Option<Pattern>,
    pub body: Block,
    pub scope: Scope,
}

#[derive(Debug)]
pub(crate) struct Try {
    pub body: Block,
    pub catch: Option<Catch>,
    pub finally: Option<Block>,
}

#[derive(Debug)]
pub(crate) enum StatementKind {
    Expr(Expr),
    Declare(Declare, Vec<Part>),
    If(Expr, Box<Statement>, Option<Box<Statement>>),
    For(Box<For>),
    ForOf(Box<ForOf>),
    While(Expr, Box<Statement>),
    DoWhile(Box<Statement>, Expr),
    Block(Block),
    Return(Option<Expr>),
    Break(Option<Rc<str>>),
    Continue(Option<Rc<str>>),
    Throw(Expr),
    Try(Box<Try>),
    /// Each case's test, none for `default`, and the statement it starts at.
    Switch(Expr, Vec<(Option<Expr>, usize)>, Block),
    Label(Rc<str>, Box<Statement>),
    Empty,
}
