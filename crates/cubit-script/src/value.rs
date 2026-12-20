//! What a script works with: numbers, text, lists, objects, functions. All
//! of it is counted ([`Meter`]), so a script that takes too much is stopped
//! before the memory runs out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use crate::tree::Function;

/// How much a script holds, and the most it may, in bytes.
#[derive(Debug)]
pub(crate) struct Meter {
    held: Cell<usize>,
    most: usize,
}

impl Meter {
    pub fn new(most: usize) -> Rc<Self> {
        Rc::new(Self { held: Cell::new(0), most })
    }

    /// Whether `more` bytes still fit.
    pub fn fits(&self, more: usize) -> bool {
        self.held.get().saturating_add(more) <= self.most
    }

    pub fn left(&self) -> usize {
        self.most.saturating_sub(self.held.get())
    }

    pub fn most(&self) -> usize {
        self.most
    }
}

/// What one thing holds, given back as it goes.
#[derive(Debug)]
pub(crate) struct Charge {
    meter: Rc<Meter>,
    bytes: Cell<usize>,
}

impl Charge {
    pub fn new(meter: &Rc<Meter>, bytes: usize) -> Self {
        let c = Self { meter: meter.clone(), bytes: Cell::new(0) };
        c.set(bytes);
        c
    }

    pub fn set(&self, bytes: usize) {
        self.meter.held.set(self.meter.held.get() + bytes - self.bytes.get());
        self.bytes.set(bytes);
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.set(0);
    }
}

#[derive(Debug)]
pub(crate) struct Text {
    pub text: Box<str>,
    ascii: bool,
    _charge: Option<Charge>,
}

/// A value of a script.
#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(TextValue),
    List(ListValue),
    Object(ObjectValue),
    /// A `Map` or a `Set`.
    Table(TableValue),
    Function(FunctionValue),
    /// A function of the language's or of the host's.
    Native(NativeValue),
    /// In a frame: a variable not yet declared.
    #[doc(hidden)]
    Unset,
    /// In a frame: a variable a function took along, kept in a cell.
    #[doc(hidden)]
    Cell(CellValue),
}

/// A text.
#[derive(Clone, Debug)]
pub struct TextValue(pub(crate) Rc<Text>);

#[derive(Clone, Debug)]
pub struct CellValue(pub(crate) Rc<RefCell<Value>>);

/// A list.
#[derive(Clone, Debug)]
pub struct ListValue(pub(crate) Rc<List>);

#[derive(Debug)]
pub(crate) struct List {
    items: RefCell<Vec<Value>>,
    charge: Charge,
}

/// An object.
#[derive(Clone, Debug)]
pub struct ObjectValue(pub(crate) Rc<Object>);

#[derive(Debug)]
pub(crate) struct Object {
    entries: RefCell<Entries>,
    charge: Charge,
    /// An object of the language or the host: nothing in it changes.
    pub frozen: Cell<bool>,
    /// What the host goes through it as, such as a selection's blocks.
    pub iterated: Cell<Option<u32>>,
    /// Made by `new Error`.
    pub error: Cell<bool>,
}

/// An object's members in the order they were put in, found by name.
#[derive(Debug, Default)]
struct Entries {
    list: Vec<Option<(Rc<str>, Value)>>,
    /// Only once there are many.
    places: Option<HashMap<Rc<str>, usize>>,
    gone: usize,
}

const FEW: usize = 8;

impl Entries {
    fn place(&self, key: &str) -> Option<usize> {
        match &self.places {
            Some(p) => p.get(key).copied(),
            None => self.list.iter().position(|e| e.as_ref().is_some_and(|(k, _)| &**k == key)),
        }
    }

    fn insert(&mut self, key: &Rc<str>, value: Value) {
        if let Some(i) = self.place(key) {
            self.list[i] = Some((key.clone(), value));
            return;
        }
        self.list.push(Some((key.clone(), value)));
        if let Some(p) = &mut self.places {
            p.insert(key.clone(), self.list.len() - 1);
        } else if self.list.len() > FEW {
            self.index();
        }
    }

    fn index(&mut self) {
        let keys = self.list.iter().enumerate();
        self.places = Some(keys.filter_map(|(i, e)| Some((e.as_ref()?.0.clone(), i))).collect());
    }

    fn remove(&mut self, key: &str) -> bool {
        let Some(i) = self.place(key) else { return false };
        self.list[i] = None;
        if let Some(p) = &mut self.places {
            p.remove(key);
        }
        self.gone += 1;
        if self.gone > FEW && self.gone * 2 > self.list.len() {
            self.list.retain(Option::is_some);
            self.gone = 0;
            if self.places.is_some() {
                self.index();
            }
        }
        true
    }
}

/// A `Map` or a `Set`.
#[derive(Clone, Debug)]
pub struct TableValue(pub(crate) Rc<Table>);

/// An entry of a table: as which it was put in, and its key and value until
/// it is taken out.
type Entry = (u64, Option<(Value, Value)>);

#[derive(Debug)]
pub(crate) struct Table {
    /// A `Set`, whose values are its keys.
    pub set: bool,
    list: RefCell<Vec<Entry>>,
    /// How many were ever put in.
    put: Cell<u64>,
    places: RefCell<HashMap<TableKey, usize>>,
    /// The bytes of the keys that are texts, which the table has a copy of.
    texts: Cell<usize>,
    charge: Charge,
}

/// What makes two keys of a `Map` the same.
#[derive(Debug, PartialEq, Eq, Hash)]
enum TableKey {
    Undefined,
    Null,
    Bool(bool),
    Number(u64),
    Text(Box<str>),
    Thing(usize),
    Native(u32),
}

fn table_key(v: &Value) -> TableKey {
    match v {
        Value::Undefined | Value::Unset | Value::Cell(_) => TableKey::Undefined,
        Value::Null => TableKey::Null,
        Value::Bool(b) => TableKey::Bool(*b),
        // 0 and -0 are one key, and every NaN.
        Value::Number(n) if *n == 0.0 => TableKey::Number(0),
        Value::Number(n) if n.is_nan() => TableKey::Number(f64::NAN.to_bits()),
        Value::Number(n) => TableKey::Number(n.to_bits()),
        Value::Text(t) => TableKey::Text(t.0.text.clone()),
        Value::List(l) => TableKey::Thing(Rc::as_ptr(&l.0) as usize),
        Value::Object(o) => TableKey::Thing(Rc::as_ptr(&o.0) as usize),
        Value::Table(t) => TableKey::Thing(Rc::as_ptr(&t.0) as usize),
        Value::Function(f) => TableKey::Thing(Rc::as_ptr(&f.0) as usize),
        Value::Native(n) => TableKey::Native(n.1),
    }
}

/// A function of the script's, with the cells it took along.
#[derive(Clone, Debug)]
pub struct FunctionValue(pub(crate) Rc<Closure>);

#[derive(Debug)]
pub(crate) struct Closure {
    pub function: Rc<Function>,
    pub captures: RefCell<Vec<Rc<RefCell<Value>>>>,
    pub this: RefCell<Value>,
}

/// A function that is not the script's: its name and number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeValue(pub(crate) &'static str, pub(crate) u32);

/// Everything a script made that can hold other things, to take apart once
/// it has run: things that hold each other would never go by themselves.
#[derive(Debug, Default)]
pub(crate) struct Made {
    things: Vec<Thing>,
    /// How many there were after the last look for those gone.
    last: usize,
}

#[derive(Debug)]
enum Thing {
    List(Weak<List>),
    Object(Weak<Object>),
    Table(Weak<Table>),
    Cell(Weak<RefCell<Value>>),
    Closure(Weak<Closure>),
}

impl Thing {
    fn is_there(&self) -> bool {
        match self {
            Self::List(w) => w.strong_count() > 0,
            Self::Object(w) => w.strong_count() > 0,
            Self::Table(w) => w.strong_count() > 0,
            Self::Cell(w) => w.strong_count() > 0,
            Self::Closure(w) => w.strong_count() > 0,
        }
    }

    /// What it holds, taken out of it.
    fn empty(&self, into: &mut Vec<Value>) {
        match self {
            Self::List(w) => {
                if let Some(l) = w.upgrade() {
                    into.append(&mut l.items.borrow_mut());
                }
            }
            Self::Object(w) => {
                if let Some(o) = w.upgrade() {
                    let entries = std::mem::take(&mut *o.entries.borrow_mut());
                    into.extend(entries.list.into_iter().flatten().map(|(_, v)| v));
                }
            }
            Self::Table(w) => {
                if let Some(t) = w.upgrade() {
                    into.extend(
                        t.list.borrow_mut().drain(..).filter_map(|(_, e)| e).flat_map(|(k, v)| [k, v]),
                    );
                }
            }
            Self::Cell(w) => {
                if let Some(c) = w.upgrade() {
                    into.push(std::mem::take(&mut *c.borrow_mut()));
                }
            }
            Self::Closure(w) => {
                if let Some(c) = w.upgrade() {
                    c.captures.borrow_mut().clear();
                    into.push(std::mem::take(&mut *c.this.borrow_mut()));
                }
            }
        }
    }
}

impl Made {
    fn push(&mut self, t: Thing) {
        if self.things.len() > 4096.max(self.last * 2) {
            self.things.retain(Thing::is_there);
            self.last = self.things.len();
        }
        self.things.push(t);
    }

    pub fn take_apart(&mut self) {
        // What is taken out is kept until everything is empty: a chain of a
        // million things must not go as one deep fall.
        let mut held = Vec::new();
        for t in self.things.drain(..) {
            t.empty(&mut held);
        }
    }
}

const VALUE: usize = std::mem::size_of::<Value>();

/// Where a script's things are made and counted.
#[derive(Debug)]
pub struct Heap {
    pub(crate) meter: Rc<Meter>,
    pub(crate) made: RefCell<Made>,
}

impl Heap {
    pub(crate) fn new(most: usize) -> Self {
        Self { meter: Meter::new(most), made: RefCell::default() }
    }

    pub fn text(&self, text: impl Into<Box<str>>) -> Value {
        let text: Box<str> = text.into();
        let charge = Charge::new(&self.meter, text.len() + 64);
        Value::Text(TextValue(Rc::new(Text { ascii: text.is_ascii(), text, _charge: Some(charge) })))
    }

    pub fn list(&self, items: Vec<Value>) -> Value {
        let charge = Charge::new(&self.meter, items.capacity() * VALUE + 96);
        let list = Rc::new(List { items: RefCell::new(items), charge });
        self.made.borrow_mut().push(Thing::List(Rc::downgrade(&list)));
        Value::List(ListValue(list))
    }

    pub fn object(&self) -> ObjectValue {
        let object = Rc::new(Object {
            entries: RefCell::default(),
            charge: Charge::new(&self.meter, 160),
            frozen: Cell::new(false),
            iterated: Cell::new(None),
            error: Cell::new(false),
        });
        self.made.borrow_mut().push(Thing::Object(Rc::downgrade(&object)));
        ObjectValue(object)
    }

    pub(crate) fn table(&self, set: bool) -> TableValue {
        let table = Rc::new(Table {
            set,
            list: RefCell::default(),
            put: Cell::new(0),
            places: RefCell::default(),
            texts: Cell::new(0),
            charge: Charge::new(&self.meter, 224),
        });
        self.made.borrow_mut().push(Thing::Table(Rc::downgrade(&table)));
        TableValue(table)
    }

    pub(crate) fn cell(&self, value: Value) -> Rc<RefCell<Value>> {
        let cell = Rc::new(RefCell::new(value));
        self.made.borrow_mut().push(Thing::Cell(Rc::downgrade(&cell)));
        cell
    }

    pub(crate) fn closure(
        &self,
        function: Rc<Function>,
        captures: Vec<Rc<RefCell<Value>>>,
        this: Value,
    ) -> Value {
        let c = Closure { function, captures: RefCell::new(captures), this: RefCell::new(this) };
        let c = Rc::new(c);
        self.made.borrow_mut().push(Thing::Closure(Rc::downgrade(&c)));
        Value::Function(FunctionValue(c))
    }
}

impl TextValue {
    pub fn as_str(&self) -> &str {
        &self.0.text
    }

    /// How long it is, as JavaScript counts: in units of UTF-16.
    pub(crate) fn len(&self) -> usize {
        if self.0.ascii { self.0.text.len() } else { self.0.text.encode_utf16().count() }
    }

    /// The part from `from` to `to`, counted the same.
    pub(crate) fn part(&self, from: usize, to: usize) -> String {
        if to <= from {
            return String::new();
        }
        if self.0.ascii {
            let end = self.0.text.len();
            return self.0.text[from.min(end)..to.min(end)].to_owned();
        }
        let units: Vec<u16> = self.0.text.encode_utf16().skip(from).take(to - from).collect();
        String::from_utf16_lossy(&units)
    }
}

/// A text of the tree, not counted.
pub(crate) fn fixed_text(text: &str) -> Value {
    Value::Text(TextValue(Rc::new(Text { ascii: text.is_ascii(), text: text.into(), _charge: None })))
}

impl ListValue {
    pub fn len(&self) -> usize {
        self.0.items.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Value {
        self.0.items.borrow().get(i).cloned().unwrap_or_default()
    }

    pub fn to_vec(&self) -> Vec<Value> {
        self.0.items.borrow().clone()
    }

    /// Changes the items, and counts them anew.
    pub(crate) fn change<T>(&self, f: impl FnOnce(&mut Vec<Value>) -> T) -> T {
        let mut items = self.0.items.borrow_mut();
        let out = f(&mut items);
        self.0.charge.set(items.capacity() * VALUE + 96);
        out
    }
}

/// The number a key is, where it is one a list's items are counted with.
pub(crate) fn as_index(key: &str) -> Option<u32> {
    let plain = key == "0" || key.starts_with(|c: char| matches!(c, '1'..='9'));
    if !plain || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse().ok().filter(|n| *n != u32::MAX)
}

impl ObjectValue {
    pub fn get(&self, key: &str) -> Option<Value> {
        let e = self.0.entries.borrow();
        e.place(key).and_then(|i| e.list[i].as_ref().map(|(_, v)| v.clone()))
    }

    pub fn set(&self, key: &Rc<str>, value: Value) {
        let mut e = self.0.entries.borrow_mut();
        e.insert(key, value);
        self.0.charge.set(160 + e.list.capacity() * (VALUE + 48));
    }

    pub(crate) fn len(&self) -> usize {
        let e = self.0.entries.borrow();
        e.list.len() - e.gone
    }

    pub(crate) fn remove(&self, key: &str) -> bool {
        self.0.entries.borrow_mut().remove(key)
    }

    /// The members as JavaScript orders them: keys that are numbers first, in their order.
    pub fn entries(&self) -> Vec<(Rc<str>, Value)> {
        let e = self.0.entries.borrow();
        let mut out: Vec<(Rc<str>, Value)> = e.list.iter().flatten().cloned().collect();
        if out.iter().any(|(k, _)| as_index(k).is_some()) {
            out.sort_by_key(|(k, _)| as_index(k).map_or(u64::MAX, u64::from));
        }
        out
    }
}

impl TableValue {
    pub(crate) fn len(&self) -> usize {
        self.0.places.borrow().len()
    }

    pub(crate) fn get(&self, key: &Value) -> Option<Value> {
        let i = *self.0.places.borrow().get(&table_key(key))?;
        self.0.list.borrow()[i].1.as_ref().map(|(_, v)| v.clone())
    }

    pub(crate) fn set(&self, key: Value, value: Value) {
        use std::collections::hash_map::Entry::{Occupied, Vacant};
        // -0 is kept as 0.
        let zero = |v: Value| if matches!(v, Value::Number(n) if n == 0.0) { Value::Number(0.0) } else { v };
        let (key, value) = (zero(key), if self.0.set { zero(value) } else { value });
        let mut places = self.0.places.borrow_mut();
        let mut list = self.0.list.borrow_mut();
        match places.entry(table_key(&key)) {
            Occupied(e) => {
                if let Some(slot) = &mut list[*e.get()].1 {
                    slot.1 = value;
                }
            }
            Vacant(e) => {
                self.0.texts.set(self.0.texts.get() + key.as_str().map_or(0, str::len));
                e.insert(list.len());
                list.push((self.0.put.replace(self.0.put.get() + 1), Some((key, value))));
            }
        }
        self.count(&list, &places);
    }

    fn count(&self, list: &Vec<Entry>, places: &HashMap<TableKey, usize>) {
        let held = list.capacity() * std::mem::size_of::<Entry>() + places.capacity() * 48;
        self.0.charge.set(224 + self.0.texts.get() + held);
    }

    pub(crate) fn remove(&self, key: &Value) -> bool {
        let mut places = self.0.places.borrow_mut();
        let Some(i) = places.remove(&table_key(key)) else { return false };
        self.0.texts.set(self.0.texts.get() - key.as_str().map_or(0, str::len));
        let mut list = self.0.list.borrow_mut();
        let gone = list[i].1.take();
        if list.len() > 64 && places.len() * 2 < list.len() {
            list.retain(|(_, e)| e.is_some());
            let room = list.len() * 2;
            list.shrink_to(room);
            for (i, (_, e)) in list.iter().enumerate() {
                if let Some((k, _)) = e {
                    places.insert(table_key(k), i);
                }
            }
            self.count(&list, &places);
        }
        drop((list, places));
        drop(gone);
        true
    }

    pub(crate) fn clear(&self) {
        self.0.places.borrow_mut().clear();
        self.0.texts.set(0);
        let gone = std::mem::take(&mut *self.0.list.borrow_mut());
        drop(gone);
    }

    /// The first entry put in as the `from`th or later, and the one to go on
    /// from: what is put in meanwhile comes too.
    pub(crate) fn next(&self, from: u64) -> Option<(u64, Value, Value)> {
        let list = self.0.list.borrow();
        let start = list.partition_point(|(put, _)| *put < from);
        list[start..].iter().find_map(|(put, e)| e.as_ref().map(|(k, v)| (put + 1, k.clone(), v.clone())))
    }
}

impl Value {
    pub fn as_number(&self) -> Option<f64> {
        if let Self::Number(n) = self { Some(*n) } else { None }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Self::Text(t) = self { Some(t.as_str()) } else { None }
    }

    pub fn as_list(&self) -> Option<&ListValue> {
        if let Self::List(l) = self { Some(l) } else { None }
    }

    /// What it is, in a word, for messages.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Undefined | Self::Unset | Self::Cell(_) => "undefined",
            Self::Null => "null",
            Self::Bool(_) => "true or false",
            Self::Number(_) => "a number",
            Self::Text(_) => "a text",
            Self::List(_) => "a list",
            Self::Object(_) => "an object",
            Self::Table(t) if t.0.set => "a Set",
            Self::Table(_) => "a Map",
            Self::Function(_) | Self::Native(_) => "a function",
        }
    }

    pub(crate) fn type_of(&self) -> &'static str {
        match self {
            Self::Undefined | Self::Unset | Self::Cell(_) => "undefined",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Text(_) => "string",
            Self::Function(_) | Self::Native(_) => "function",
            Self::Null | Self::List(_) | Self::Object(_) | Self::Table(_) => "object",
        }
    }

    pub(crate) fn is_nullish(&self) -> bool {
        matches!(self, Self::Undefined | Self::Null)
    }

    pub fn truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null | Self::Unset | Self::Cell(_) => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::Text(t) => !t.as_str().is_empty(),
            _ => true,
        }
    }

    /// `===`.
    pub(crate) fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            #[allow(clippy::float_cmp)] // As the language has it.
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => Rc::ptr_eq(&a.0, &b.0) || a.as_str() == b.as_str(),
            (Self::List(a), Self::List(b)) => Rc::ptr_eq(&a.0, &b.0),
            (Self::Object(a), Self::Object(b)) => Rc::ptr_eq(&a.0, &b.0),
            (Self::Table(a), Self::Table(b)) => Rc::ptr_eq(&a.0, &b.0),
            (Self::Function(a), Self::Function(b)) => Rc::ptr_eq(&a.0, &b.0),
            (Self::Native(a), Self::Native(b)) => a == b,
            _ => false,
        }
    }
}

/// A number as JavaScript writes it.
pub(crate) fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    let text = format!("{:e}", n.abs());
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let digits = digits.replace('.', "");
    let count = i32::try_from(digits.len()).unwrap_or(0);
    // The point stands after this many digits.
    let power = power.parse::<i32>().unwrap_or(0) + 1;
    let zeros = |n: i32| "0".repeat(usize::try_from(n).unwrap_or(0));
    let body = if count <= power && power <= 21 {
        format!("{digits}{}", zeros(power - count))
    } else if 0 < power && power <= 21 {
        let (whole, rest) = digits.split_at(usize::try_from(power).unwrap_or(0));
        format!("{whole}.{rest}")
    } else if -6 < power && power <= 0 {
        format!("0.{}{digits}", zeros(-power))
    } else {
        let e = power - 1;
        let sign = if e < 0 { '-' } else { '+' };
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        format!("{first}{point}{rest}e{sign}{}", e.abs())
    };
    if n < 0.0 { format!("-{body}") } else { body }
}

/// Digits of a base as the number nearest to them.
#[allow(clippy::cast_precision_loss)] // Rounded once, to the nearest.
pub(crate) fn whole_number(digits: &str, radix: u32) -> f64 {
    if radix == 10 {
        return digits.parse().unwrap_or(f64::NAN);
    }
    let each = || digits.chars().filter_map(|c| c.to_digit(radix));
    let exact = each().try_fold(0u128, |n, d| n.checked_mul(radix.into())?.checked_add(d.into()));
    match exact {
        Some(n) => n as f64,
        None => each().fold(0.0, |n, d| n * f64::from(radix) + f64::from(d)),
    }
}

/// A text read as a number, as `Number(text)` does.
pub(crate) fn text_number(text: &str) -> f64 {
    let t = text.trim();
    if t.is_empty() {
        return 0.0;
    }
    for (head, radix) in [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)] {
        if let Some(digits) = t.strip_prefix(head) {
            if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return whole_number(digits, radix);
        }
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body == "Infinity" {
        return if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    // Rust reads words JavaScript does not.
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return f64::NAN;
    }
    t.parse().unwrap_or(f64::NAN)
}
