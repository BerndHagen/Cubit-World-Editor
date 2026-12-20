//! Runs a script's tree.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::tree::{
    Binary, Block, Declare, Expr, ExprKind, For, ForOf, Function, Item, Key, Logical, Member, Name, Part,
    Pattern, PatternKind, Place, Scope, Statement, StatementKind, Try, Unary, UpdateBy,
};
use crate::value::{
    CellValue, Closure, Heap, ListValue, NativeValue, ObjectValue, Value, as_index, fixed_text, number_text,
    text_number,
};
use crate::{Host, builtin};

/// Host functions are numbered from here on, the language's own below.
pub(crate) const HOST: u32 = 10_000;
/// How deep functions may call one another.
const DEEPEST: usize = 6_000;
/// The host is asked whether to go on each time this many steps were taken.
const TICK: u32 = 1 << 14;

/// Why a script stops where it does not end.
#[derive(Debug)]
pub(crate) enum Thrown {
    /// An error or a value thrown, which `catch` takes.
    Value(Value, u32),
    /// Stopped for good: cancelled, or out of memory.
    Stop(String, u32),
    /// Within a `?.` chain: the part before it is nothing.
    Nothing,
}

pub(crate) type Eval<T = Value> = Result<T, Thrown>;

enum Flow {
    Normal,
    Break(Option<Rc<str>>),
    Continue(Option<Rc<str>>),
    Return(Value),
}

/// A function being run.
struct Frame {
    slots: Vec<Value>,
    captures: Vec<Rc<RefCell<Value>>>,
    this: Value,
}

pub(crate) struct Run<'h> {
    pub heap: Heap,
    pub host: &'h mut dyn Host,
    pub globals: Vec<(&'static str, Value)>,
    /// `Math.random`'s state.
    pub random: u64,
    steps: Cell<u32>,
    depth: usize,
    /// A text was longer than there is memory for.
    too_long: Cell<bool>,
    /// Where on the stack it began.
    bottom: usize,
}

/// What a loop goes through, and where it is.
enum Through {
    List(ListValue, usize),
    Text(Vec<char>, usize),
    Table(crate::value::TableValue, u64),
    Host(u32, u64),
}

impl<'h> Run<'h> {
    pub fn new(heap: Heap, host: &'h mut dyn Host, globals: Vec<(&'static str, Value)>, seed: u64) -> Self {
        Self {
            heap,
            host,
            globals,
            random: seed,
            steps: Cell::new(0),
            depth: 0,
            too_long: Cell::new(false),
            bottom: here(),
        }
    }

    /// Runs the whole script.
    pub fn script(&mut self, script: &Rc<Function>) -> Eval<()> {
        let closure = Rc::new(Closure {
            function: script.clone(),
            captures: RefCell::default(),
            this: RefCell::new(Value::Undefined),
        });
        self.call_closure(&closure, Value::Undefined, &[], 0).map(|_| ())
    }

    // ----- Errors, time and memory

    pub fn error(&self, at: u32, message: impl AsRef<str>) -> Thrown {
        Thrown::Value(self.error_value("Error", message.as_ref()), at)
    }

    pub fn error_value(&self, name: &str, message: &str) -> Value {
        let o = self.heap.object();
        o.0.error.set(true);
        o.set(&"name".into(), self.heap.text(name));
        o.set(&"message".into(), self.heap.text(message));
        Value::Object(o)
    }

    /// Whether so many bytes more are to be had.
    pub fn room(&self, at: u32, bytes: usize) -> Eval<()> {
        if self.heap.meter.fits(bytes) {
            return Ok(());
        }
        let most = self.heap.meter.most() >> 20;
        Err(Thrown::Stop(format!("the script needs more than the {most} MB of memory it may take"), at))
    }

    pub fn step(&mut self, at: u32) -> Eval<()> {
        let steps = self.steps.get() + 1;
        self.steps.set(steps);
        if steps < TICK && !self.too_long.get() {
            return Ok(());
        }
        self.steps.set(0);
        self.room(at, if self.too_long.get() { usize::MAX } else { 0 })?;
        self.host.tick().map_err(|why| Thrown::Stop(why, at))
    }

    /// Counts work over so many things as steps.
    pub fn work(&mut self, things: usize, at: u32) -> Eval<()> {
        self.count(things);
        if self.steps.get() >= TICK { self.step(at) } else { Ok(()) }
    }

    /// The same, where the host is asked with the script's next step.
    fn count(&self, things: usize) {
        // Never full, as each step adds one.
        let more = u32::try_from(things / 32).unwrap_or(u32::MAX);
        self.steps.set(self.steps.get().saturating_add(more).min(u32::MAX / 2));
    }

    // ----- Variables

    fn enter(&self, scope: &Scope, frame: &mut Frame, value: &Value) {
        for (slot, captured) in scope.borrow().iter() {
            frame.slots[*slot as usize] = if captured.get() {
                Value::Cell(CellValue(self.heap.cell(value.clone())))
            } else {
                value.clone()
            };
        }
    }

    fn unset(&self, name: &Name, at: u32) -> Thrown {
        self.error(at, format!("{} is used before it is declared", name.name))
    }

    fn read(&self, name: &Name, frame: &Frame, at: u32) -> Eval {
        let value = match name.place.get() {
            Place::Slot(i) => match &frame.slots[i as usize] {
                Value::Cell(c) => c.0.borrow().clone(),
                v => v.clone(),
            },
            Place::Captured(i) => frame.captures[i as usize].borrow().clone(),
            Place::Global(i) => self.globals[i as usize].1.clone(),
            Place::Unknown | Place::Nowhere => Value::Undefined,
        };
        if matches!(value, Value::Unset) { Err(self.unset(name, at)) } else { Ok(value) }
    }

    fn write(&self, name: &Name, frame: &mut Frame, value: Value, declares: bool, at: u32) -> Eval<()> {
        let put = |slot: &mut Value| {
            let there = declares || !matches!(slot, Value::Unset);
            if there {
                *slot = value;
            }
            there
        };
        let there = match name.place.get() {
            Place::Slot(i) => match &mut frame.slots[i as usize] {
                Value::Cell(c) => put(&mut c.0.borrow_mut()),
                slot => put(slot),
            },
            Place::Captured(i) => put(&mut frame.captures[i as usize].borrow_mut()),
            Place::Global(_) | Place::Unknown | Place::Nowhere => true,
        };
        if there { Ok(()) } else { Err(self.unset(name, at)) }
    }

    /// Gives what a pattern names its part of a value.
    fn assign(&mut self, p: &Pattern, frame: &mut Frame, value: Value, declares: bool) -> Eval<()> {
        match &p.kind {
            PatternKind::Name(n) => self.write(n, frame, value, declares, p.at),
            PatternKind::Place(e) => self.assign_place(e, frame, value),
            PatternKind::List(parts, rest) => {
                // A list is taken as it is; anything else is gone through as far as it is asked for.
                if let (Value::List(l), None) = (&value, rest) {
                    for (i, part) in parts.iter().enumerate() {
                        if let Some(part) = part {
                            self.assign_part(part, frame, l.get(i), declares)?;
                        }
                    }
                    return Ok(());
                }
                let mut through = self.through(&value, p.at)?;
                for part in parts {
                    let next = self.next(&mut through, p.at)?.unwrap_or_default();
                    if let Some(part) = part {
                        self.assign_part(part, frame, next, declares)?;
                    }
                }
                if let Some(rest) = rest {
                    let mut items = Vec::new();
                    while let Some(v) = self.next(&mut through, p.at)? {
                        items.push(v);
                    }
                    let items = self.heap.list(items);
                    self.assign(rest, frame, items, declares)?;
                }
                Ok(())
            }
            PatternKind::Object(parts, rest) => {
                if value.is_nullish() {
                    return Err(self.error(p.at, format!("{} has no members to take", value.kind())));
                }
                let mut taken = Vec::new();
                for (key, part) in parts {
                    let key = self.key(key, frame)?;
                    let v = self.get(&value, &key, p.at)?;
                    self.assign_part(part, frame, v, declares)?;
                    taken.push(key);
                }
                if let Some(rest) = rest {
                    let left = self.heap.object();
                    if let Value::Object(o) = &value {
                        for (k, v) in o.entries().into_iter().filter(|(k, _)| !taken.contains(k)) {
                            left.set(&k, v);
                        }
                    }
                    self.assign(rest, frame, Value::Object(left), declares)?;
                }
                Ok(())
            }
        }
    }

    fn assign_part(&mut self, (p, value): &Part, frame: &mut Frame, v: Value, declares: bool) -> Eval<()> {
        let v = match value {
            Some(e) if matches!(v, Value::Undefined) => self.eval(e, frame)?,
            _ => v,
        };
        self.assign(p, frame, v, declares)
    }

    fn assign_place(&mut self, e: &Expr, frame: &mut Frame, value: Value) -> Eval<()> {
        match &e.kind {
            ExprKind::Name(n) => self.write(n, frame, value, false, e.at),
            ExprKind::Get(of, name) => {
                let of = self.eval(of, frame)?;
                self.put(&of, name, value, e.at)
            }
            ExprKind::Index(of, i) => {
                let (of, i) = (self.eval(of, frame)?, self.eval(i, frame)?);
                self.put_at(&of, &i, value, e.at)
            }
            _ => Ok(()),
        }
    }

    // ----- Statements

    fn block(&mut self, b: &Block, frame: &mut Frame) -> Eval<Flow> {
        self.enter(&b.scope, frame, &Value::Unset);
        self.functions(b, frame)?;
        for s in &b.statements {
            let flow = self.statement(s, frame, None)?;
            if !matches!(flow, Flow::Normal) {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }

    fn functions(&mut self, b: &Block, frame: &mut Frame) -> Eval<()> {
        for (name, f) in &b.functions {
            let f = self.closure(f, frame);
            self.write(name, frame, f, true, 0)?;
        }
        Ok(())
    }

    /// Runs a statement; `label` is the name a loop was given.
    fn statement(&mut self, s: &Statement, frame: &mut Frame, label: Option<&Rc<str>>) -> Eval<Flow> {
        self.step(s.at)?;
        match &s.kind {
            StatementKind::Expr(e) => {
                self.eval(e, frame)?;
            }
            StatementKind::Declare(kind, parts) => {
                for (p, value) in parts {
                    let v = match value {
                        Some(e) => self.eval(e, frame)?,
                        None if *kind == Declare::Var => continue,
                        None => Value::Undefined,
                    };
                    self.assign(p, frame, v, true)?;
                }
            }
            StatementKind::If(test, a, b) => {
                if self.eval(test, frame)?.truthy() {
                    return self.statement(a, frame, None);
                } else if let Some(b) = b {
                    return self.statement(b, frame, None);
                }
            }
            StatementKind::For(f) => return self.for_loop(f, frame, label),
            StatementKind::ForOf(f) => return self.for_of(f, frame, label),
            StatementKind::While(test, body) => {
                while self.eval(test, frame)?.truthy() {
                    match self.pass(body, frame, label)? {
                        None => {}
                        Some(flow) => return Ok(flow),
                    }
                }
            }
            StatementKind::DoWhile(body, test) => loop {
                if let Some(flow) = self.pass(body, frame, label)? {
                    return Ok(flow);
                }
                if !self.eval(test, frame)?.truthy() {
                    break;
                }
            },
            StatementKind::Block(b) => return self.block(b, frame),
            StatementKind::Return(e) => {
                return Ok(Flow::Return(match e {
                    Some(e) => self.eval(e, frame)?,
                    None => Value::Undefined,
                }));
            }
            StatementKind::Break(l) => return Ok(Flow::Break(l.clone())),
            StatementKind::Continue(l) => return Ok(Flow::Continue(l.clone())),
            StatementKind::Throw(e) => return Err(Thrown::Value(self.eval(e, frame)?, s.at)),
            StatementKind::Try(t) => return self.try_block(t, frame),
            StatementKind::Switch(on, cases, body) => {
                let on = self.eval(on, frame)?;
                self.enter(&body.scope, frame, &Value::Unset);
                self.functions(body, frame)?;
                let mut start = None;
                for (test, at) in cases {
                    if let Some(test) = test
                        && self.eval(test, frame)?.same(&on)
                    {
                        start = Some(*at);
                        break;
                    }
                }
                let default = || cases.iter().find(|(test, _)| test.is_none()).map(|(_, at)| *at);
                let Some(start) = start.or_else(default) else { return Ok(Flow::Normal) };
                for s in &body.statements[start..] {
                    match self.statement(s, frame, None)? {
                        Flow::Normal => {}
                        Flow::Break(None) => break,
                        flow => return Ok(flow),
                    }
                }
            }
            StatementKind::Label(l, body) => {
                return Ok(match self.statement(body, frame, Some(l))? {
                    Flow::Break(Some(to)) if to == *l => Flow::Normal,
                    flow => flow,
                });
            }
            StatementKind::Empty => {}
        }
        Ok(Flow::Normal)
    }

    /// One pass of a loop's body; what the loop ends with, where it does.
    fn pass(&mut self, body: &Statement, frame: &mut Frame, label: Option<&Rc<str>>) -> Eval<Option<Flow>> {
        Ok(match self.statement(body, frame, None)? {
            Flow::Normal | Flow::Continue(None) => None,
            Flow::Continue(Some(l)) if label == Some(&l) => None,
            Flow::Break(None) => Some(Flow::Normal),
            flow => Some(flow),
        })
    }

    fn for_loop(&mut self, f: &For, frame: &mut Frame, label: Option<&Rc<str>>) -> Eval<Flow> {
        self.enter(&f.scope, frame, &Value::Unset);
        if let Some(s) = &f.start {
            self.statement(s, frame, None)?;
        }
        loop {
            if let Some(test) = &f.test
                && !self.eval(test, frame)?.truthy()
            {
                return Ok(Flow::Normal);
            }
            if let Some(flow) = self.pass(&f.body, frame, label)? {
                return Ok(flow);
            }
            // Each pass has variables of its own, for functions made in it.
            for (slot, _) in f.scope.borrow().iter().filter(|(_, captured)| captured.get()) {
                let slot = &mut frame.slots[*slot as usize];
                if let Value::Cell(c) = slot {
                    let now = c.0.borrow().clone();
                    *slot = Value::Cell(CellValue(self.heap.cell(now)));
                }
            }
            if let Some(step) = &f.step {
                self.eval(step, frame)?;
            }
        }
    }

    fn for_of(&mut self, f: &ForOf, frame: &mut Frame, label: Option<&Rc<str>>) -> Eval<Flow> {
        let of = self.eval(&f.of, frame)?;
        let at = f.of.at;
        let mut through = if f.keys {
            let keys = builtin::keys(&of).into_iter().map(|k| self.heap.text(&*k)).collect();
            let Value::List(keys) = self.heap.list(keys) else { return Ok(Flow::Normal) };
            Through::List(keys, 0)
        } else {
            self.through(&of, at)?
        };
        let declares = f.declare.is_some();
        while let Some(v) = self.next(&mut through, at)? {
            self.enter(&f.scope, frame, &Value::Unset);
            self.assign(&f.pattern, frame, v, declares)?;
            if let Some(flow) = self.pass(&f.body, frame, label)? {
                return Ok(flow);
            }
        }
        Ok(Flow::Normal)
    }

    fn try_block(&mut self, t: &Try, frame: &mut Frame) -> Eval<Flow> {
        let depth = self.depth;
        let mut out = self.block(&t.body, frame);
        if let (Err(Thrown::Value(v, _)), Some(c)) = (&out, &t.catch) {
            let v = v.clone();
            self.depth = depth;
            self.enter(&c.scope, frame, &Value::Unset);
            out = match &c.pattern {
                Some(p) => self.assign(p, frame, v, true).and_then(|()| self.block(&c.body, frame)),
                None => self.block(&c.body, frame),
            };
        }
        if let Some(finally) = &t.finally
            && !matches!(out, Err(Thrown::Stop(..)))
        {
            self.depth = depth;
            let flow = self.block(finally, frame)?;
            if !matches!(flow, Flow::Normal) {
                return Ok(flow);
            }
        }
        out
    }

    // ----- Going through things

    fn through(&self, v: &Value, at: u32) -> Eval<Through> {
        Ok(match v {
            Value::List(l) => Through::List(l.clone(), 0),
            Value::Text(t) => Through::Text(t.as_str().chars().collect(), 0),
            Value::Table(t) => Through::Table(t.clone(), 0),
            Value::Object(o) if o.0.iterated.get().is_some() => {
                Through::Host(o.0.iterated.get().unwrap_or(0), 0)
            }
            Value::Object(_) => {
                return Err(self.error(
                    at,
                    "an object is gone through by its keys: Object.keys(...) or Object.entries(...)",
                ));
            }
            v => return Err(self.error(at, format!("{} cannot be gone through; a list can", v.kind()))),
        })
    }

    fn next(&mut self, through: &mut Through, at: u32) -> Eval<Option<Value>> {
        self.step(at)?;
        Ok(match through {
            Through::List(l, i) => {
                let v = (*i < l.len()).then(|| l.get(*i));
                *i += 1;
                v
            }
            Through::Text(t, i) => {
                let c = t.get(*i).copied();
                *i += 1;
                c.map(|c| self.heap.text(c.to_string()))
            }
            Through::Table(t, i) => t.next(*i).map(|(next, k, v)| {
                *i = next;
                if t.0.set { k } else { self.heap.list(vec![k, v]) }
            }),
            Through::Host(what, i) => self.host.next(&self.heap, *what, *i).map(|(after, v)| {
                *i = after;
                v
            }),
        })
    }

    /// All a thing holds, as a list of its own.
    pub fn collect(&mut self, v: &Value, at: u32) -> Eval<Vec<Value>> {
        if let Value::List(l) = v {
            self.work(l.len(), at)?;
            self.room(at, l.len() * 16)?;
            return Ok(l.to_vec());
        }
        let mut through = self.through(v, at)?;
        let mut out = Vec::new();
        while let Some(v) = self.next(&mut through, at)? {
            if out.len().is_power_of_two() {
                self.room(at, out.len() * 32)?;
            }
            out.push(v);
        }
        Ok(out)
    }

    // ----- Calls

    fn closure(&self, f: &Rc<Function>, frame: &Frame) -> Value {
        let places = f.captures.borrow();
        let captures = places.iter().filter_map(|p| match p {
            Place::Slot(i) => match &frame.slots[*i as usize] {
                Value::Cell(c) => Some(c.0.clone()),
                // Every variable taken along is in a cell.
                _ => None,
            },
            Place::Captured(i) => Some(frame.captures[*i as usize].clone()),
            _ => None,
        });
        let captures = captures.collect();
        let this = if f.arrow { frame.this.clone() } else { Value::Undefined };
        self.heap.closure(f.clone(), captures, this)
    }

    pub fn call(&mut self, f: &Value, this: Value, args: &[Value], at: u32) -> Eval {
        match f {
            Value::Function(f) => self.call_closure(&f.0, this, args, at),
            Value::Native(NativeValue(_, n)) if *n >= HOST => {
                self.step(at)?;
                let out = self.host.call(&self.heap, *n - HOST, args);
                out.map_err(|why| self.error(at, why))
            }
            Value::Native(NativeValue(_, n)) => builtin::call(self, *n, args, at),
            // `Number` and `String`: with members, and called.
            Value::Object(o) if let Some(f @ Value::Native(_)) = o.get("") => self.call(&f, this, args, at),
            v => Err(self.error(at, format!("{} is not a function", v.kind()))),
        }
    }

    fn call_closure(&mut self, c: &Rc<Closure>, this: Value, args: &[Value], at: u32) -> Eval {
        self.step(at)?;
        let f = &c.function;
        if self.depth >= DEEPEST || self.bottom.abs_diff(here()) > crate::STACK / 4 * 3 {
            return Err(
                self.error(at, "functions call one another too deep; does one call itself without an end?")
            );
        }
        let mut frame = Frame {
            slots: vec![Value::Undefined; f.slots.get() as usize],
            captures: c.captures.borrow().clone(),
            this: if f.arrow { c.this.borrow().clone() } else { this },
        };
        self.enter(&f.scope, &mut frame, &Value::Undefined);
        if let Some(own) = &f.own_name {
            let me = Value::Function(crate::value::FunctionValue(c.clone()));
            self.write(own, &mut frame, me, true, at)?;
        }
        self.depth += 1;
        for (i, part) in f.params.iter().enumerate() {
            self.assign_part(part, &mut frame, args.get(i).cloned().unwrap_or_default(), true)?;
        }
        if let Some(rest) = &f.rest {
            let left = self.heap.list(args.get(f.params.len()..).unwrap_or_default().to_vec());
            self.assign(rest, &mut frame, left, true)?;
        }
        let flow = self.block(&f.body, &mut frame)?;
        self.depth -= 1;
        Ok(if let Flow::Return(v) = flow { v } else { Value::Undefined })
    }

    fn items(&mut self, items: &[Item], frame: &mut Frame) -> Eval<Vec<Value>> {
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Item::One(e) => out.push(self.eval(e, frame)?),
                Item::Spread(e) => {
                    let v = self.eval(e, frame)?;
                    let more = self.collect(&v, e.at)?;
                    self.room(e.at, more.len() * 32)?;
                    out.extend(more);
                }
            }
        }
        Ok(out)
    }

    fn call_expr(&mut self, f: &Expr, items: &[Item], frame: &mut Frame, at: u32) -> Eval {
        // `a.b()` gives b its a.
        let (of, name) = match &f.kind {
            ExprKind::Get(of, name) => (self.eval(of, frame)?, name.clone()),
            ExprKind::Index(of, i) => {
                let (of, i) = (self.eval(of, frame)?, self.eval(i, frame)?);
                let name = self.key_of(&i);
                (of, name)
            }
            _ => {
                let callee = self.eval(f, frame)?;
                let args = self.items(items, frame)?;
                let both = |v: &Value| matches!(v, Value::Object(o) if o.get("").is_some());
                if !matches!(callee, Value::Function(_) | Value::Native(_)) && !both(&callee) {
                    let what =
                        if let ExprKind::Name(n) = &f.kind { n.name.to_string() } else { "this".to_owned() };
                    return Err(self.error(at, format!("{what} is {}, not a function", callee.kind())));
                }
                return self.call(&callee, Value::Undefined, &args, at);
            }
        };
        if of.is_nullish() {
            return Err(self.error(f.at, format!("{name} is asked of {}", of.kind())));
        }
        let args = self.items(items, frame)?;
        if let Value::Object(o) = &of
            && let Some(m) = o.get(&name)
        {
            if !matches!(m, Value::Function(_) | Value::Native(_)) {
                return Err(self.error(f.at, format!("{name} is {}, not a function", m.kind())));
            }
            return self.call(&m, of, &args, f.at);
        }
        match builtin::method(self, &of, &name, &args, f.at)? {
            Some(v) => Ok(v),
            None => {
                let what = match &f.kind {
                    ExprKind::Get(of, _) if let ExprKind::Name(n) = &of.kind => n.name.to_string(),
                    _ => of.kind().to_owned(),
                };
                Err(self.error(f.at, format!("{what} has no {name}()")))
            }
        }
    }

    // ----- Members

    fn key(&mut self, key: &Key, frame: &mut Frame) -> Eval<Rc<str>> {
        Ok(match key {
            Key::Fixed(k) => k.clone(),
            Key::Computed(e) => {
                let v = self.eval(e, frame)?;
                self.key_of(&v)
            }
        })
    }

    pub fn key_of(&self, v: &Value) -> Rc<str> {
        match v {
            Value::Text(t) => t.as_str().into(),
            v => self.text_of(v).as_str().into(),
        }
    }

    pub fn get(&self, of: &Value, name: &str, at: u32) -> Eval {
        Ok(match of {
            Value::Object(o) => o.get(name).unwrap_or_default(),
            Value::List(l) => match (name, as_index(name)) {
                ("length", _) => number(l.len()),
                (_, Some(i)) => l.get(i as usize),
                _ => return self.no_member(of, name, at),
            },
            Value::Text(t) => match (name, as_index(name)) {
                ("length", _) => number(t.len()),
                (_, Some(i)) => self.char_at(t, i as usize),
                _ => return self.no_member(of, name, at),
            },
            Value::Table(t) if name == "size" => number(t.len()),
            Value::Function(f) if name == "name" => self.heap.text(&*f.0.function.name),
            Value::Function(f) if name == "length" => {
                let params = &f.0.function.params;
                number(params.iter().position(|(_, first)| first.is_some()).unwrap_or(params.len()))
            }
            Value::Native(n) if name == "name" => fixed_text(n.0),
            Value::Undefined | Value::Null | Value::Unset | Value::Cell(_) => {
                return Err(self.error(at, format!("{name} is asked of {}", of.kind())));
            }
            _ => return self.no_member(of, name, at),
        })
    }

    /// A member that is only called, asked for as a value, would be taken for nothing.
    fn no_member(&self, of: &Value, name: &str, at: u32) -> Eval {
        if builtin::has_method(of, name) {
            return Err(self
                .error(at, format!("{name} of {} is called, {name}(...), not taken as a value", of.kind())));
        }
        Ok(Value::Undefined)
    }

    fn char_at(&self, t: &crate::value::TextValue, i: usize) -> Value {
        if i < t.len() { self.heap.text(t.part(i, i + 1)) } else { Value::Undefined }
    }

    fn get_at(&self, of: &Value, i: &Value, at: u32) -> Eval {
        if let Value::Number(n) = i
            && let Some(i) = whole(*n)
        {
            match of {
                Value::List(l) => return Ok(l.get(i)),
                Value::Text(t) => return Ok(self.char_at(t, i)),
                _ => {}
            }
        }
        self.get(of, &self.key_of(i), at)
    }

    pub fn put(&self, of: &Value, name: &Rc<str>, value: Value, at: u32) -> Eval<()> {
        match of {
            Value::Object(o) if o.0.frozen.get() => Err(self.error(at, format!("{name} cannot be changed"))),
            Value::Object(o) => {
                self.room(at, 64)?;
                o.set(name, value);
                Ok(())
            }
            Value::List(l) => match (&**name, as_index(name)) {
                ("length", _) => {
                    let n = value.as_number().and_then(whole);
                    let n = n.ok_or_else(|| self.error(at, "a list's length is a whole number"))?;
                    self.resize(l, n, at)
                }
                (_, Some(i)) => self.put_item(l, i as usize, value, at),
                _ => Err(self.error(at, format!("a list has no {name} to set; its places are numbers"))),
            },
            of => Err(self.error(at, format!("{name} cannot be set on {}", of.kind()))),
        }
    }

    fn put_at(&self, of: &Value, i: &Value, value: Value, at: u32) -> Eval<()> {
        if let (Value::List(l), Value::Number(n)) = (of, i)
            && let Some(i) = whole(*n)
        {
            return self.put_item(l, i, value, at);
        }
        self.put(of, &self.key_of(i), value, at)
    }

    fn put_item(&self, l: &ListValue, i: usize, value: Value, at: u32) -> Eval<()> {
        if i >= l.len() {
            self.resize(l, i + 1, at)?;
        }
        l.change(|items| items[i] = value);
        Ok(())
    }

    fn resize(&self, l: &ListValue, n: usize, at: u32) -> Eval<()> {
        self.room(at, n.saturating_sub(l.len()).saturating_mul(32))?;
        l.change(|items| items.resize(n, Value::Undefined));
        Ok(())
    }

    // ----- Values as others

    /// A value as text, as `String(value)` gives it.
    pub fn text_of(&self, v: &Value) -> String {
        match v {
            Value::Text(t) => t.as_str().to_owned(),
            v => self.text_by(|out, most| builtin::write_text(v, 0, out, most)),
        }
    }

    /// A text written by `f` until it is longer than there is memory for, or
    /// the script is to stop: then it stops with its next step
    /// ([`Run::step`]), and all further texts are empty until it does.
    pub fn text_by(&self, f: impl FnOnce(&mut String, &builtin::Limit<'_>)) -> String {
        let mut out = String::new();
        if self.too_long.get() {
            return out;
        }
        let stopped = || self.host.stopped();
        let limit = builtin::Limit::new(self.heap.meter.left(), &stopped);
        f(&mut out, &limit);
        self.count(out.len());
        if limit.hit.get() || out.len() > limit.most {
            self.too_long.set(out.len() > limit.most);
            self.hurry();
            out = String::new();
        }
        out
    }

    /// Has the host asked with the next step.
    pub fn hurry(&self) {
        self.steps.set(TICK);
    }

    pub fn number_of(&self, v: &Value) -> f64 {
        match v {
            Value::Undefined | Value::Unset | Value::Cell(_) => f64::NAN,
            Value::Null | Value::Bool(false) => 0.0,
            Value::Bool(true) => 1.0,
            Value::Number(n) => *n,
            Value::Text(t) => text_number(t.as_str()),
            v => text_number(&self.text_of(v)),
        }
    }

    // ----- Expressions

    fn eval(&mut self, e: &Expr, frame: &mut Frame) -> Eval {
        match &e.kind {
            ExprKind::Constant(Value::Unset) => Ok(Value::Undefined),
            ExprKind::Constant(v) => Ok(v.clone()),
            ExprKind::Name(n) => self.read(n, frame, e.at),
            ExprKind::This => Ok(frame.this.clone()),
            ExprKind::Template(texts, parts) => {
                let mut out = texts[0].to_string();
                for (e, text) in parts.iter().zip(&texts[1..]) {
                    let v = self.eval(e, frame)?;
                    match &v {
                        Value::Text(t) => out.push_str(t.as_str()),
                        v => out.push_str(&self.text_of(v)),
                    }
                    out.push_str(text);
                    self.room(e.at, out.len())?;
                }
                Ok(self.heap.text(out))
            }
            ExprKind::List(items) => {
                let items = self.items(items, frame)?;
                Ok(self.heap.list(items))
            }
            ExprKind::Object(members) => self.object(members, frame),
            ExprKind::Function(f) => Ok(self.closure(f, frame)),
            ExprKind::Unary(op, inner) => {
                let v = self.eval(inner, frame)?;
                Ok(match op {
                    Unary::Minus => Value::Number(-self.number_of(&v)),
                    Unary::Plus => Value::Number(self.number_of(&v)),
                    Unary::Not => Value::Bool(!v.truthy()),
                    Unary::BitNot => Value::Number(f64::from(!int(self.number_of(&v)))),
                    Unary::TypeOf => fixed_text(v.type_of()),
                    Unary::Void => Value::Undefined,
                })
            }
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (self.eval(a, frame)?, self.eval(b, frame)?);
                self.binary(*op, &a, &b, e.at)
            }
            ExprKind::Logical(op, a, b) => {
                let a = self.eval(a, frame)?;
                if decided(*op, &a) { Ok(a) } else { self.eval(b, frame) }
            }
            ExprKind::Choice(test, a, b) => {
                let e = if self.eval(test, frame)?.truthy() { a } else { b };
                self.eval(e, frame)
            }
            ExprKind::Assign(p, value) => {
                // The place's parts are looked at before the value, as JavaScript does.
                if let PatternKind::Place(to) = &p.kind {
                    return self.change(to, frame, |run, frame, _| Ok(Some(run.eval(value, frame)?)), false);
                }
                let v = self.eval(value, frame)?;
                self.assign(p, frame, v.clone(), false)?;
                Ok(v)
            }
            ExprKind::Update(to, by, value) => self.change(
                to,
                frame,
                |run, frame, was| match by {
                    UpdateBy::Logical(op) if decided(*op, was) => Ok(None),
                    UpdateBy::Logical(_) => run.eval(value, frame).map(Some),
                    UpdateBy::Binary(op) => {
                        let v = run.eval(value, frame)?;
                        run.binary(*op, was, &v, e.at).map(Some)
                    }
                },
                true,
            ),
            ExprKind::Step(to, by, before) => {
                let was = Cell::new(0.0);
                let now = self.change(
                    to,
                    frame,
                    |run, _, v| {
                        was.set(run.number_of(v));
                        Ok(Some(Value::Number(was.get() + by)))
                    },
                    true,
                )?;
                Ok(if *before { Value::Number(was.get()) } else { now })
            }
            ExprKind::Get(of, name) => {
                let of = self.eval(of, frame)?;
                self.get(&of, name, e.at)
            }
            ExprKind::Index(of, i) => {
                let (of, i) = (self.eval(of, frame)?, self.eval(i, frame)?);
                self.get_at(&of, &i, e.at)
            }
            ExprKind::Call(f, items) => self.call_expr(f, items, frame, e.at),
            ExprKind::New(name, items) => {
                let args = self.items(items, frame)?;
                builtin::make(self, name, &args, e.at)
            }
            ExprKind::Delete(place) => self.delete(place, frame),
            ExprKind::Chain(inner) => match self.eval(inner, frame) {
                Err(Thrown::Nothing) => Ok(Value::Undefined),
                other => other,
            },
            ExprKind::Maybe(inner) => {
                let v = self.eval(inner, frame)?;
                if v.is_nullish() { Err(Thrown::Nothing) } else { Ok(v) }
            }
            ExprKind::Sequence(all) => {
                let mut last = Value::Undefined;
                for e in all {
                    last = self.eval(e, frame)?;
                }
                Ok(last)
            }
        }
    }

    /// Changes a variable or a member: `f` gets what it is (where it is
    /// `asked` for) and gives what it will be, or nothing to leave it.
    fn change(
        &mut self,
        to: &Expr,
        frame: &mut Frame,
        f: impl FnOnce(&mut Self, &mut Frame, &Value) -> Eval<Option<Value>>,
        asked: bool,
    ) -> Eval {
        match &to.kind {
            ExprKind::Name(n) => {
                let was = self.read(n, frame, to.at)?;
                let Some(now) = f(self, frame, &was)? else { return Ok(was) };
                drop(was);
                self.write(n, frame, now.clone(), false, to.at)?;
                Ok(now)
            }
            ExprKind::Get(of, name) => {
                let of = self.eval(of, frame)?;
                let was = if asked { self.get(&of, name, to.at)? } else { Value::Undefined };
                let Some(now) = f(self, frame, &was)? else { return Ok(was) };
                self.put(&of, name, now.clone(), to.at)?;
                Ok(now)
            }
            ExprKind::Index(of, i) => {
                let (of, i) = (self.eval(of, frame)?, self.eval(i, frame)?);
                let was = if asked { self.get_at(&of, &i, to.at)? } else { Value::Undefined };
                let Some(now) = f(self, frame, &was)? else { return Ok(was) };
                self.put_at(&of, &i, now.clone(), to.at)?;
                Ok(now)
            }
            _ => Ok(Value::Undefined),
        }
    }

    fn object(&mut self, members: &[Member], frame: &mut Frame) -> Eval {
        let o: ObjectValue = self.heap.object();
        for m in members {
            match m {
                Member::Pair(key, value) => {
                    let key = self.key(key, frame)?;
                    let v = self.eval(value, frame)?;
                    o.set(&key, v);
                }
                Member::Spread(e) => match self.eval(e, frame)? {
                    Value::Object(from) => from.entries().iter().for_each(|(k, v)| o.set(k, v.clone())),
                    Value::List(l) => {
                        self.room(e.at, l.len() * 128)?;
                        for (i, v) in l.to_vec().into_iter().enumerate() {
                            o.set(&i.to_string().as_str().into(), v);
                        }
                    }
                    _ => {}
                },
            }
        }
        Ok(Value::Object(o))
    }

    fn delete(&mut self, place: &Expr, frame: &mut Frame) -> Eval {
        let (of, key) = match &place.kind {
            ExprKind::Get(of, name) => (self.eval(of, frame)?, name.clone()),
            ExprKind::Index(of, i) => {
                let (of, i) = (self.eval(of, frame)?, self.eval(i, frame)?);
                (of, self.key_of(&i))
            }
            _ => return Ok(Value::Bool(true)),
        };
        match &of {
            Value::Object(o) if o.0.frozen.get() => {
                Err(self.error(place.at, format!("{key} cannot be taken out")))
            }
            Value::Object(o) => {
                o.remove(&key);
                Ok(Value::Bool(true))
            }
            Value::List(_) => Err(self.error(place.at, "a list's items are taken out by splice(place, 1)")),
            v => Err(self.error(place.at, format!("{key} cannot be taken out of {}", v.kind()))),
        }
    }

    fn binary(&mut self, op: Binary, a: &Value, b: &Value, at: u32) -> Eval {
        if let (Value::Number(x), Value::Number(y)) = (a, b)
            && op != Binary::In
        {
            return Ok(numbers(op, *x, *y));
        }
        Ok(match op {
            Binary::Add => {
                let plain = |v: &Value| {
                    matches!(v, Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_))
                };
                if plain(a) && plain(b) {
                    return Ok(Value::Number(self.number_of(a) + self.number_of(b)));
                }
                let mut out = self.text_of(a);
                let more = self.text_of(b);
                self.room(at, out.len() + more.len())?;
                out.push_str(&more);
                self.heap.text(out)
            }
            Binary::Same => Value::Bool(a.same(b)),
            Binary::NotSame => Value::Bool(!a.same(b)),
            Binary::Equal => Value::Bool(self.loosely(a, b)),
            Binary::NotEqual => Value::Bool(!self.loosely(a, b)),
            Binary::Less | Binary::Greater | Binary::LessEq | Binary::GreaterEq => {
                // Things are compared as their texts.
                let plain = |v: &Value| match v {
                    Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) | Value::Text(_) => {
                        v.clone()
                    }
                    v => fixed_text(&self.text_of(v)),
                };
                let (a, b) = (&plain(a), &plain(b));
                if let (Value::Text(x), Value::Text(y)) = (a, b) {
                    let order = builtin::text_order(x.as_str(), y.as_str());
                    return Ok(Value::Bool(match op {
                        Binary::Less => order.is_lt(),
                        Binary::Greater => order.is_gt(),
                        Binary::LessEq => order.is_le(),
                        _ => order.is_ge(),
                    }));
                }
                numbers(op, self.number_of(a), self.number_of(b))
            }
            Binary::In => match b {
                Value::Object(o) => Value::Bool(o.get(&self.key_of(a)).is_some()),
                Value::List(l) => {
                    let i = as_index(&self.key_of(a));
                    Value::Bool(i.is_some_and(|i| (i as usize) < l.len()))
                }
                _ => return Err(self.error(at, format!("in looks into an object, not into {}", b.kind()))),
            },
            _ => numbers(op, self.number_of(a), self.number_of(b)),
        })
    }

    /// `==`.
    fn loosely(&self, a: &Value, b: &Value) -> bool {
        let simple = |v: &Value| matches!(v, Value::Bool(_) | Value::Number(_) | Value::Text(_));
        match (a, b) {
            _ if a.is_nullish() || b.is_nullish() => a.is_nullish() && b.is_nullish(),
            (Value::Text(_), Value::Text(_)) => a.same(b),
            #[allow(clippy::float_cmp)] // As the language has it.
            _ if simple(a) && simple(b) => self.number_of(a) == self.number_of(b),
            _ if simple(a) || simple(b) => {
                // The thing as a text, beside what is there.
                let plain = |v: &Value| if simple(v) { v.clone() } else { fixed_text(&self.text_of(v)) };
                self.loosely(&plain(a), &plain(b))
            }
            _ => a.same(b),
        }
    }
}

/// About where the stack stands.
#[inline(never)]
fn here() -> usize {
    let mark = 0u8;
    std::ptr::from_ref(std::hint::black_box(&mark)).addr()
}

/// Whether a `&&`, `||` or `??` is settled by its left side.
fn decided(op: Logical, left: &Value) -> bool {
    match op {
        Logical::And => !left.truthy(),
        Logical::Or => left.truthy(),
        Logical::Nullish => !left.is_nullish(),
    }
}

#[allow(clippy::cast_precision_loss)] // Far below 2^53.
pub(crate) fn number(n: usize) -> Value {
    Value::Number(n as f64)
}

/// A number as a place in a list, where it is one.
pub(crate) fn whole(n: f64) -> Option<usize> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Checked first.
    (n >= 0.0 && n.fract() == 0.0 && n < 4_294_967_295.0).then_some(n as usize)
}

/// A number as 32 bits, as JavaScript's operators on bits take it.
pub(crate) fn int(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Brought into range first.
    let bits = n.trunc().rem_euclid(4_294_967_296.0) as u32;
    bits.cast_signed()
}

fn numbers(op: Binary, x: f64, y: f64) -> Value {
    let bits = |n: i32| Value::Number(f64::from(n));
    let shift = || int(y).cast_unsigned() & 31;
    #[allow(clippy::float_cmp)] // As the language has it.
    match op {
        Binary::Add => Value::Number(x + y),
        Binary::Sub => Value::Number(x - y),
        Binary::Mul => Value::Number(x * y),
        Binary::Div => Value::Number(x / y),
        Binary::Rem => Value::Number(x % y),
        Binary::Pow => Value::Number(power(x, y)),
        Binary::BitAnd => bits(int(x) & int(y)),
        Binary::BitOr => bits(int(x) | int(y)),
        Binary::BitXor => bits(int(x) ^ int(y)),
        Binary::Shl => bits(int(x).wrapping_shl(shift())),
        Binary::Shr => bits(int(x) >> shift()),
        Binary::UShr => Value::Number(f64::from(int(x).cast_unsigned() >> shift())),
        Binary::Less => Value::Bool(x < y),
        Binary::Greater => Value::Bool(x > y),
        Binary::LessEq => Value::Bool(x <= y),
        Binary::GreaterEq => Value::Bool(x >= y),
        Binary::Same | Binary::Equal => Value::Bool(x == y),
        Binary::NotSame | Binary::NotEqual => Value::Bool(x != y),
        Binary::In => Value::Bool(false),
    }
}

pub(crate) fn power(x: f64, y: f64) -> f64 {
    if y.is_nan() || (y.is_infinite() && x.abs() == 1.0) { f64::NAN } else { x.powf(y) }
}

/// What was thrown, in words.
pub(crate) fn thrown_text(v: &Value) -> String {
    match v {
        Value::Object(o) if o.0.error.get() => o.get("message").map(|m| brief(&m)).unwrap_or_default(),
        Value::Number(n) => number_text(*n),
        v => brief(v),
    }
}

/// A value as text, as far as a message has room for.
fn brief(v: &Value) -> String {
    let mut out = String::new();
    builtin::write_text(v, 0, &mut out, &builtin::Limit::new(2_000, &|| false));
    if let Some((end, _)) = out.char_indices().nth(2_000) {
        out.truncate(end);
        out.push_str("...");
    }
    out
}
