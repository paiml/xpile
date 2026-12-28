//! An int in a place typed `float`: refused when its text can be seen.
//!
//! Python does not convert: after `def f(x: float)`, `f(3)` has the int 3, and
//! `print` shows `3`. A place has one number type in the output, so the lowering
//! writes `3.0` there, and the text would differ. The value is the same, so all
//! other uses agree with CPython.
//!
//! This pass follows each such int through variables, parameters, results, fields
//! and containers until nothing changes. It does not follow the order of the
//! statements, so it may refuse a program that is right, but it names the int.

use crate::FrontendError;
use std::collections::{HashMap, HashSet};
use xpile_meta_hir::{
    expr_children, expr_children_mut, stmt_children, stmt_children_mut, BinOp, Block, Child,
    ChildMut, Expr, FloatOp, Function, Item, Module, NumBuiltinOp, PairIterKind, SortKey, Stmt,
    Type, UnOp,
};

/// The int literal `n` in a place typed `float`. Only this pass sees the mark:
/// a cast is never from a `str` and from a float.
pub(crate) fn literal(n: i64) -> Expr {
    Expr::NumCast {
        value: Box::new(Expr::LitInt(n)),
        to_float: true,
        from_str: true,
        from_float: true,
    }
}

fn marked(e: &Expr) -> Option<i64> {
    match e {
        Expr::NumCast {
            value,
            to_float: true,
            from_str: true,
            from_float: true,
        } => match **value {
            Expr::LitInt(n) => Some(n),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn check(module: &mut Module) -> Result<(), FrontendError> {
    let refused = Flow::of(module).refused();
    if refused.is_none() {
        guard_sums(module);
    }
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

/// `sum(xs)` of no floats is the int `0`. Where that can reach a text, the output
/// stops if `xs` is empty: it would show `0.0`.
fn guard_sums(module: &mut Module) {
    let mut sums = 0;
    each_sum(module, &mut |_| sums += 1);
    for i in 0..sums {
        // Say that this one is an int, and look if a text shows it.
        at_sum(module, i, |sum| Expr::NumCast {
            value: Box::new(sum),
            to_float: true,
            from_str: false,
            from_float: false,
        });
        let shown = Flow::of(module).refused().is_some();
        each_expr(module, &mut |e| {
            if let Expr::NumCast { value, .. } = e {
                if is_float_sum(value) {
                    let sum = std::mem::replace(&mut **value, Expr::Unit);
                    *e = if shown { guarded(sum) } else { sum };
                }
            }
        });
    }
}

fn is_float_sum(e: &Expr) -> bool {
    matches!(
        e,
        Expr::Sum {
            of_float: true,
            start: None,
            ..
        }
    )
}

fn at_sum(module: &mut Module, wanted: usize, change: impl Fn(Expr) -> Expr) {
    let mut i = 0;
    each_sum(module, &mut |e| {
        if i == wanted {
            *e = change(std::mem::replace(e, Expr::Unit));
        }
        i += 1;
    });
}

fn each_sum(module: &mut Module, f: &mut impl FnMut(&mut Expr)) {
    each_expr(module, &mut |e| {
        if is_float_sum(e) {
            f(e);
        }
    });
}

/// Every expression, the parts before the whole.
fn each_expr(module: &mut Module, f: &mut impl FnMut(&mut Expr)) {
    fn child(c: ChildMut, f: &mut impl FnMut(&mut Expr)) {
        match c {
            ChildMut::Expr(e) => {
                expr_children_mut(e).into_iter().for_each(|c| child(c, f));
                f(e);
            }
            ChildMut::Stmt(s) => stmt_children_mut(s).into_iter().for_each(|c| child(c, f)),
        }
    }
    let mut block = |b: &mut Block| {
        let stmts = b.stmts.iter_mut().map(ChildMut::Stmt);
        let parts = stmts.chain([ChildMut::Expr(&mut b.trailing_return)]);
        parts.for_each(|c| child(c, f));
    };
    for item in &mut module.items {
        match item {
            Item::Function(f) => block(&mut f.body),
            Item::Struct { methods, .. } => methods.iter_mut().for_each(|m| block(&mut m.body)),
            Item::Const { .. } | Item::Enum { .. } => {}
        }
    }
}

fn guarded(sum: Expr) -> Expr {
    fn is_place(e: &Expr) -> bool {
        match e {
            Expr::Ident(_) => true,
            Expr::FieldAccess { obj, .. } => is_place(obj),
            _ => false,
        }
    }
    let Expr::Sum {
        list,
        of_float,
        start,
    } = sum
    else {
        return sum;
    };
    let mut stmts = Vec::new();
    let list = if is_place(&list) {
        list
    } else {
        let name = "__summed".to_string();
        stmts.push(Stmt::Let {
            name: name.clone(),
            ty: Type::List(Box::new(Type::F64)),
            value: *list,
            mutable: false,
        });
        Box::new(Expr::Ident(name))
    };
    stmts.push(Stmt::Assert {
        cond: Expr::BinOp {
            op: BinOp::Gt,
            lhs: Box::new(Expr::Len(list.clone())),
            rhs: Box::new(Expr::LitInt(0)),
        },
        msg: Some(Expr::LitStr(
            "the sum of no floats is the int 0 in Python, and this program shows it as a float; write `sum(xs, 0.0)`".into(),
        )),
    });
    Expr::Block(Box::new(Block {
        stmts,
        trailing_return: Expr::Sum {
            list,
            of_float,
            start,
        },
    }))
}

fn unmark_block(b: &mut Block) {
    b.stmts.iter_mut().for_each(unmark_stmt);
    unmark(&mut b.trailing_return);
}

fn unmark(e: &mut Expr) {
    if let Some(n) = marked(e) {
        *e = Expr::LitFloat(n as f64);
        return;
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

/// Where the int came from, when a value may be an int in a place typed `float`.
type Int = Option<String>;

fn either(a: Int, b: Int) -> Int {
    a.or(b)
}

/// A place that holds values, by function: a variable, or a field of any class.
type Place = (String, String);

const FIELD: &str = "";

struct Flow<'m> {
    /// Functions, methods and nested functions, by the last part of the name.
    functions: HashMap<&'m str, Vec<Code<'m>>>,
    fields: HashMap<&'m str, HashSet<&'m str>>,
    ints: HashMap<Place, String>,
    results: HashMap<String, String>,
    changed: bool,
    scope: String,
    refused: Option<String>,
}

#[derive(Clone)]
struct Code<'m> {
    /// The function whose names it uses.
    scope: String,
    params: Vec<(&'m str, &'m Type)>,
}

fn is_negative(e: &Expr) -> bool {
    match e {
        Expr::LitInt(n) => *n < 0,
        Expr::NumCast { value, .. } => is_negative(value),
        Expr::UnOp { op, .. } => matches!(op, UnOp::Neg),
        _ => false,
    }
}

/// Can a value of this type hold a float?
fn may_hold_float(t: &Type) -> bool {
    match t {
        Type::I64 | Type::Bool | Type::Str | Type::BigInt => false,
        Type::List(t) | Type::Set(t) | Type::Optional(t) => may_hold_float(t),
        Type::Dict(_, t) => may_hold_float(t),
        Type::Tuple(ts) => ts.iter().any(may_hold_float),
        _ => true,
    }
}

/// Is a value of this type one object that a callee can change?
fn is_shared(t: &Type) -> bool {
    matches!(
        t,
        Type::List(_) | Type::Dict(_, _) | Type::Set(_) | Type::Struct(_)
    )
}

fn last(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

impl<'m> Flow<'m> {
    fn of(module: &'m Module) -> Self {
        let mut flow = Flow {
            functions: HashMap::new(),
            fields: HashMap::new(),
            ints: HashMap::new(),
            results: HashMap::new(),
            changed: true,
            scope: String::new(),
            refused: None,
        };
        let mut bodies: Vec<(String, &'m Function)> = Vec::new();
        for item in &module.items {
            match item {
                Item::Function(f) => bodies.push((f.name.clone(), f)),
                Item::Struct {
                    name,
                    fields,
                    methods,
                    ..
                } => {
                    let names = fields.iter().map(|(n, _)| n.as_str()).collect();
                    flow.fields.insert(name, names);
                    bodies.extend(methods.iter().map(|m| (format!("{name}::{}", m.name), m)));
                }
                Item::Const { .. } | Item::Enum { .. } => {}
            }
        }
        for (scope, f) in &bodies {
            let params = f.params.iter().map(|p| (p.name.as_str(), &p.ty)).collect();
            let code = Code {
                scope: scope.clone(),
                params,
            };
            flow.functions.entry(last(&f.name)).or_default().push(code);
        }
        // Each round adds a place or is the last one.
        while flow.changed && flow.refused.is_none() {
            flow.changed = false;
            for (scope, f) in &bodies {
                flow.scope = scope.clone();
                let result = flow.block(&f.body);
                flow.result(last(&f.name), result);
            }
        }
        flow
    }

    fn refused(self) -> Option<String> {
        self.refused
    }

    fn result(&mut self, name: &str, int: Int) {
        if let Some(why) = int {
            if !self.results.contains_key(name) {
                self.results.insert(name.to_string(), why);
                self.changed = true;
            }
        }
    }

    fn mark(&mut self, place: Place, int: Int) {
        if let Some(why) = int {
            if let std::collections::hash_map::Entry::Vacant(v) = self.ints.entry(place) {
                v.insert(why);
                self.changed = true;
            }
        }
    }

    fn set(&mut self, name: &str, int: Int) {
        self.mark((self.scope.clone(), name.to_string()), int);
    }

    fn get(&self, name: &str) -> Int {
        self.ints
            .get(&(self.scope.clone(), name.to_string()))
            .cloned()
    }

    /// A value goes into the place `rows`, `self.rows` or `a.b[i]`.
    fn put(&mut self, place: &str, int: Int) {
        let mut parts = place.split(['.', '[']);
        if let Some(root) = parts.next() {
            self.set(root, int.clone());
        }
        for field in parts {
            self.mark((FIELD.into(), field.to_string()), int.clone());
        }
    }

    fn field(&self, name: &str) -> Int {
        self.ints.get(&(FIELD.into(), name.to_string())).cloned()
    }

    fn any_field(&self, class: &str) -> Int {
        let fields = self.fields.get(class)?;
        fields.iter().find_map(|f| self.field(f))
    }

    fn block(&mut self, b: &'m Block) -> Int {
        self.stmts(&b.stmts);
        self.expr(&b.trailing_return)
    }

    fn stmts(&mut self, stmts: &'m [Stmt]) {
        stmts.iter().for_each(|s| self.stmt(s));
    }

    fn seen(&mut self, how: &str, int: Int) {
        if let (Some(why), None) = (int, &self.refused) {
            self.refused = Some(format!(
                "function `{}` {how} a value that can be {why} in a place typed `float` — Python keeps it an int and shows it without `.0`, but the output has one number type for one place",
                last(&self.scope)
            ));
        }
    }

    fn stmt(&mut self, s: &'m Stmt) {
        match s {
            Stmt::Return(e) => {
                let int = self.expr(e);
                let name = last(&self.scope).to_string();
                self.result(&name, int);
            }
            Stmt::Let {
                name, ty, value, ..
            } => {
                let int = self.expr(value);
                self.set(name, int.filter(|_| may_hold_float(ty)));
            }
            Stmt::Assign { name, value } => {
                let int = self.expr(value);
                self.put(name, int);
            }
            Stmt::ClosureLet { name, params, body } => {
                self.nested(name, params);
                let int = self.expr(body);
                self.result(name, int);
            }
            Stmt::NestedFn {
                name, params, body, ..
            } => {
                self.nested(name, params);
                let outer = self.scope.clone();
                self.stmts(&body.stmts);
                let int = self.expr(&body.trailing_return);
                self.scope = outer;
                self.result(name, int);
            }
            Stmt::LetTuple { names, value, .. } => match value {
                Expr::TupleLit(es) if es.len() == names.len() => {
                    for (n, e) in names.iter().zip(es) {
                        let int = self.expr(e);
                        self.set(n, int);
                    }
                }
                _ => {
                    let int = self.expr(value);
                    names.iter().for_each(|n| self.set(n, int.clone()));
                }
            },
            Stmt::Print { args, .. } => {
                for a in args {
                    let int = self.expr(a);
                    self.seen("prints", int);
                }
            }
            Stmt::ForEach {
                var,
                iter,
                elem_ty,
                body,
                ..
            } => {
                let int = self.expr(iter);
                self.set(var, int.filter(|_| may_hold_float(elem_ty)));
                self.stmts(body);
            }
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                body,
            } => {
                let int = self.expr(iter);
                match kind {
                    PairIterKind::Zip(other) => {
                        self.set(first, int);
                        let int = self.expr(other);
                        self.set(second, int);
                    }
                    // A counter, or a key: a float key is refused elsewhere.
                    PairIterKind::Enumerate { .. } | PairIterKind::Pairs => self.set(second, int),
                }
                self.stmts(body);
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
                for (name, iter) in [(first, iter1), (second, iter2), (third, iter3)] {
                    let int = self.expr(iter);
                    self.set(name, int);
                }
                self.stmts(body);
            }
            Stmt::FieldAssign { obj, field, value } => {
                let int = self.expr(value);
                self.mark((FIELD.into(), field.clone()), int.clone());
                self.put(obj, int);
            }
            Stmt::FieldIndexAssign {
                obj,
                field,
                steps,
                value,
            } => {
                steps.iter().for_each(|(e, _)| drop(self.expr(e)));
                let int = self.expr(value);
                self.mark((FIELD.into(), field.clone()), int.clone());
                self.put(obj, int);
            }
            Stmt::ListAppend {
                list_name: name, ..
            }
            | Stmt::ListExtend {
                list_name: name, ..
            }
            | Stmt::ListInsert {
                list_name: name, ..
            }
            | Stmt::IndexAssign {
                list_name: name, ..
            }
            | Stmt::DictSet {
                dict_name: name, ..
            }
            | Stmt::DictUpdate {
                dict_name: name, ..
            }
            | Stmt::DictSetdefaultAppend { dict: name, .. }
            | Stmt::IndexAppend { base: name, .. }
            | Stmt::NestedSubscriptAssign { base: name, .. }
            | Stmt::SetAdd { set_name: name, .. } => {
                let int = self.children(stmt_children(s));
                self.put(name, int);
            }
            _ => drop(self.children(stmt_children(s))),
        }
    }

    fn nested(&mut self, name: &'m str, params: &'m [(String, Type, bool)]) {
        let code = Code {
            scope: self.scope.clone(),
            params: params.iter().map(|(n, t, _)| (n.as_str(), t)).collect(),
        };
        let all = self.functions.entry(name).or_default();
        if !all.iter().any(|c| c.scope == code.scope) {
            all.push(code);
        }
    }

    fn children(&mut self, all: Vec<Child<'m>>) -> Int {
        let mut int = None;
        for c in all {
            match c {
                Child::Expr(e) => int = either(int, self.expr(e)),
                Child::Stmt(s) => self.stmt(s),
            }
        }
        int
    }

    fn lambda(&mut self, k: &'m SortKey, item: Int) -> Int {
        let parts = k.param.split(|c: char| !c.is_alphanumeric() && c != '_');
        for p in parts.filter(|p| !p.is_empty()) {
            self.set(p, item.clone());
        }
        self.expr(&k.body)
    }

    /// A call gives its arguments to the parameters. A list that the callee
    /// changes is the caller's list too.
    fn call(&mut self, callee: &str, args: &[&'m Expr]) -> Int {
        let ints: Vec<Int> = args.iter().map(|a| self.expr(a)).collect();
        let name = last(callee);
        for code in self.functions.get(name).cloned().unwrap_or_default() {
            // A constructor call does not name `self`.
            let skip = code.params.len().saturating_sub(args.len()).min(1);
            for ((param, ty), (arg, int)) in
                code.params.iter().skip(skip).zip(args.iter().zip(&ints))
            {
                if !may_hold_float(ty) {
                    continue;
                }
                let place = (code.scope.clone(), param.to_string());
                self.mark(place.clone(), int.clone());
                let back = self.ints.get(&place).cloned();
                match arg {
                    Expr::Ident(n) if is_shared(ty) => self.set(n, back),
                    Expr::FieldAccess { field, .. } if is_shared(ty) => {
                        self.mark((FIELD.into(), field.clone()), back);
                    }
                    _ => {}
                }
            }
        }
        let class = callee.split("::").next().unwrap_or(callee);
        either(self.results.get(name).cloned(), self.any_field(class))
    }

    /// The int that the value of `e` may be, or may hold, in a `float` place.
    fn expr(&mut self, e: &'m Expr) -> Int {
        if let Some(n) = marked(e) {
            return Some(format!("the int `{n}` (write `{n}.0`)"));
        }
        match e {
            Expr::Block(b) => self.block(b),
            Expr::Ident(n) => self.get(n),
            Expr::Call { callee, args } => self.call(callee, &args.iter().collect::<Vec<_>>()),
            Expr::MethodCall { obj, method, args } => {
                let all: Vec<&Expr> = std::iter::once(&**obj).chain(args).collect();
                self.call(method, &all)
            }
            Expr::StructLit { name, fields } => {
                for (f, v) in fields {
                    let int = self.expr(v);
                    self.mark((FIELD.into(), f.clone()), int);
                }
                self.any_field(name)
            }
            Expr::FieldAccess { obj, field } => {
                self.expr(obj);
                self.field(field)
            }
            Expr::NumCast {
                value,
                to_float,
                from_str,
                from_float,
            } => {
                self.expr(value);
                (*to_float && !*from_str && !*from_float).then(|| match **value {
                    Expr::LitInt(n) => format!("the int `{n}` (write `{n}.0`)"),
                    _ => "an int (convert it with `float(...)`)".to_string(),
                })
            }
            // An int and a float make a float. `/` always makes one.
            Expr::FloatBinOp { op, lhs, rhs } => {
                let (l, r) = (self.expr(lhs), self.expr(rhs));
                match op {
                    FloatOp::Add
                    | FloatOp::Sub
                    | FloatOp::Mul
                    | FloatOp::FloorDiv
                    | FloatOp::Mod => l.and(r),
                    // `2 ** -1` is a float.
                    FloatOp::Pow => l.and(r).filter(|_| !is_negative(rhs)),
                    FloatOp::Div
                    | FloatOp::TrueDiv
                    | FloatOp::Hypot
                    | FloatOp::Atan2
                    | FloatOp::Log => None,
                }
            }
            Expr::NumBuiltin { op, args, .. } => {
                let int = args.iter().fold(None, |i, a| either(i, self.expr(a)));
                int.filter(|_| {
                    matches!(
                        op,
                        NumBuiltinOp::Abs | NumBuiltinOp::Min | NumBuiltinOp::Max
                    )
                })
            }
            Expr::Sum { list, start, .. } => {
                let int = self.expr(list);
                match start {
                    Some(s) => int.and(self.expr(s)),
                    None => int,
                }
            }
            Expr::IfExpr {
                cond,
                then_expr,
                else_expr,
            } => {
                self.expr(cond);
                either(self.expr(then_expr), self.expr(else_expr))
            }
            Expr::Map { list, lambda } => {
                let item = self.expr(list);
                self.lambda(lambda, item)
            }
            Expr::Filter { list, lambda } => {
                let item = self.expr(list);
                self.lambda(lambda, item.clone());
                item
            }
            Expr::Sorted { list, key, .. } => {
                let item = self.expr(list);
                if let Some(k) = key {
                    self.lambda(k, item.clone());
                }
                item
            }
            Expr::ListMinMax {
                list, key, default, ..
            } => {
                let item = self.expr(list);
                if let Some(k) = key {
                    self.lambda(k, item.clone());
                }
                default.iter().fold(item, |i, d| either(i, self.expr(d)))
            }
            Expr::OptionTruthy { value, body, .. } => {
                let int = self.expr(value);
                self.set("__v", int);
                self.expr(body)
            }
            Expr::OptionOrDefault {
                value,
                body,
                default,
                ..
            } => {
                let int = self.expr(value);
                self.set("__v", int);
                either(self.expr(body), self.expr(default))
            }
            Expr::Index { collection, index } => {
                self.expr(index);
                self.expr(collection)
            }
            Expr::Slice { collection, .. } => {
                let int = self.expr(collection);
                self.children(expr_children(e));
                int
            }
            Expr::RoundToDigits { value, ndigits } => {
                self.expr(ndigits);
                self.expr(value)
            }
            Expr::DictSetDefault { dict, .. } => {
                let int = self.children(expr_children(e));
                if let Expr::Ident(n) = &**dict {
                    self.put(n, int.clone());
                }
                int
            }
            // The text of a value.
            Expr::ToStr { value, .. } | Expr::ReprStr { value } => {
                let int = self.expr(value);
                self.seen("makes text of", int);
                None
            }
            Expr::FormatSpec {
                value, rust_spec, ..
            }
            | Expr::SpaceSignStr { value, rust_spec } => {
                let int = self.expr(value);
                // `{x:.2f}` shows an int and a float in the same way.
                self.seen("makes text of", int.filter(|_| !rust_spec.contains('.')));
                None
            }
            Expr::FloatGroupedStr {
                value, precision, ..
            } => {
                let int = self.expr(value);
                self.seen("makes text of", int.filter(|_| precision.is_none()));
                None
            }
            // These hold what they are made of.
            Expr::ListLit(_)
            | Expr::SetLit(_)
            | Expr::TupleLit(_)
            | Expr::DictLit(_)
            | Expr::DictMerge { .. }
            | Expr::DictGet { .. }
            | Expr::DictGetOr { .. }
            | Expr::DictGetOpt { .. }
            | Expr::DictPop { .. }
            | Expr::DictView { .. }
            | Expr::DictFromPairs { .. }
            | Expr::SetOp { .. }
            | Expr::SetFromList { .. }
            | Expr::SetToList { .. }
            | Expr::ListConcat { .. }
            | Expr::ListPop { .. }
            | Expr::Repeat { .. }
            | Expr::Reversed { .. }
            | Expr::Enumerate { .. }
            | Expr::Zip { .. }
            | Expr::Clone(_)
            | Expr::OptionExpr(_)
            | Expr::OptionUnwrap(_)
            | Expr::TupleIndex { .. }
            | Expr::TryCatch { .. }
            | Expr::UnOp { .. } => self.children(expr_children(e)),
            // A bool, an int, a str or a float that was made here.
            _ => {
                self.children(expr_children(e));
                None
            }
        }
    }
}
