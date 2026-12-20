//! Works out where each variable of a script is kept, before it runs.
//!
//! A variable has a slot in the frame of the function it is declared in. One
//! that a function made inside takes along is kept in a cell there, and the
//! inner function's frame names the cell. A name nothing declares is an
//! error at once, not only when the script comes to it.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::ScriptError;
use crate::tree::{
    Block, Declare, Expr, ExprKind, Function, Item, Key, Member, Name, Part, Pattern, PatternKind, Place,
    Scope, Statement, StatementKind, Unary,
};

type Result<T> = std::result::Result<T, ScriptError>;

#[derive(Clone)]
struct Variable {
    slot: u32,
    captured: Rc<Cell<bool>>,
    constant: bool,
}

#[derive(Default)]
struct Level {
    scopes: Vec<HashMap<Rc<str>, Variable>>,
    slots: u32,
    captures: Vec<Place>,
    captured: HashMap<Rc<str>, (u32, bool)>,
}

struct Resolver<'a> {
    levels: Vec<Level>,
    global: &'a dyn Fn(&str) -> Option<u32>,
}

/// Completes a script's tree; `global` gives the number of a name every script has.
pub(crate) fn resolve(script: &Function, global: &dyn Fn(&str) -> Option<u32>) -> Result<()> {
    Resolver { levels: Vec::new(), global }.function(script)
}

impl Resolver<'_> {
    fn level(&mut self) -> &mut Level {
        self.levels.last_mut().expect("a function is being read")
    }

    /// Declares a name in the innermost block; its slot goes to the block's `scope`.
    fn declare(&mut self, name: &Rc<str>, at: u32, constant: bool, again: bool, scope: &Scope) -> Result<()> {
        let level = self.level();
        let slot = level.slots;
        let names = level.scopes.last_mut().expect("a block is being read");
        if names.contains_key(name) {
            return if again {
                Ok(())
            } else {
                Err(ScriptError::new(format!("{name} is declared twice"), at))
            };
        }
        let captured = Rc::new(Cell::new(false));
        names.insert(name.clone(), Variable { slot, captured: captured.clone(), constant });
        level.slots += 1;
        scope.borrow_mut().push((slot, captured));
        Ok(())
    }

    fn declare_pattern(&mut self, p: &Pattern, constant: bool, again: bool, scope: &Scope) -> Result<()> {
        match &p.kind {
            PatternKind::Name(n) => self.declare(&n.name, p.at, constant, again, scope),
            PatternKind::Place(_) => Ok(()),
            PatternKind::List(parts, rest) => {
                for (p, _) in parts.iter().flatten() {
                    self.declare_pattern(p, constant, again, scope)?;
                }
                rest.iter().try_for_each(|p| self.declare_pattern(p, constant, again, scope))
            }
            PatternKind::Object(parts, rest) => {
                for (_, (p, _)) in parts {
                    self.declare_pattern(p, constant, again, scope)?;
                }
                rest.iter().try_for_each(|p| self.declare_pattern(p, constant, again, scope))
            }
        }
    }

    /// The place of a name in the function at `level`, its cells taken along from those around it.
    fn find(&mut self, level: usize, name: &Rc<str>) -> Option<(Place, bool)> {
        let own = self.levels[level].scopes.iter().rev().find_map(|s| s.get(name)).cloned();
        if let Some(v) = own {
            if level + 1 < self.levels.len() {
                v.captured.set(true);
            }
            return Some((Place::Slot(v.slot), v.constant));
        }
        if let Some(&(i, constant)) = self.levels[level].captured.get(name) {
            return Some((Place::Captured(i), constant));
        }
        let (place, constant) = self.find(level.checked_sub(1)?, name)?;
        let here = &mut self.levels[level];
        let i = u32::try_from(here.captures.len()).unwrap_or(u32::MAX);
        here.captures.push(place);
        here.captured.insert(name.clone(), (i, constant));
        Some((Place::Captured(i), constant))
    }

    fn name(&mut self, n: &Name, at: u32, assigned: bool) -> Result<()> {
        let found = self.find(self.levels.len() - 1, &n.name);
        let place = match found {
            Some((_, true)) if assigned => {
                return Err(ScriptError::new(format!("{} is a const: it keeps its value", n.name), at));
            }
            Some((place, _)) => place,
            None => match (self.global)(&n.name) {
                Some(_) if assigned => {
                    return Err(ScriptError::new(format!("{} belongs to the language", n.name), at));
                }
                Some(i) => Place::Global(i),
                None => return Err(ScriptError::new(format!("nothing is called {} here", n.name), at)),
            },
        };
        n.place.set(place);
        Ok(())
    }

    fn function(&mut self, f: &Function) -> Result<()> {
        self.levels.push(Level { scopes: vec![HashMap::new()], ..Level::default() });
        for (p, _) in &f.params {
            self.declare_pattern(p, false, false, &f.scope)?;
        }
        if let Some(p) = &f.rest {
            self.declare_pattern(p, false, false, &f.scope)?;
        }
        self.vars(&f.body.statements, &f.scope)?;
        if let Some(n) = &f.own_name {
            // A parameter of the name goes before it.
            self.declare(&n.name, f.at, false, true, &f.scope)?;
            self.name(n, f.at, false)?;
        }
        for part in &f.params {
            self.part(part)?;
        }
        if let Some(p) = &f.rest {
            self.pattern(p, false)?;
        }
        self.block(&f.body)?;
        let level = self.levels.pop().expect("pushed above");
        f.slots.set(level.slots);
        *f.captures.borrow_mut() = level.captures;
        Ok(())
    }

    /// Declares the `var`s of a function, wherever in it they stand.
    fn vars(&mut self, statements: &[Statement], scope: &Scope) -> Result<()> {
        statements.iter().try_for_each(|s| self.vars_in(s, scope))
    }

    fn vars_in(&mut self, s: &Statement, scope: &Scope) -> Result<()> {
        match &s.kind {
            StatementKind::Declare(Declare::Var, parts) => {
                parts.iter().try_for_each(|(p, _)| self.declare_pattern(p, false, true, scope))
            }
            StatementKind::If(_, a, b) => {
                self.vars_in(a, scope)?;
                b.iter().try_for_each(|b| self.vars_in(b, scope))
            }
            StatementKind::For(f) => {
                f.start.iter().try_for_each(|s| self.vars_in(s, scope))?;
                self.vars_in(&f.body, scope)
            }
            StatementKind::ForOf(f) => {
                if f.declare == Some(Declare::Var) {
                    self.declare_pattern(&f.pattern, false, true, scope)?;
                }
                self.vars_in(&f.body, scope)
            }
            StatementKind::While(_, b) | StatementKind::DoWhile(b, _) | StatementKind::Label(_, b) => {
                self.vars_in(b, scope)
            }
            StatementKind::Block(b) | StatementKind::Switch(_, _, b) => self.vars(&b.statements, scope),
            StatementKind::Try(t) => {
                self.vars(&t.body.statements, scope)?;
                if let Some(c) = &t.catch {
                    self.vars(&c.body.statements, scope)?;
                }
                t.finally.iter().try_for_each(|b| self.vars(&b.statements, scope))
            }
            _ => Ok(()),
        }
    }

    fn block(&mut self, b: &Block) -> Result<()> {
        self.level().scopes.push(HashMap::new());
        for (n, f) in &b.functions {
            self.declare(&n.name, f.at, false, true, &b.scope)?;
        }
        for s in &b.statements {
            if let StatementKind::Declare(d @ (Declare::Let | Declare::Const), parts) = &s.kind {
                for (p, _) in parts {
                    self.declare_pattern(p, *d == Declare::Const, false, &b.scope)?;
                }
            }
        }
        for (n, f) in &b.functions {
            self.name(n, f.at, false)?;
            self.function(f)?;
        }
        b.statements.iter().try_for_each(|s| self.statement(s))?;
        self.level().scopes.pop();
        Ok(())
    }

    /// A declaration in a scope of its own, such as a loop's.
    fn scoped(&mut self, f: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        self.level().scopes.push(HashMap::new());
        f(self)?;
        self.level().scopes.pop();
        Ok(())
    }

    fn statement(&mut self, s: &Statement) -> Result<()> {
        match &s.kind {
            StatementKind::Expr(e) | StatementKind::Throw(e) => self.expr(e),
            StatementKind::Declare(_, parts) => parts.iter().try_for_each(|p| self.part(p)),
            StatementKind::If(test, a, b) => {
                self.expr(test)?;
                self.statement(a)?;
                b.iter().try_for_each(|b| self.statement(b))
            }
            StatementKind::For(f) => self.scoped(|r| {
                if let Some(Statement { kind: StatementKind::Declare(d, parts), .. }) = &f.start
                    && *d != Declare::Var
                {
                    for (p, _) in parts {
                        r.declare_pattern(p, *d == Declare::Const, false, &f.scope)?;
                    }
                }
                f.start.iter().try_for_each(|s| r.statement(s))?;
                f.test.iter().try_for_each(|e| r.expr(e))?;
                f.step.iter().try_for_each(|e| r.expr(e))?;
                r.statement(&f.body)
            }),
            StatementKind::ForOf(f) => {
                self.expr(&f.of)?;
                self.scoped(|r| {
                    if let Some(d) = f.declare.filter(|d| *d != Declare::Var) {
                        r.declare_pattern(&f.pattern, d == Declare::Const, false, &f.scope)?;
                    }
                    r.pattern(&f.pattern, f.declare.is_none())?;
                    r.statement(&f.body)
                })
            }
            StatementKind::While(test, b) | StatementKind::DoWhile(b, test) => {
                self.expr(test)?;
                self.statement(b)
            }
            StatementKind::Block(b) => self.block(b),
            StatementKind::Return(e) => e.iter().try_for_each(|e| self.expr(e)),
            StatementKind::Try(t) => {
                self.block(&t.body)?;
                if let Some(c) = &t.catch {
                    self.scoped(|r| {
                        if let Some(p) = &c.pattern {
                            r.declare_pattern(p, false, false, &c.scope)?;
                            r.pattern(p, false)?;
                        }
                        r.block(&c.body)
                    })?;
                }
                t.finally.iter().try_for_each(|b| self.block(b))
            }
            StatementKind::Switch(on, cases, b) => {
                self.expr(on)?;
                cases.iter().filter_map(|(test, _)| test.as_ref()).try_for_each(|e| self.expr(e))?;
                self.block(b)
            }
            StatementKind::Label(_, b) => self.statement(b),
            StatementKind::Break(_) | StatementKind::Continue(_) | StatementKind::Empty => Ok(()),
        }
    }

    /// A pattern with what stands for nothing; in a declaration its names are not assigned but made.
    fn part(&mut self, (p, value): &Part) -> Result<()> {
        value.iter().try_for_each(|e| self.expr(e))?;
        self.pattern(p, false)
    }

    fn pattern(&mut self, p: &Pattern, assigned: bool) -> Result<()> {
        let mut part = |(p, value): &Part| {
            value.iter().try_for_each(|e| self.expr(e))?;
            self.pattern(p, assigned)
        };
        match &p.kind {
            PatternKind::Name(n) => self.name(n, p.at, assigned),
            PatternKind::Place(e) => self.expr(e),
            PatternKind::List(parts, rest) => {
                parts.iter().flatten().try_for_each(&mut part)?;
                rest.iter().try_for_each(|p| self.pattern(p, assigned))
            }
            PatternKind::Object(parts, rest) => {
                parts.iter().try_for_each(|(_, p)| part(p))?;
                for (key, _) in parts {
                    if let Key::Computed(e) = key {
                        self.expr(e)?;
                    }
                }
                rest.iter().try_for_each(|p| self.pattern(p, assigned))
            }
        }
    }

    fn items(&mut self, items: &[Item]) -> Result<()> {
        items.iter().try_for_each(|i| match i {
            Item::One(e) | Item::Spread(e) => self.expr(e),
        })
    }

    fn expr(&mut self, e: &Expr) -> Result<()> {
        match &e.kind {
            ExprKind::Constant(_) | ExprKind::This => Ok(()),
            ExprKind::Template(_, parts) | ExprKind::Sequence(parts) => {
                parts.iter().try_for_each(|e| self.expr(e))
            }
            ExprKind::Name(n) => self.name(n, e.at, false),
            ExprKind::List(items) | ExprKind::New(_, items) => self.items(items),
            ExprKind::Object(members) => members.iter().try_for_each(|m| match m {
                Member::Pair(key, value) => {
                    if let Key::Computed(e) = key {
                        self.expr(e)?;
                    }
                    self.expr(value)
                }
                Member::Spread(e) => self.expr(e),
            }),
            ExprKind::Function(f) => self.function(f),
            ExprKind::Unary(Unary::TypeOf, inner) => match &inner.kind {
                // The one thing that may be asked of a name nothing has.
                ExprKind::Name(n) => {
                    if self.name(n, inner.at, false).is_err() {
                        n.place.set(Place::Nowhere);
                    }
                    Ok(())
                }
                _ => self.expr(inner),
            },
            ExprKind::Unary(_, e) | ExprKind::Delete(e) | ExprKind::Chain(e) | ExprKind::Maybe(e) => {
                self.expr(e)
            }
            ExprKind::Get(e, _) => self.expr(e),
            ExprKind::Binary(_, a, b) | ExprKind::Logical(_, a, b) | ExprKind::Index(a, b) => {
                self.expr(a)?;
                self.expr(b)
            }
            ExprKind::Choice(a, b, c) => {
                self.expr(a)?;
                self.expr(b)?;
                self.expr(c)
            }
            ExprKind::Assign(p, value) => {
                self.expr(value)?;
                self.pattern(p, true)
            }
            ExprKind::Update(to, _, value) => {
                self.expr(value)?;
                self.assigned(to)
            }
            ExprKind::Step(to, _, _) => self.assigned(to),
            ExprKind::Call(f, items) => {
                self.expr(f)?;
                self.items(items)
            }
        }
    }

    fn assigned(&mut self, e: &Expr) -> Result<()> {
        match &e.kind {
            ExprKind::Name(n) => self.name(n, e.at, true),
            _ => self.expr(e),
        }
    }
}
