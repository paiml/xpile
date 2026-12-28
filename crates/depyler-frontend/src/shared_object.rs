//! One Python object under two names: refused when a change does not reach both.
//!
//! After `h = rows[0]`, Python has one inner list under two names, so
//! `rows[0].append(9)` changes `h` too. The output copies the list, so `h` keeps
//! its old value. The same holds for `g(rows[0])` when `g` changes its parameter.
//!
//! This pass follows each function in the order of its statements. It keeps which
//! names share an object, and which names are out of date because the object was
//! changed under another name. Reading a name that is out of date is refused.
//!
//! An object is given by a name and a depth: `rows` is depth 0, `rows[0]` is
//! depth 1. A field of a variable has its own name, `self.rows`.

use crate::moves::outside;
use crate::FrontendError;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use xpile_meta_hir::{
    expr_children, expr_children_mut, stmt_children, stmt_children_mut, Block, Child, ChildMut,
    DictViewKind, Expr, Function, Item, ListMutateOp, Module, PairIterKind, Param, SortKey, Stmt,
    Type,
};

/// `x.copy()`: a new outer object that the program asked for. Only this pass sees
/// the second mark.
pub(crate) fn copy(value: Expr) -> Expr {
    Expr::Clone(Box::new(Expr::Clone(Box::new(value))))
}

pub(crate) fn check(module: &mut Module, value_semantics: bool) -> Result<(), FrontendError> {
    let refused = if value_semantics {
        let inner = inner_functions(module);
        Program::new(module, &inner).run()
    } else {
        None
    };
    for item in &mut module.items {
        match item {
            Item::Function(f) => unmark_block(&mut f.body),
            Item::Struct { methods, .. } => {
                methods.iter_mut().for_each(|m| unmark_block(&mut m.body));
            }
            Item::Const { value, .. } => unmark(value),
            Item::Enum { .. } => {}
        }
    }
    refused.map_or(Ok(()), |why| Err(FrontendError::Lower(why)))
}

fn unmark_block(b: &mut Block) {
    b.stmts.iter_mut().for_each(unmark_stmt);
    unmark(&mut b.trailing_return);
}

fn unmark(e: &mut Expr) {
    if let Expr::Clone(inner) = e {
        if matches!(**inner, Expr::Clone(_)) {
            *e = std::mem::replace(&mut **inner, Expr::Unit);
        }
    }
    expr_children_mut(e).into_iter().for_each(unmark_child);
}

fn unmark_stmt(s: &mut Stmt) {
    stmt_children_mut(s).into_iter().for_each(unmark_child);
}

fn unmark_child(c: ChildMut) {
    match c {
        ChildMut::Expr(e) => unmark(e),
        ChildMut::Stmt(s) => unmark_stmt(s),
    }
}

/// No type here is deeper than this; it also ends a class that holds itself.
const DEEPEST: i32 = 6;

/// The object at depth `k` of one value is the object at depth `k + off` of
/// `name`, for each `k` from `min` on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Link {
    name: String,
    off: i32,
    min: i32,
}

/// What a value shares with the variables.
#[derive(Clone, Debug, Default)]
struct Value {
    links: Vec<Link>,
    /// Variables whose whole object is at a depth of this value.
    whole: Vec<(String, i32)>,
    /// From this depth on, the value may hold one object twice.
    twice: Option<i32>,
    /// Containers that this value was taken out of: `x.pop()`.
    left: Vec<String>,
}

fn least(a: Option<i32>, b: Option<i32>) -> Option<i32> {
    a.into_iter().chain(b).min()
}

impl Value {
    fn of(name: String) -> Self {
        Value {
            whole: vec![(name.clone(), 0)],
            links: vec![Link {
                name,
                off: 0,
                min: 0,
            }],
            twice: None,
            left: Vec::new(),
        }
    }

    fn or(mut self, other: Value) -> Self {
        self.links.extend(other.links);
        self.whole.extend(other.whole);
        self.twice = least(self.twice, other.twice);
        self.left.extend(other.left);
        self
    }

    /// The value one level into this one: `v[i]`.
    fn element(mut self) -> Self {
        for l in &mut self.links {
            l.off += 1;
            l.min = (l.min - 1).max(0);
        }
        self.whole.clear();
        self.twice = self.twice.map(|t| (t - 1).max(1));
        self
    }

    /// A container with this value at depth `n`.
    fn inside(mut self, n: i32) -> Self {
        for l in &mut self.links {
            l.off -= n;
            l.min += n;
        }
        self.whole.iter_mut().for_each(|w| w.1 += n);
        self.twice = self.twice.map(|t| t + n);
        self
    }

    /// A new outer object with the same inner ones: `v[:]`.
    fn shallow(mut self) -> Self {
        self.links.iter_mut().for_each(|l| l.min = l.min.max(1));
        self.whole.clear();
        self
    }

    /// `list(v.items())`: each element is a new pair with an element of `v`.
    fn pairs(self) -> Self {
        let mut v = self.element().inside(2);
        v.whole.clear();
        v
    }

    /// One container that holds all of these.
    fn holding(parts: impl Iterator<Item = Value>) -> Self {
        let mut all = Value::default();
        for part in parts {
            let part = part.inside(1);
            if let Some(w) = part.whole.iter().find(|w| all.whole.contains(w)) {
                all.twice = least(all.twice, Some(w.1));
            }
            all = all.or(part);
        }
        all
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    links: BTreeMap<String, BTreeSet<Link>>,
    twice: BTreeMap<String, i32>,
    /// `(container, variable, depth)`: the variable's whole object was put there.
    held: BTreeSet<(String, String, i32)>,
    /// Names whose object was changed under another name: from which depth on,
    /// and how.
    old: BTreeMap<String, (i32, String)>,
    /// The end of the path was reached: `return`, `raise`, `break`.
    ended: bool,
}

/// The number of fields that lead from `outer` to `name`, if they do.
fn below(outer: &str, name: &str) -> Option<i32> {
    let rest = name.strip_prefix(outer)?;
    if rest.is_empty() {
        return Some(0);
    }
    rest.starts_with('.')
        .then(|| rest.matches('.').count() as i32)
}

fn root(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

impl State {
    fn join(&mut self, other: &State) {
        if other.ended {
            return;
        }
        if self.ended {
            *self = other.clone();
            return;
        }
        for (n, ls) in &other.links {
            let mine = self.links.entry(n.clone()).or_default();
            mine.extend(ls.iter().cloned());
        }
        for (n, d) in &other.twice {
            let mine = self.twice.entry(n.clone()).or_insert(*d);
            *mine = (*mine).min(*d);
        }
        self.held.extend(other.held.iter().cloned());
        for (n, o) in &other.old {
            let mine = self.old.entry(n.clone()).or_insert_with(|| o.clone());
            if o.0 < mine.0 {
                *mine = o.clone();
            }
        }
    }

    /// `name` gets another object. A parameter's first object stays reachable for
    /// the caller, under a name that no program has.
    fn rebind(&mut self, name: &str, is_param: bool) {
        self.held
            .retain(|(c, v, _)| below(name, c).is_none() && below(name, v).is_none());
        let gone: Vec<String> = self
            .links
            .keys()
            .chain(self.twice.keys())
            .chain(self.old.keys())
            .filter(|n| below(name, n).is_some())
            .cloned()
            .collect();
        for n in gone {
            self.old.remove(&n);
            self.twice.remove(&n);
            let kept = is_param.then(|| format!("\0{n}"));
            for l in self.links.remove(&n).unwrap_or_default() {
                let Some(back) = self.links.get_mut(&l.name) else {
                    continue;
                };
                let mut moved = BTreeSet::new();
                for b in std::mem::take(back) {
                    match (&kept, b.name == n) {
                        (_, false) => {
                            moved.insert(b);
                        }
                        (Some(k), true) => {
                            moved.insert(Link {
                                name: k.clone(),
                                ..b
                            });
                        }
                        (None, true) => {}
                    }
                }
                *back = moved;
                if let Some(k) = &kept {
                    self.links.entry(k.clone()).or_default().insert(l);
                }
            }
        }
    }

    fn link(&mut self, name: &str, l: &Link) {
        let back = Link {
            name: name.to_string(),
            off: -l.off,
            min: l.min + l.off,
        };
        if back.min < 0 || l.name == name {
            return;
        }
        let mine = self.links.entry(name.to_string()).or_default();
        mine.insert(l.clone());
        let theirs = self.links.entry(l.name.clone()).or_default();
        theirs.insert(back);
    }

    /// The links of a value, and those of the names that it is linked to.
    fn reach(&self, links: &[Link]) -> Vec<Link> {
        let mut all: BTreeSet<Link> = links.iter().cloned().collect();
        for l in links {
            for (n, next) in &self.links {
                let Some(down) = below(n, &l.name) else {
                    continue;
                };
                all.extend(next.iter().map(|m| Link {
                    name: m.name.clone(),
                    off: l.off + down + m.off,
                    min: l.min.max(m.min - l.off - down),
                }));
            }
        }
        all.into_iter().collect()
    }
}

/// What a function does to its parameters: the parameter, a field path, a depth.
#[derive(Clone, Debug, Default, PartialEq)]
struct Summary {
    changes: BTreeSet<(usize, String, i32)>,
    /// The result shares an object with a parameter.
    result: BTreeSet<(usize, String, i32, i32)>,
}

/// A function inside a function, as one that gets the names it reads from
/// outside as more arguments.
struct Inner {
    /// `outer/name`.
    key: String,
    function: Function,
    /// The parameters that it has in the program.
    own: usize,
    outside: Vec<Expr>,
}

fn inner_functions(module: &Module) -> Vec<Inner> {
    let mut all = Vec::new();
    for item in &module.items {
        match item {
            Item::Function(f) => add_inner(&f.name, f, &mut all),
            Item::Struct { name, methods, .. } => {
                for m in methods {
                    add_inner(&format!("{name}::{}", m.name), m, &mut all);
                }
            }
            Item::Const { .. } | Item::Enum { .. } => {}
        }
    }
    all
}

fn add_inner(key: &str, f: &Function, all: &mut Vec<Inner>) {
    let (mut found, mut types) = (Vec::new(), HashMap::new());
    for p in &f.params {
        types.insert(p.name.clone(), p.ty.clone());
    }
    inner_in(&f.body.stmts, &mut found, &mut types);
    // One that calls another reads what the other reads.
    let size = |all: &[Found]| all.iter().map(|(_, _, o)| o.len()).sum::<usize>();
    loop {
        let before = found.clone();
        for (_, body, outside) in &mut found {
            for ((name, _), _, more) in &before {
                if calls_in(&body.stmts, &body.trailing_return, name) {
                    outside.extend(more.iter().cloned());
                }
            }
        }
        if size(&found) == size(&before) {
            break;
        }
    }
    for ((name, mut params), body, outside) in found {
        let own = params.len();
        let outside: Vec<String> = outside
            .into_iter()
            .filter(|n| params.iter().all(|p| p.name != *n))
            .collect();
        params.extend(outside.iter().map(|n| Param {
            name: n.clone(),
            // `Unit`: not known.
            ty: types.get(n).cloned().unwrap_or(Type::Unit),
            mutable: false,
        }));
        let function = Function {
            name: name.clone(),
            params,
            return_type: Type::Unit,
            body,
        };
        let key = format!("{key}/{name}");
        add_inner(&key, &function, all);
        all.push(Inner {
            key,
            function,
            own,
            outside: outside.into_iter().map(Expr::Ident).collect(),
        });
    }
}

type Found = ((String, Vec<Param>), Block, BTreeSet<String>);

fn inner_in(body: &[Stmt], found: &mut Vec<Found>, types: &mut HashMap<String, Type>) {
    for s in body {
        let block = match s {
            Stmt::NestedFn { body, .. } => Some(body.clone()),
            Stmt::ClosureLet { body, .. } => Some(Block {
                stmts: Vec::new(),
                trailing_return: body.clone(),
            }),
            Stmt::Let { name, ty, .. } => {
                types.insert(name.clone(), ty.clone());
                None
            }
            Stmt::ForEach { var, elem_ty, .. } => {
                types.insert(var.clone(), elem_ty.clone());
                None
            }
            _ => None,
        };
        if let (
            Some(b),
            Stmt::NestedFn { name, params, .. } | Stmt::ClosureLet { name, params, .. },
        ) = (block, s)
        {
            let params = params.iter().map(|(name, ty, mutable)| Param {
                name: name.clone(),
                ty: ty.clone(),
                mutable: *mutable,
            });
            let outside = outside(s).into_iter().collect();
            found.push(((name.clone(), params.collect()), b, outside));
            continue;
        }
        for c in stmt_children(s) {
            if let Child::Stmt(s) = c {
                inner_in(std::slice::from_ref(s), found, types);
            }
        }
    }
}

fn calls_in(body: &[Stmt], result: &Expr, name: &str) -> bool {
    fn child(c: Child, name: &str) -> bool {
        match c {
            Child::Expr(e) => calls(e, name),
            Child::Stmt(s) => stmt_children(s).into_iter().any(|c| child(c, name)),
        }
    }
    fn calls(e: &Expr, name: &str) -> bool {
        matches!(e, Expr::Call { callee, .. } if callee == name)
            || expr_children(e).into_iter().any(|c| child(c, name))
    }
    calls(result, name) || body.iter().any(|s| child(Child::Stmt(s), name))
}

struct Program<'m> {
    inner: &'m [Inner],
    bodies: Vec<(String, &'m Function)>,
    fields: HashMap<&'m str, &'m [(String, Type)]>,
    summaries: HashMap<String, Summary>,
}

impl<'m> Program<'m> {
    fn new(module: &'m Module, inner: &'m [Inner]) -> Self {
        let mut bodies: Vec<_> = inner.iter().map(|i| (i.key.clone(), &i.function)).collect();
        let mut fields = HashMap::new();
        for item in &module.items {
            match item {
                Item::Function(f) => bodies.push((f.name.clone(), f)),
                Item::Struct {
                    name,
                    fields: fs,
                    methods,
                    ..
                } => {
                    fields.insert(name.as_str(), fs.as_slice());
                    bodies.extend(methods.iter().map(|m| (format!("{name}::{}", m.name), m)));
                }
                Item::Const { .. } | Item::Enum { .. } => {}
            }
        }
        Program {
            inner,
            bodies,
            fields,
            summaries: HashMap::new(),
        }
    }

    fn run(mut self) -> Option<String> {
        // Summaries only grow, and depths have a limit.
        loop {
            let mut refused = None;
            let mut next = HashMap::new();
            for (name, f) in &self.bodies {
                let mut walk = Walk::new(&self, name, f);
                walk.function(f);
                next.insert(name.clone(), walk.summary);
                refused = refused.or(walk.refused);
            }
            if next == self.summaries {
                return refused.or_else(|| self.changes_outside());
            }
            self.summaries = next;
        }
    }

    /// The output of an inner function is a closure that cannot change what is
    /// outside of it.
    fn changes_outside(&self) -> Option<String> {
        self.inner.iter().find_map(|inner| {
            let changes = &self.summaries.get(&inner.key)?.changes;
            let (i, path, _) = changes.iter().find(|(i, ..)| *i >= inner.own)?;
            let (f, p) = (&inner.function.name, &inner.function.params[*i].name);
            Some(format!(
                "nested function `{f}` changes `{p}{path}` of the function around it, which is not supported — give it to `{f}` and return the new value, or make `{f}` a method of a class that holds it"
            ))
        })
    }

    /// The function that `callee` names in the function `key`, if it is an inner
    /// one: the nearest outside.
    fn inner(&self, key: &str, callee: &str) -> Option<&'m Inner> {
        let mut scope = Some(key);
        while let Some(at) = scope {
            let wanted = format!("{at}/{callee}");
            if let Some(i) = self.inner.iter().find(|i| i.key == wanted) {
                return Some(i);
            }
            scope = at.rsplit_once('/').map(|(outer, _)| outer);
        }
        None
    }

    fn method(&self, name: &str) -> Summary {
        let mut all = Summary::default();
        for (f, s) in &self.summaries {
            if f.rsplit_once("::").is_some_and(|(_, m)| m == name) {
                all.changes.extend(s.changes.iter().cloned());
                all.result.extend(s.result.iter().cloned());
            }
        }
        all
    }

    /// The deepest level at which a value of this type has an object that can
    /// change.
    fn deepest(&self, ty: &Type, room: i32) -> Option<i32> {
        if room == 0 {
            return Some(0);
        }
        let below = |t: &Type| self.deepest(t, room - 1).map(|d| d + 1);
        match ty {
            Type::List(t) | Type::Set(t) | Type::Dict(_, t) => below(t).or(Some(0)),
            Type::Tuple(ts) => ts.iter().filter_map(below).max(),
            Type::Optional(t) => self.deepest(t, room),
            Type::Struct(name) => {
                let fields = self.fields.get(name.as_str())?;
                fields
                    .iter()
                    .filter_map(|(_, t)| below(t))
                    .max()
                    .or(Some(0))
            }
            _ => None,
        }
    }
}

struct Walk<'p, 'm> {
    program: &'p Program<'m>,
    key: String,
    name: &'m str,
    params: Vec<&'m str>,
    types: HashMap<String, Type>,
    now: State,
    /// A loop variable that is the element itself, not a copy of it.
    same: HashMap<String, Link>,
    /// The text of the statement that runs, if it changes an object.
    by: Option<String>,
    breaks: Vec<State>,
    continues: Vec<State>,
    /// All states inside the open `try` bodies.
    tries: Vec<State>,
    summary: Summary,
    refused: Option<String>,
}

impl<'p, 'm> Walk<'p, 'm> {
    fn new(program: &'p Program<'m>, key: &str, f: &'m Function) -> Self {
        Walk {
            program,
            key: key.to_string(),
            name: &f.name,
            params: f.params.iter().map(|p| p.name.as_str()).collect(),
            types: f
                .params
                .iter()
                .filter(|p| !matches!(p.ty, Type::Unit))
                .map(|p| (p.name.clone(), p.ty.clone()))
                .collect(),
            now: State::default(),
            same: HashMap::new(),
            by: None,
            breaks: Vec::new(),
            continues: Vec::new(),
            tries: Vec::new(),
            summary: Summary::default(),
            refused: None,
        }
    }

    fn function(&mut self, f: &'m Function) {
        self.stmts(&f.body.stmts);
        if !self.now.ended {
            self.give_back(&f.body.trailing_return);
        }
    }

    fn give_back(&mut self, e: &'m Expr) {
        self.expr(e);
        let v = self.value(e);
        for l in self.now.reach(&v.links) {
            if let Some((i, path)) = self.param(&l.name) {
                self.summary.result.insert((i, path, l.off, l.min));
            }
        }
        // The caller sees `self` after the call.
        let old = self.now.old.iter().find(|(n, _)| root(n) == "self");
        if let Some((n, (_, how))) = old {
            let why = self.message(n, how);
            self.refuse(why);
        }
    }

    fn param(&self, name: &str) -> Option<(usize, String)> {
        let name = name.trim_start_matches('\0');
        let r = root(name);
        let i = self.params.iter().position(|p| *p == r)?;
        Some((i, name[r.len()..].to_string()))
    }

    fn refuse(&mut self, why: String) {
        self.refused.get_or_insert(why);
    }

    fn message(&self, name: &str, how: &str) -> String {
        format!(
            "function `{}` uses `{name}` after {how} — Python has one object there and sees the change, but the output has two, so `{name}` would show the old value; use one name for it, or copy it first (`x[:]`, `x.copy()`)",
            self.name
        )
    }

    fn deepest(&self, name: &str) -> i32 {
        let mut parts = name.trim_start_matches('\0').split('.');
        let mut ty = parts.next().and_then(|r| self.types.get(r));
        for field in parts {
            ty = match ty {
                Some(Type::Struct(s)) => self
                    .program
                    .fields
                    .get(s.as_str())
                    .and_then(|fs| fs.iter().find(|(f, _)| f == field))
                    .map(|(_, t)| t),
                _ => None,
            };
        }
        match ty {
            Some(t) => self.program.deepest(t, DEEPEST).unwrap_or(-1),
            None => DEEPEST,
        }
    }

    // ---- names and places ----

    /// The variable or field, and how many levels into it.
    fn place(e: &Expr) -> Option<(String, i32)> {
        match e {
            Expr::Ident(n) => Some((n.clone(), 0)),
            Expr::FieldAccess { obj, field } => Some(match Self::place(obj)? {
                (n, 0) => (format!("{n}.{field}"), 0),
                (n, d) => (n, d + 1),
            }),
            Expr::Index { collection: c, .. }
            | Expr::DictGet { dict: c, .. }
            | Expr::TupleIndex { tuple: c, .. } => Self::place(c).map(|(n, d)| (n, d + 1)),
            Expr::OptionUnwrap(v) => Self::place(v),
            _ => None,
        }
    }

    /// `self.rows` or `rows[0]` as a statement writes it.
    fn written(target: &str) -> (String, i32) {
        match target.split_once('[') {
            Some((n, rest)) => (n.to_string(), 1 + rest.matches(['[', '.']).count() as i32),
            None => (target.to_string(), 0),
        }
    }

    fn read(&mut self, name: &str, only_length: bool) {
        let old = self.now.old.iter().find(|(n, (depth, _))| {
            (below(n, name).is_some() || below(name, n).is_some())
                && !(only_length && *n == name && *depth > 0)
        });
        if let Some((n, (_, how))) = old {
            let why = self.message(n, how);
            self.refuse(why);
        }
    }

    fn bind(&mut self, name: &str, ty: Option<&Type>, v: Value) {
        let mut links = self.now.reach(&v.links);
        links.retain(|l| !v.left.contains(&l.name));
        let is_param = self.params.contains(&name);
        for l in &mut links {
            if is_param && below(name, &l.name).is_some() {
                l.name.insert(0, '\0');
            }
        }
        self.now.rebind(name, is_param);
        self.same.remove(name);
        if let Some(t) = ty {
            self.types.insert(name.to_string(), t.clone());
        }
        links.retain(|l| below(name, &l.name).is_none());
        self.add(name, &links, v.twice);
        let whole = v.whole.into_iter().filter(|(w, d)| *d > 0 && w != name);
        for (w, d) in whole {
            self.now.held.insert((name.to_string(), w, d));
        }
    }

    fn add(&mut self, name: &str, links: &[Link], twice: Option<i32>) {
        let deepest = self.deepest(name);
        for l in links {
            if l.min <= deepest && l.min + l.off <= self.deepest(&l.name) {
                self.now.link(name, l);
            }
        }
        if let Some(t) = twice.filter(|t| *t <= deepest) {
            let mine = self.now.twice.entry(name.to_string()).or_insert(t);
            *mine = (*mine).min(t);
        }
    }

    /// `v` is put into `name`, `depth` levels down.
    fn put(&mut self, name: &str, depth: i32, v: Value, swapped: bool) {
        let mut v = v.inside(depth);
        for (w, d) in &v.whole {
            let new = self.now.held.insert((name.to_string(), w.clone(), *d));
            if !(new && *w != name || swapped) {
                v.twice = least(v.twice, Some(*d));
            }
        }
        let mut links = self.now.reach(&v.links);
        links.retain(|l| !v.left.contains(&l.name));
        self.add(name, &links, v.twice);
    }

    /// The object at `depth` of `name` changes. With `lost`, it changes only in a
    /// copy, so `name` is out of date too.
    fn change(&mut self, name: &str, depth: i32, lost: bool, how: &str) {
        self.change_but(name, depth, lost, how, "");
    }

    fn change_but(&mut self, name: &str, depth: i32, lost: bool, how: &str, but: &str) {
        if depth > self.deepest(name).max(0) {
            return;
        }
        let owner = self.same.get(root(name)).cloned();
        if let Some(o) = &owner {
            let down = below(root(name), name).unwrap_or(0);
            self.change_but(&o.name, depth + down + o.off, lost, how, root(name));
        }
        let mut old: Vec<(String, i32)> = Vec::new();
        let mut hit: Vec<(String, i32)> = vec![(name.to_string(), depth)];
        for (n, links) in &self.now.links {
            let at = match (below(n, name), below(name, n)) {
                (Some(d), _) => depth + d,
                (None, Some(d)) if depth >= d => depth - d,
                _ => continue,
            };
            for l in links {
                if at >= l.min && at + l.off >= 0 {
                    old.push((l.name.clone(), at + l.off));
                }
            }
        }
        let how = &match self.now.twice.get(name) {
            Some(t) if depth >= *t => {
                old.push((name.to_string(), depth));
                format!("{how}, and it can hold one object twice")
            }
            _ => how.to_string(),
        };
        hit.extend(old.iter().cloned());
        for (n, d) in hit {
            if let Some((i, path)) = self.param(&n) {
                self.summary.changes.insert((i, path, d));
            }
        }
        if lost {
            old.push((name.to_string(), depth));
        }
        for (n, d) in old {
            let mine = root(&n) == but || owner.as_ref().is_some_and(|o| o.name == n);
            if mine || n.starts_with('\0') || d > self.deepest(&n) {
                continue;
            }
            let slot = self
                .now
                .old
                .entry(n)
                .or_insert_with(|| (d, how.to_string()));
            slot.0 = slot.0.min(d);
        }
    }

    /// The object that `e` gives, `depth` levels down, changes.
    fn change_value(&mut self, e: &'m Expr, depth: i32, lost: bool, how: &str) {
        match Self::place(e) {
            Some((n, d)) => self.change(&n, d + depth, lost, how),
            None => {
                let v = self.value(e);
                for l in v.links.iter().filter(|l| depth >= l.min) {
                    self.change(&l.name, depth + l.off, true, how);
                }
            }
        }
    }

    // ---- expressions ----

    fn exprs(&mut self, all: Vec<Child<'m>>) {
        for c in all {
            match c {
                Child::Expr(e) => self.expr(e),
                Child::Stmt(s) => self.stmt(s),
            }
        }
    }

    /// Read what `e` reads, and do what it does.
    fn expr(&mut self, e: &'m Expr) {
        match e {
            Expr::Ident(n) => self.read(n, false),
            Expr::FieldAccess { obj, .. } => match Self::place(e) {
                Some((n, 0)) => self.read(&n, false),
                _ => self.expr(obj),
            },
            Expr::Len(v) => match Self::place(v) {
                Some((n, 0)) => self.read(&n, true),
                _ => self.expr(v),
            },
            Expr::Block(b) => {
                self.stmts(&b.stmts);
                self.expr(&b.trailing_return);
            }
            Expr::ListPop { list: c, .. }
            | Expr::DictPop { dict: c, .. }
            | Expr::DictSetDefault { dict: c, .. } => {
                self.exprs(expr_children(e));
                let method = match e {
                    Expr::DictSetDefault { .. } => "setdefault",
                    _ => "pop",
                };
                self.change_value(c, 0, false, &changed(c, method));
            }
            Expr::Call { callee, args } => {
                self.exprs(expr_children(e));
                let (key, args, own) = self.callee(callee, args);
                for outside in args.iter().skip(own) {
                    self.expr(outside);
                }
                let s = self.program.summaries.get(&key).cloned();
                self.call(&key, &s.unwrap_or_default(), &args, own);
            }
            Expr::MethodCall { obj, method, args } => {
                self.exprs(expr_children(e));
                if method == "push" {
                    self.change_value(obj, 0, false, &changed(obj, "append"));
                    if let (Some((n, d)), [x]) = (Self::place(obj), args.as_slice()) {
                        let v = self.value(x);
                        self.put(&n, d + 1, v, false);
                    }
                    return;
                }
                let args: Vec<&Expr> = std::iter::once(&**obj).chain(args).collect();
                self.call(method, &self.program.method(method), &args, usize::MAX);
            }
            Expr::Map { list, lambda }
            | Expr::Filter { list, lambda }
            | Expr::Sorted {
                list,
                key: Some(lambda),
                ..
            }
            | Expr::ListMinMax {
                list,
                key: Some(lambda),
                ..
            } => {
                self.expr(list);
                self.bind_item(lambda, list);
                self.expr(&lambda.body);
                if let Expr::ListMinMax {
                    default: Some(d), ..
                } = e
                {
                    self.expr(d);
                }
            }
            _ => self.exprs(expr_children(e)),
        }
    }

    fn bind_item(&mut self, k: &'m SortKey, list: &'m Expr) {
        let item = self.value(list).element();
        let names: Vec<&str> = k
            .param
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|p| !p.is_empty())
            .collect();
        for n in &names {
            let v = if names.len() > 1 {
                item.clone().element()
            } else {
                item.clone()
            };
            self.types.remove(*n);
            self.bind(n, None, v);
        }
    }

    /// What a call runs, all that it gets, and how many of these are in the call.
    fn callee(&self, callee: &str, args: &'m [Expr]) -> (String, Vec<&'m Expr>, usize) {
        match self.program.inner(&self.key, callee) {
            Some(i) => {
                let all = args.iter().chain(&i.outside).collect();
                (i.key.clone(), all, i.own)
            }
            None => (callee.to_string(), args.iter().collect(), usize::MAX),
        }
    }

    /// The callee gets a copy of each argument but `self`, and of none that it
    /// reads from outside: these start at `own`.
    fn call(&mut self, callee: &str, s: &Summary, args: &[&'m Expr], own: usize) {
        let name = callee.trim_end_matches("::__init__");
        let name = name.rsplit('/').next().unwrap_or(name);
        let method = !self.program.summaries.contains_key(callee);
        for (i, path, depth) in &s.changes {
            let Some(arg) = args.get(*i) else { continue };
            let how = format!("`{name}` changed what {} holds", shown(arg));
            let fields = path.matches('.').count() as i32;
            let real = *i == 0 && method || *i >= own;
            if let (true, Some((n, 0))) = (real, Self::place(arg)) {
                self.given_twice(&format!("{n}{path}"), *i, args, &how);
            }
            match Self::place(arg) {
                Some((n, 0)) => self.change(&format!("{n}{path}"), *depth, !real, &how),
                _ => self.change_value(strip(arg), depth + fields, !real, &how),
            }
        }
        if s.changes.is_empty() {
            return;
        }
        // Another argument is the same object: the callee has two copies of it.
        for (i, arg) in args.iter().enumerate() {
            if s.changes.iter().all(|(j, ..)| *j == i) {
                continue;
            }
            for l in self.value(arg).links {
                if l.min + l.off > self.deepest(&l.name) {
                    continue;
                }
                let hit = self.now.old.get(&l.name);
                if let Some((_, how)) = hit.filter(|(d, _)| *d >= l.min + l.off) {
                    let why = self.message(&l.name, how);
                    self.refuse(why);
                }
            }
        }
    }

    /// `n.both(n)`: the method changes `n`, and has a copy of it too.
    fn given_twice(&mut self, changed: &str, i: usize, args: &[&'m Expr], how: &str) {
        for (j, arg) in args.iter().enumerate() {
            let links = if j == i {
                Vec::new()
            } else {
                self.value(arg).links
            };
            let same = self.now.reach(&links).into_iter().find(|l| {
                l.min + l.off <= self.deepest(&l.name)
                    && (below(&l.name, changed).is_some() || below(changed, &l.name).is_some())
            });
            if let Some(l) = same {
                let why = self.message(&l.name, how);
                self.refuse(why);
            }
        }
    }

    fn value_of_call(&self, s: &Summary, args: &[&'m Expr]) -> Value {
        let mut all = Value::default();
        for (i, path, off, min) in &s.result {
            let Some(arg) = args.get(*i) else { continue };
            let fields = path.matches('.').count() as i32;
            for l in self.value(arg).links {
                let named = l.off == 0 && l.min == 0;
                let (name, down) = if named {
                    (format!("{}{path}", l.name), 0)
                } else {
                    (l.name, fields)
                };
                all.links.push(Link {
                    name,
                    off: off + down + l.off,
                    min: (*min).max(l.min - off - down).max(0),
                });
            }
        }
        all
    }

    /// What the value of `e` shares with the variables.
    fn value(&self, e: &'m Expr) -> Value {
        let both = |a: &'m Expr, b: &'m Expr| self.value(a).or(self.value(b));
        match e {
            Expr::Ident(n) => Value {
                twice: self.now.twice.get(n).copied(),
                ..Value::of(n.clone())
            },
            Expr::FieldAccess { obj, .. } => match Self::place(e) {
                Some((n, 0)) => Value::of(n),
                _ => self.value(obj).element(),
            },
            Expr::Clone(inner) => match &**inner {
                Expr::Clone(v) => self.value(v).shallow(),
                v => self.value(v),
            },
            Expr::Index { collection: c, .. }
            | Expr::DictGet { dict: c, .. }
            | Expr::DictGetOpt { dict: c, .. }
            | Expr::TupleIndex { tuple: c, .. } => self.value(c).element(),
            Expr::DictGetOr { dict, default, .. } | Expr::DictSetDefault { dict, default, .. } => {
                self.value(dict).element().or(self.value(default))
            }
            Expr::ListMinMax { list, default, .. } => {
                let v = self.value(list).element();
                match default {
                    Some(d) => v.or(self.value(d)),
                    None => v,
                }
            }
            // The object leaves the container, but not the other names.
            Expr::ListPop { list: c, .. } | Expr::DictPop { dict: c, .. } => {
                let mut v = self.value(c).element();
                let own = std::mem::take(&mut v.links);
                v.links = self.now.reach(&own);
                v.left = own.into_iter().map(|l| l.name).collect();
                v.left.retain(|n| !self.now.twice.contains_key(n));
                v.links.retain(|l| !v.left.contains(&l.name));
                match e {
                    Expr::DictPop {
                        default: Some(d), ..
                    } => v.or(self.value(d)),
                    _ => v,
                }
            }
            Expr::Slice { collection: v, .. }
            | Expr::Sorted { list: v, .. }
            | Expr::Reversed { list: v }
            | Expr::Filter { list: v, .. }
            | Expr::SetFromList { list: v }
            | Expr::SetToList { set: v }
            | Expr::DictView {
                dict: v,
                kind: DictViewKind::Values,
            } => self.value(v).shallow(),
            Expr::ListConcat { lhs, rhs } | Expr::SetOp { lhs, rhs, .. } => {
                both(lhs, rhs).shallow()
            }
            Expr::Repeat { seq, .. } => Value {
                twice: Some(1),
                ..self.value(seq).shallow()
            },
            Expr::ListLit(vs) | Expr::SetLit(vs) | Expr::TupleLit(vs) => {
                Value::holding(vs.iter().map(|v| self.value(v)))
            }
            Expr::DictLit(vs) => Value::holding(vs.iter().map(|(_, v)| self.value(v))),
            Expr::StructLit { fields, .. } => {
                Value::holding(fields.iter().map(|(_, v)| self.value(v)))
            }
            Expr::DictMerge { entries } => entries.iter().fold(Value::default(), |all, (k, v)| {
                all.or(match k {
                    Some(_) => self.value(v).inside(1),
                    None => self.value(v).shallow(),
                })
            }),
            Expr::DictView {
                dict: v,
                kind: DictViewKind::Items,
            }
            | Expr::Enumerate { list: v, .. } => self.value(v).pairs(),
            Expr::Zip { left, right } => self.value(left).pairs().or(self.value(right).pairs()),
            Expr::DictFromPairs { pairs } => {
                let mut v = self.value(pairs).element().element().inside(1);
                v.whole.clear();
                v
            }
            Expr::Map { lambda, .. } => {
                let mut v = self.value(&lambda.body).inside(1);
                if v.whole.iter().any(|(n, _)| *n != lambda.param) {
                    v.twice = least(v.twice, Some(1));
                }
                v.whole.clear();
                v
            }
            Expr::IfExpr {
                then_expr,
                else_expr,
                ..
            } => both(then_expr, else_expr),
            Expr::TryCatch { body, handler, .. } => both(body, handler),
            Expr::OptionExpr(Some(v)) | Expr::OptionUnwrap(v) => self.value(v),
            Expr::OptionTruthy { value, body, .. } => both(value, body),
            Expr::OptionOrDefault {
                value,
                body,
                default,
                ..
            } => both(value, body).or(self.value(default)),
            Expr::Block(b) => self.value(&b.trailing_return),
            Expr::Call { callee, args } => {
                let (key, args, _) = self.callee(callee, args);
                match self.program.summaries.get(&key) {
                    Some(s) => self.value_of_call(s, &args),
                    None => Value::default(),
                }
            }
            Expr::MethodCall { obj, method, args } => {
                let args: Vec<&Expr> = std::iter::once(&**obj).chain(args).collect();
                self.value_of_call(&self.program.method(method), &args)
            }
            _ => Value::default(),
        }
    }

    // ---- statements ----

    fn stmts(&mut self, all: &'m [Stmt]) {
        let swapped = swapped(all);
        for s in all {
            if self.now.ended {
                return;
            }
            match s {
                Stmt::IndexAssign {
                    list_name,
                    indices,
                    value: Expr::Ident(v),
                } if swapped.contains(&v.as_str()) => {
                    indices.iter().for_each(|i| self.expr(i));
                    self.store(
                        list_name,
                        indices.len() as i32,
                        &[(Value::of(v.clone()), true)],
                    );
                }
                _ => self.stmt(s),
            }
            if !self.now.ended {
                let now = &self.now;
                self.tries.iter_mut().for_each(|t| t.join(now));
            }
        }
    }

    /// `rows[0] += [4]` comes here as `rows[0] = rows[0] + [4]`, but it changes
    /// the list that is there.
    fn grow(&mut self, target: &str, depth: i32, value: &'m Expr) {
        if let Expr::ListConcat { lhs, .. } | Expr::SetOp { lhs, .. } = value {
            let (n, d) = Self::written(target);
            if Self::place(lhs) == Some((n.clone(), d + depth)) {
                self.change(&n, d + depth, false, &self.was_changed(target));
            }
        }
    }

    fn was_changed(&self, target: &str) -> String {
        match &self.by {
            Some(by) => format!("`{target}` was changed by {by}"),
            None => format!("`{target}` was changed"),
        }
    }

    /// `target` gets the values `depth` levels down.
    fn store(&mut self, target: &str, depth: i32, values: &[(Value, bool)]) {
        let (n, d) = Self::written(target);
        self.change(&n, d + depth - 1, false, &self.was_changed(target));
        for (v, swapped) in values {
            self.put(&n, d + depth, v.clone(), *swapped);
        }
    }

    fn stmt(&mut self, s: &'m Stmt) {
        self.by = by(s);
        match s {
            Stmt::Return(e) => {
                self.give_back(e);
                self.now.ended = true;
            }
            Stmt::Raise { message } => {
                self.expr(message);
                self.now.ended = true;
            }
            Stmt::Break => {
                self.breaks.push(self.now.clone());
                self.now.ended = true;
            }
            Stmt::Continue => {
                self.continues.push(self.now.clone());
                self.now.ended = true;
            }
            Stmt::Let {
                name, ty, value, ..
            } => {
                self.expr(value);
                let v = self.value(value);
                self.bind(name, Some(ty), v);
            }
            Stmt::Assign { name, value } => {
                self.expr(value);
                let v = self.value(value);
                self.bind(name, None, v);
            }
            Stmt::LetTuple { names, value, .. } => {
                self.expr(value);
                let parts: Vec<Value> = match value {
                    Expr::TupleLit(es) if es.len() == names.len() => {
                        es.iter().map(|e| self.value(e)).collect()
                    }
                    _ => vec![self.value(value).element(); names.len()],
                };
                // All at once: `a, b = b, a`.
                for (i, v) in parts.into_iter().enumerate() {
                    self.bind(&format!("\0{i}"), None, v);
                }
                for (i, n) in names.iter().enumerate() {
                    self.bind(n, None, Value::of(format!("\0{i}")));
                }
                for i in 0..names.len() {
                    self.now.rebind(&format!("\0{i}"), false);
                }
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.expr(cond);
                let before = self.now.clone();
                self.stmts(then_body);
                let then = std::mem::replace(&mut self.now, before);
                self.stmts(else_body);
                self.now.join(&then);
            }
            Stmt::While { cond, body } => {
                let forever = matches!(cond, Expr::LitBool(true));
                self.repeat(!forever, |w| w.expr(cond), body);
            }
            Stmt::ForRange {
                start, stop, body, ..
            } => {
                self.expr(start);
                self.expr(stop);
                self.repeat(true, |_| {}, body);
            }
            Stmt::ForEach {
                var,
                iter,
                elem_ty,
                body,
                over_keys,
                mutate_elems,
                ..
            } => {
                self.expr(iter);
                let same = Self::place(iter).filter(|_| *mutate_elems);
                self.repeat(
                    true,
                    |w| {
                        let v = match over_keys {
                            true => Value::default(),
                            false => w.value(iter).element(),
                        };
                        w.bind(var, Some(elem_ty), v);
                        if let Some((name, d)) = &same {
                            let l = Link {
                                name: name.clone(),
                                off: d + 1,
                                min: 0,
                            };
                            w.same.insert(var.clone(), l);
                        }
                    },
                    body,
                );
                self.same.remove(var);
            }
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                body,
            } => {
                self.expr(iter);
                if let PairIterKind::Zip(other) = kind {
                    self.expr(other);
                }
                self.repeat(
                    true,
                    |w| {
                        let item = w.value(iter).element();
                        let (a, b) = match kind {
                            PairIterKind::Enumerate { .. } => (Value::default(), item),
                            PairIterKind::Zip(other) => (item, w.value(other).element()),
                            PairIterKind::Pairs => (item.clone().element(), item.element()),
                        };
                        w.types.remove(first);
                        w.types.remove(second);
                        w.bind(first, None, a);
                        w.bind(second, None, b);
                    },
                    body,
                );
            }
            Stmt::ForEachZip3 {
                first,
                second,
                third,
                iter1,
                iter2,
                iter3,
                body,
            } => {
                let all = [(first, iter1), (second, iter2), (third, iter3)];
                all.iter().for_each(|(_, i)| self.expr(i));
                self.repeat(
                    true,
                    |w| {
                        for (n, i) in all {
                            let v = w.value(i).element();
                            w.types.remove(n);
                            w.bind(n, None, v);
                        }
                    },
                    body,
                );
            }
            Stmt::TryCatch {
                body,
                handler,
                extra_handlers,
                finally,
                ..
            } => {
                self.tries.push(self.now.clone());
                self.stmts(body);
                let inside = self.tries.pop().unwrap_or_default();
                let mut after = self.now.clone();
                let mut all = inside.clone();
                all.join(&after);
                let handlers =
                    std::iter::once(handler).chain(extra_handlers.iter().map(|h| &h.body));
                for h in handlers {
                    self.now = inside.clone();
                    self.stmts(h);
                    all.join(&self.now);
                    after.join(&self.now);
                }
                if !finally.is_empty() {
                    let ended = after.ended;
                    self.now = all;
                    self.stmts(finally);
                    self.now.ended |= ended;
                } else {
                    self.now = after;
                }
            }
            // A nested function is one more function: see `Inner`.
            Stmt::NestedFn { .. } | Stmt::ClosureLet { .. } => {}
            Stmt::IndexAssign {
                list_name,
                indices,
                value,
            } => {
                self.exprs(stmt_children(s));
                let v = self.value(value);
                let depth = indices.len() as i32;
                self.grow(list_name, depth, value);
                self.store(list_name, depth, &[(v, false)]);
            }
            Stmt::NestedSubscriptAssign { base, steps, value } => {
                self.exprs(stmt_children(s));
                let v = self.value(value);
                self.store(base, steps.len() as i32, &[(v, false)]);
            }
            Stmt::FieldIndexAssign {
                obj,
                field,
                steps,
                value,
            } => {
                self.exprs(stmt_children(s));
                let v = self.value(value);
                self.store(&format!("{obj}.{field}"), steps.len() as i32, &[(v, false)]);
            }
            Stmt::FieldAssign { obj, field, value } => {
                self.exprs(stmt_children(s));
                let v = self.value(value);
                let (n, d) = Self::written(obj);
                self.grow(&format!("{obj}.{field}"), 0, value);
                self.change(&n, d, false, &format!("`{obj}.{field}` was changed"));
                if d == 0 {
                    self.bind(&format!("{n}.{field}"), None, v);
                } else {
                    self.put(&n, d + 1, v, false);
                }
            }
            Stmt::DictSet {
                dict_name, value, ..
            } => {
                self.exprs(stmt_children(s));
                let v = self.value(value);
                self.grow(dict_name, 1, value);
                self.store(dict_name, 1, &[(v, false)]);
            }
            Stmt::ListAppend {
                list_name: n,
                elem: v,
            }
            | Stmt::SetAdd {
                set_name: n,
                elem: v,
            }
            | Stmt::ListInsert {
                list_name: n,
                elem: v,
                ..
            } => {
                self.exprs(stmt_children(s));
                let v = self.value(v);
                self.store(n, 1, &[(v, false)]);
            }
            Stmt::IndexAppend { base, elem, .. } => {
                self.exprs(stmt_children(s));
                let v = self.value(elem);
                self.store(base, 2, &[(v, false)]);
            }
            Stmt::DictSetdefaultAppend {
                dict,
                default,
                elem,
                ..
            } => {
                self.exprs(stmt_children(s));
                let (d, v) = (self.value(default), self.value(elem));
                self.store(dict, 1, &[(d, false)]);
                self.store(dict, 2, &[(v, false)]);
            }
            Stmt::ListExtend {
                list_name: n,
                other,
            }
            | Stmt::DictUpdate {
                dict_name: n,
                other,
            } => {
                self.exprs(stmt_children(s));
                let v = self.value(other).element();
                self.store(n, 1, &[(v, false)]);
            }
            Stmt::DelItem { name: n, .. }
            | Stmt::SetRemove { set_name: n, .. }
            | Stmt::ListMutate { list_name: n, .. }
            | Stmt::ListRemoveValue { list_name: n, .. } => {
                self.exprs(stmt_children(s));
                self.store(n, 1, &[]);
            }
            _ => self.exprs(stmt_children(s)),
        }
    }

    /// Run a loop until nothing changes. `head` runs before each round.
    fn repeat(&mut self, may_stop: bool, head: impl Fn(&mut Self), body: &'m [Stmt]) {
        let breaks = std::mem::take(&mut self.breaks);
        let continues = std::mem::take(&mut self.continues);
        let mut top = self.now.clone();
        loop {
            self.now = top.clone();
            head(self);
            self.stmts(body);
            let mut next = top.clone();
            next.join(&self.now);
            for c in std::mem::take(&mut self.continues) {
                next.join(&c);
            }
            if next == top {
                break;
            }
            top = next;
        }
        self.now = top;
        self.now.ended = !may_stop;
        for b in std::mem::replace(&mut self.breaks, breaks) {
            self.now.join(&b);
        }
        self.continues = continues;
    }
}

/// The thing that a method in an expression changes, and the method.
fn changed(e: &Expr, method: &str) -> String {
    format!("{} was changed by `.{method}(...)`", shown(e))
}

/// The text of a statement that changes an object. `None` where the source can
/// have more than one form of it, or where the target says it all.
fn by(s: &Stmt) -> Option<String> {
    Some(match s {
        Stmt::ListAppend { list_name: n, .. } => format!("`{n}.append(...)`"),
        Stmt::SetAdd { set_name: n, .. } => format!("`{n}.add(...)`"),
        Stmt::ListInsert { list_name: n, .. } => format!("`{n}.insert(...)`"),
        Stmt::IndexAppend { base, .. } => format!("`{base}[...].append(...)`"),
        Stmt::DictSetdefaultAppend { dict, .. } => {
            format!("`{dict}.setdefault(...).append(...)`")
        }
        Stmt::ListExtend { list_name: n, .. } => format!("`{n}.extend(...)` or `{n} += ...`"),
        Stmt::DictUpdate { dict_name: n, .. } => format!("`{n}.update(...)` or `{n} |= ...`"),
        Stmt::DelItem { name: n, .. } => format!("`del {n}[...]`"),
        Stmt::SetRemove {
            set_name: n,
            error_if_absent,
            ..
        } => format!(
            "`{n}.{}(...)`",
            if *error_if_absent {
                "remove"
            } else {
                "discard"
            }
        ),
        Stmt::ListMutate {
            list_name: n, op, ..
        } => match op {
            ListMutateOp::Sort | ListMutateOp::SortDesc => format!("`{n}.sort(...)`"),
            ListMutateOp::Reverse => format!("`{n}.reverse()`"),
            ListMutateOp::Clear => format!("`{n}.clear()`"),
        },
        Stmt::ListRemoveValue { list_name: n, .. } => format!("`{n}.remove(...)`"),
        _ => return None,
    })
}

fn strip(e: &Expr) -> &Expr {
    match e {
        Expr::Clone(inner) if !matches!(**inner, Expr::Clone(_)) => strip(inner),
        _ => e,
    }
}

fn shown(e: &Expr) -> String {
    fn text(e: &Expr) -> Option<String> {
        Some(match e {
            Expr::Ident(n) => n.clone(),
            Expr::LitInt(n) => n.to_string(),
            Expr::LitStr(s) => format!("{s:?}"),
            Expr::FieldAccess { obj, field } => format!("{}.{field}", text(obj)?),
            Expr::Index {
                collection: c,
                index: i,
            }
            | Expr::DictGet { dict: c, key: i } => {
                format!("{}[{}]", text(c)?, text(i).unwrap_or("…".into()))
            }
            Expr::Clone(v) => text(v)?,
            _ => return None,
        })
    }
    text(e).map_or("its argument".to_string(), |t| format!("`{t}`"))
}

/// The helper names of `a[i], a[j] = a[j], a[i]`: the same elements in another
/// order, so no element is there twice.
fn swapped(all: &[Stmt]) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, s) in all.iter().enumerate() {
        let from = |s: &'_ Stmt| matches!(s, Stmt::Let { name, value: Expr::Index { .. }, .. } if name.starts_with("__unpack"));
        if !from(s) || at > 0 && from(&all[at - 1]) {
            continue;
        }
        let n = all[at..].iter().take_while(|s| from(s)).count();
        let mut taken: Vec<(&str, &str, &Expr)> = Vec::new();
        for s in &all[at..at + n] {
            if let Stmt::Let {
                name,
                value: Expr::Index { collection, index },
                ..
            } = s
            {
                if let Expr::Ident(c) = &**collection {
                    taken.push((name, c, index));
                }
            }
        }
        let mut given: Vec<(&str, &Expr)> = Vec::new();
        for s in all[at + n..].iter().take(n) {
            if let Stmt::IndexAssign {
                list_name, indices, ..
            } = s
            {
                if let [i] = indices.as_slice() {
                    given.push((list_name, i));
                }
            }
        }
        let same = taken.len() == n
            && given.len() == n
            && taken.iter().all(|(_, c, i)| given.contains(&(*c, *i)))
            && given
                .iter()
                .all(|(c, i)| taken.iter().any(|(_, d, j)| c == d && *i == *j));
        if same {
            found.extend(taken.iter().map(|(t, ..)| *t));
        }
    }
    found
}
