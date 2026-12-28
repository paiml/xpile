//! Last check on a lowered module: every name in scope, every call the right
//! shape, no `str` where a number must be.
//!
//! The lowering decides each construct on its own and trusts the names it meets.
//! When that trust is wrong the emitted Rust is rejected by rustc after xpile
//! has already exited 0. This pass walks the finished meta-HIR with the same
//! block scoping the backends emit and refuses what they cannot express.
//!
//! It reports only what is certain. A type it cannot prove is `None`, and `None`
//! never clashes.

use crate::FrontendError;
use std::collections::{HashMap, HashSet};
use xpile_meta_hir::{
    BinOp, Block, Expr, Function, Item, Module, PairIterKind, SortKey, Stmt, Type,
};

pub(crate) fn check(module: &Module) -> Result<(), FrontendError> {
    let mut globals = Globals::default();
    for item in &module.items {
        match item {
            Item::Function(f) => {
                globals.functions.insert(&f.name, f);
            }
            Item::Const { name, ty, .. } => {
                globals.consts.insert(name, ty);
            }
            Item::Struct { name, fields, .. } => {
                globals.types.insert(name);
                globals.fields.insert(name, fields);
            }
            Item::Enum { name, .. } => {
                globals.types.insert(name);
            }
        }
    }
    for b in &module.ffi_boundaries {
        globals.foreign.insert(&b.symbol);
    }
    for item in &module.items {
        match item {
            Item::Function(f) => Scope::new(&globals, &f.name).function(f)?,
            Item::Const { .. } | Item::Enum { .. } => {}
            Item::Struct {
                name,
                fields,
                methods,
                ..
            } => {
                let scope = Scope::new(&globals, name);
                for (_, ty) in fields {
                    scope.known_type(ty)?;
                }
                for m in methods {
                    Scope::new(&globals, &m.name).function(m)?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Globals<'m> {
    functions: HashMap<&'m str, &'m Function>,
    consts: HashMap<&'m str, &'m Type>,
    types: HashSet<&'m str>,
    fields: HashMap<&'m str, &'m [(String, Type)]>,
    /// Names from `from .sibling import f`: a foreign function of unknown shape.
    foreign: HashSet<&'m str>,
}

struct Scope<'m> {
    globals: &'m Globals<'m>,
    fn_name: &'m str,
    /// Names in scope, innermost last, with a type when it is declared.
    names: Vec<(&'m str, Option<&'m Type>)>,
}

type Checked = Result<(), FrontendError>;

impl<'m> Scope<'m> {
    fn new(globals: &'m Globals<'m>, fn_name: &'m str) -> Self {
        Scope {
            globals,
            fn_name,
            names: vec![("self", None)],
        }
    }

    fn refuse(&self, why: String) -> Checked {
        Err(FrontendError::Lower(format!(
            "function `{}`: {why}",
            self.fn_name
        )))
    }

    fn function(&mut self, f: &'m Function) -> Checked {
        for p in &f.params {
            self.known_type(&p.ty)?;
            self.names.push((&p.name, Some(&p.ty)));
        }
        self.known_type(&f.return_type)?;
        self.block(&f.body)
    }

    fn lookup(&self, name: &str) -> Option<Option<&'m Type>> {
        self.names
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, t)| *t)
    }

    fn known_type(&self, ty: &Type) -> Checked {
        match ty {
            Type::Struct(n)
                if !self.globals.types.contains(n.as_str())
                    && !self.globals.foreign.contains(n.as_str()) =>
            {
                self.refuse(format!(
                    "the annotation names the type `{n}`, but this module defines no class `{n}`"
                ))
            }
            Type::List(t) | Type::Set(t) | Type::Optional(t) => self.known_type(t),
            Type::Dict(k, v) => {
                self.known_type(k)?;
                self.known_type(v)
            }
            Type::Tuple(ts) => ts.iter().try_for_each(|t| self.known_type(t)),
            _ => Ok(()),
        }
    }

    /// The type of `e` when the IR states it.
    fn type_of(&self, e: &Expr) -> Option<Type> {
        match e {
            Expr::LitInt(_) | Expr::Len(_) => Some(Type::I64),
            Expr::LitFloat(_) | Expr::FloatBinOp { .. } => Some(Type::F64),
            Expr::LitBool(_)
            | Expr::DictContains { .. }
            | Expr::SetContains { .. }
            | Expr::ListContains { .. }
            | Expr::StrContains { .. }
            | Expr::IsNone { .. } => Some(Type::Bool),
            Expr::LitStr(_)
            | Expr::StrFormat { .. }
            | Expr::ToStr { .. }
            | Expr::ReprStr { .. }
            | Expr::Concat { .. } => Some(Type::Str),
            Expr::BinOp { op, .. } if is_comparison(*op) => Some(Type::Bool),
            Expr::BinOp { lhs, rhs, .. } => {
                let ints = [lhs, rhs].map(|e| self.type_of(e) == Some(Type::I64));
                (ints == [true, true]).then_some(Type::I64)
            }
            Expr::NumCast { to_float, .. } if *to_float => Some(Type::F64),
            Expr::NumCast { .. } => Some(Type::I64),
            Expr::Clone(inner) => self.type_of(inner),
            Expr::Ident(n) => match self.lookup(n) {
                Some(t) => t.cloned(),
                None => self.globals.consts.get(n.as_str()).map(|t| (*t).clone()),
            },
            Expr::Call { callee, .. } if self.lookup(callee).is_none() => self
                .globals
                .functions
                .get(callee.as_str())
                .map(|f| f.return_type.clone()),
            _ => None,
        }
    }

    fn clash(&self, want: &Type, e: &Expr) -> Option<&'static str> {
        let got = self.type_of(e)?;
        clashes(want, &got).then(|| python_name(&got))
    }

    /// `value` goes to a place of type `want`. Python keeps an int an int there;
    /// Rust has one number type for one place, and the lowering did not convert.
    fn number(&self, place: &str, want: &Type, value: &Expr) -> Checked {
        // The result type of a foreign function is known only later.
        if !self.globals.foreign.is_empty() {
            return Ok(());
        }
        match (want, value) {
            (Type::List(t) | Type::Set(t), Expr::ListLit(es) | Expr::SetLit(es)) => {
                return es.iter().try_for_each(|e| self.number(place, t, e));
            }
            (Type::Tuple(ts), Expr::TupleLit(es)) => {
                let mut pairs = ts.iter().zip(es);
                return pairs.try_for_each(|(t, e)| self.number(place, t, e));
            }
            (Type::Dict(_, t), Expr::DictLit(es)) => {
                return es.iter().try_for_each(|(_, e)| self.number(place, t, e));
            }
            _ => {}
        }
        let number = |t: &Type| matches!(t, Type::I64 | Type::F64 | Type::Bool);
        let leaf = |t: Type| match t {
            Type::List(t) => *t,
            t => t,
        };
        let Some(got) = self.type_of(value) else {
            return Ok(());
        };
        if matches!(want, Type::List(_)) != matches!(got, Type::List(_)) {
            return Ok(());
        }
        let (want, got) = (leaf(want.clone()), leaf(got));
        if want == got || !number(&want) || !number(&got) {
            return Ok(());
        }
        let hint = match (&want, value) {
            (Type::F64, Expr::LitInt(n)) => format!("write `{n}.0`"),
            (Type::I64, _) if got == Type::F64 => "start it with a float, such as `0.0`".into(),
            _ => format!("convert it with `{}(...)`", python_name(&want)),
        };
        self.refuse(format!(
            "{place} holds `{}` and is given a value of type `{}` — Python keeps both types there, but one place has one number type here; {hint}",
            python_name(&want),
            python_name(&got)
        ))
    }

    /// The declared type of what `name`, or the place `name.field`, holds.
    fn declared(&self, name: &str) -> Option<Type> {
        self.lookup(name).flatten().cloned()
    }

    fn element(&self, name: &str) -> Option<Type> {
        match self.declared(name)? {
            Type::List(t) | Type::Set(t) | Type::Dict(_, t) => Some(*t),
            _ => None,
        }
    }

    fn put(&self, name: &str, value: &Expr) -> Checked {
        match self.element(name) {
            Some(t) => self.number(&format!("`{name}`"), &t, value),
            None => Ok(()),
        }
    }

    fn field(&self, class: &str, field: &str, value: &Expr) -> Checked {
        let fields = self.globals.fields.get(class).copied().unwrap_or(&[]);
        match fields.iter().find(|(n, _)| n == field) {
            Some((_, t)) => self.number(&format!("the field `{class}.{field}`"), t, value),
            None => Ok(()),
        }
    }

    /// A key looked up in `dict`. Python's answer to a key of another type is
    /// "not there"; Rust's is a type error.
    fn key(&self, dict: &Expr, key: &Expr) -> Checked {
        let Some(Type::Dict(want, _)) = self.type_of(dict) else {
            return Ok(());
        };
        self.key_against(&want, key)
    }

    fn key_against(&self, want: &Type, key: &Expr) -> Checked {
        let scalar = |t: &Type| matches!(t, Type::I64 | Type::F64 | Type::Str | Type::Bool);
        match self.type_of(key) {
            Some(got) if *want != got && (scalar(want) && scalar(&got) || clashes(want, &got)) => {
                self.refuse(format!(
                    "a key of type `{}` can never be in a dict whose keys are `{}`",
                    python_name(&got),
                    python_name(want)
                ))
            }
            _ => Ok(()),
        }
    }

    fn block(&mut self, b: &'m Block) -> Checked {
        let mark = self.names.len();
        self.stmts(&b.stmts)?;
        self.expr(&b.trailing_return)?;
        self.names.truncate(mark);
        Ok(())
    }

    /// A Rust block: its bindings end with it.
    fn body(&mut self, bound: &[(&'m str, Option<&'m Type>)], stmts: &'m [Stmt]) -> Checked {
        let mark = self.names.len();
        self.names.extend_from_slice(bound);
        self.stmts(stmts)?;
        self.names.truncate(mark);
        Ok(())
    }

    fn stmts(&mut self, stmts: &'m [Stmt]) -> Checked {
        stmts.iter().try_for_each(|s| self.stmt(s))
    }

    fn exprs<'a>(&mut self, es: impl IntoIterator<Item = &'a Expr>) -> Checked
    where
        'm: 'a,
        'a: 'm,
    {
        es.into_iter().try_for_each(|e| self.expr(e))
    }

    /// `name` must be a variable in scope.
    fn variable(&self, name: &str) -> Checked {
        // `self.rows[i].append(v)` names the place `self.rows`.
        let name = name.split('.').next().unwrap_or(name);
        if self.lookup(name).is_some()
            || self.globals.consts.contains_key(name)
            || self.globals.foreign.contains(name)
        {
            return Ok(());
        }
        if self.globals.functions.contains_key(name) {
            return self.refuse(format!(
                "`{name}` is a function used as a value — only a direct call, or a `key=`/`map`/`filter` argument, is supported"
            ));
        }
        self.refuse(format!(
            "the name `{name}` is not defined here — it has no binding that is visible at this point"
        ))
    }

    fn stmt(&mut self, s: &'m Stmt) -> Checked {
        match s {
            Stmt::Return(e) | Stmt::Raise { message: e } | Stmt::SideEffectCall { call: e } => {
                self.expr(e)
            }
            Stmt::Let {
                name, ty, value, ..
            } => {
                self.expr(value)?;
                self.known_type(ty)?;
                self.assignable(name, ty, value)?;
                self.names.push((name, Some(ty)));
                Ok(())
            }
            Stmt::Assign { name, value } => {
                self.expr(value)?;
                self.variable(name)?;
                match self.lookup(name) {
                    Some(Some(ty)) => self.assignable(name, ty, value),
                    _ => Ok(()),
                }
            }
            Stmt::ClosureLet { name, params, body } => {
                let mark = self.names.len();
                self.names
                    .extend(params.iter().map(|(p, t, _)| (p.as_str(), Some(t))));
                self.expr(body)?;
                self.names.truncate(mark);
                self.names.push((name, None));
                Ok(())
            }
            Stmt::NestedFn {
                name, params, body, ..
            } => {
                self.names.push((name, None));
                let mark = self.names.len();
                self.names
                    .extend(params.iter().map(|(p, t, _)| (p.as_str(), Some(t))));
                self.block(body)?;
                self.names.truncate(mark);
                Ok(())
            }
            Stmt::LetTuple { names, value, .. } => {
                self.expr(value)?;
                self.names
                    .extend(names.iter().map(|n| (n.as_str(), None::<&Type>)));
                Ok(())
            }
            Stmt::While { cond, body } => {
                self.expr(cond)?;
                self.body(&[], body)
            }
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => {
                self.expr(cond)?;
                self.body(&[], then_body)?;
                self.body(&[], else_body)
            }
            Stmt::TryCatch {
                body,
                handler,
                bound_name,
                extra_handlers,
                finally,
                ..
            } => {
                self.body(&[], body)?;
                self.handler(bound_name, handler)?;
                for h in extra_handlers {
                    self.handler(&h.bound_name, &h.body)?;
                }
                self.body(&[], finally)
            }
            Stmt::ForRange {
                var,
                ty,
                start,
                stop,
                declares,
                body,
                ..
            } => {
                self.exprs([start, stop])?;
                // As in Python, the variable is still there after the loop.
                if *declares {
                    self.names.push((var, Some(ty)));
                }
                self.variable(var)?;
                self.body(&[], body)
            }
            Stmt::Continue | Stmt::Break => Ok(()),
            Stmt::Print { args, .. } => self.exprs(args),
            Stmt::FileWrite { path, content, .. } => self.exprs([path, content]),
            Stmt::ForEach {
                var,
                iter,
                elem_ty,
                body,
                ..
            } => {
                self.expr(iter)?;
                self.body(&[(var, Some(elem_ty))], body)
            }
            Stmt::ForEachPair {
                first,
                second,
                iter,
                kind,
                body,
            } => {
                self.expr(iter)?;
                if let PairIterKind::Zip(other) = kind {
                    self.expr(other)?;
                }
                self.body(&[(first, None), (second, None)], body)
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
                self.exprs([iter1, iter2, iter3])?;
                self.body(&[(first, None), (second, None), (third, None)], body)
            }
            Stmt::ListAppend {
                list_name: name,
                elem: e,
            }
            | Stmt::SetAdd {
                set_name: name,
                elem: e,
            } => {
                self.variable(name)?;
                self.expr(e)?;
                self.put(name, e)
            }
            Stmt::ListExtend {
                list_name: name,
                other: e,
            }
            | Stmt::DictUpdate {
                dict_name: name,
                other: e,
            } => {
                self.variable(name)?;
                self.expr(e)?;
                match self.declared(name) {
                    Some(t) => self.number(&format!("`{name}`"), &t, e),
                    None => Ok(()),
                }
            }
            Stmt::FieldAssign { obj, field, value } => {
                self.variable(obj)?;
                self.expr(value)?;
                match self.declared(obj) {
                    Some(Type::Struct(class)) => self.field(&class, field, value),
                    _ => Ok(()),
                }
            }
            Stmt::SetRemove {
                set_name: name,
                elem: e,
                ..
            }
            | Stmt::ListRemoveValue {
                list_name: name,
                value: e,
            } => {
                self.variable(name)?;
                self.expr(e)
            }
            Stmt::ListMutate { list_name, .. } => self.variable(list_name),
            Stmt::ListInsert {
                list_name,
                index,
                elem,
            } => {
                self.variable(list_name)?;
                self.exprs([index, elem])?;
                self.put(list_name, elem)
            }
            Stmt::IndexAssign {
                list_name,
                indices,
                value,
            } => {
                self.variable(list_name)?;
                self.exprs(indices)?;
                self.expr(value)?;
                match indices.len() {
                    1 => self.put(list_name, value),
                    _ => Ok(()),
                }
            }
            Stmt::DictSet {
                dict_name,
                key,
                value,
            } => {
                self.variable(dict_name)?;
                self.exprs([key, value])?;
                self.put(dict_name, value)
            }
            Stmt::IndexAppend {
                base, index, elem, ..
            } => {
                self.variable(base)?;
                self.exprs([index, elem])
            }
            Stmt::DictSetdefaultAppend {
                dict,
                key,
                default,
                elem,
            } => {
                self.variable(dict)?;
                self.exprs([key, default, elem])
            }
            Stmt::NestedSubscriptAssign {
                base: name,
                steps,
                value,
            }
            | Stmt::FieldIndexAssign {
                obj: name,
                steps,
                value,
                ..
            } => {
                self.variable(name)?;
                self.exprs(steps.iter().map(|(i, _)| i))?;
                self.expr(value)
            }
            Stmt::DelItem { name, key, is_dict } => {
                self.variable(name)?;
                self.expr(key)?;
                match self.lookup(name) {
                    Some(Some(Type::Dict(want, _))) if *is_dict => self.key_against(want, key),
                    _ => Ok(()),
                }
            }
            Stmt::Assert { cond, msg } => {
                self.expr(cond)?;
                self.exprs(msg)
            }
            // The shell domain has its own names (`$VAR`) and its own backend.
            Stmt::Cmd { args, .. } => self.exprs(args),
            Stmt::Pipeline { .. }
            | Stmt::ShellAssign { .. }
            | Stmt::ShellLoop { .. }
            | Stmt::ShellIf { .. }
            | Stmt::ShellCase { .. } => Ok(()),
        }
    }

    fn handler(&mut self, bound: &'m Option<String>, body: &'m [Stmt]) -> Checked {
        match bound {
            Some(n) => self.body(&[(n, None)], body),
            None => self.body(&[], body),
        }
    }

    fn assignable(&self, name: &str, ty: &Type, value: &Expr) -> Checked {
        match self.clash(ty, value) {
            Some(got) => self.refuse(format!(
                "`{name}` has type `{}` and is then given a value of type `{got}` — a variable keeps one type here; use a second name",
                python_name(ty)
            )),
            None => self.number(&format!("`{name}`"), ty, value),
        }
    }

    fn sort_key(&mut self, k: &'m SortKey) -> Checked {
        let mark = self.names.len();
        // The parameter may be a pattern: `(k, v)`.
        let parts = k.param.split(|c: char| !c.is_alphanumeric() && c != '_');
        self.names
            .extend(parts.filter(|p| !p.is_empty()).map(|p| (p, None)));
        self.expr(&k.body)?;
        self.names.truncate(mark);
        Ok(())
    }

    fn call(&mut self, callee: &str, args: &'m [Expr]) -> Checked {
        self.exprs(args)?;
        if self.lookup(callee).is_some() || self.globals.foreign.contains(callee) {
            return Ok(());
        }
        // `Counter::__init__` is the constructor of a class of this module.
        let class = callee.split_once("::").map(|c| c.0);
        if class.is_some_and(|c| self.globals.types.contains(c)) {
            return Ok(());
        }
        let Some(f) = self.globals.functions.get(callee) else {
            return self.refuse(format!(
                "calls `{callee}(...)`, which this module does not define and xpile does not support as a builtin"
            ));
        };
        if f.params.len() != args.len() {
            return self.refuse(format!(
                "calls `{callee}` with {} argument(s), but it takes {}",
                args.len(),
                f.params.len()
            ));
        }
        for (p, a) in f.params.iter().zip(args) {
            if let Some(got) = self.clash(&p.ty, a) {
                return self.refuse(format!(
                    "passes a value of type `{got}` to `{callee}` for `{}`, which is `{}`",
                    p.name,
                    python_name(&p.ty)
                ));
            }
            self.number(
                &format!("the parameter `{}` of `{callee}`", p.name),
                &p.ty,
                a,
            )?;
        }
        Ok(())
    }

    fn expr(&mut self, e: &'m Expr) -> Checked {
        match e {
            Expr::Ident(name) => self.variable(name),
            Expr::Call { callee, args } => self.call(callee, args),
            Expr::Unit
            | Expr::LitInt(_)
            | Expr::LitFloat(_)
            | Expr::LitBool(_)
            | Expr::LitStr(_)
            | Expr::QuotedString { .. }
            | Expr::ShellVar(_)
            | Expr::ShellSpecial(_)
            | Expr::EnumVariant { .. }
            | Expr::CommandSubstitution(_) => Ok(()),
            Expr::Block(b) => self.block(b),
            Expr::BinOp { op, lhs, rhs } => {
                self.exprs([&**lhs, &**rhs])?;
                if matches!(op, BinOp::And | BinOp::Or) {
                    return Ok(());
                }
                let Some(left) = self.type_of(lhs) else {
                    return Ok(());
                };
                if !is_comparison(*op) && kind(&left).is_some_and(|k| k > 1) {
                    return self.refuse(format!(
                        "applies `{}` to a `{}`, which is not supported",
                        python_op(*op),
                        python_name(&left)
                    ));
                }
                match self.clash(&left, rhs) {
                    Some(got) => self.refuse(format!(
                        "applies `{}` to `{}` and `{got}`",
                        python_op(*op),
                        python_name(&left)
                    )),
                    None => Ok(()),
                }
            }
            // An f-string is a `Concat` too, and a number may stand in it.
            Expr::Concat { lhs, rhs }
            | Expr::FloatBinOp { lhs, rhs, .. }
            | Expr::ListConcat { lhs, rhs }
            | Expr::SetOp { lhs, rhs, .. }
            | Expr::SetPred { lhs, rhs, .. } => self.exprs([&**lhs, &**rhs]),
            Expr::MixedIntFloatCmp { int, float, .. } => self.exprs([&**int, &**float]),
            Expr::IfExpr {
                cond,
                then_expr,
                else_expr,
            } => self.exprs([&**cond, &**then_expr, &**else_expr]),
            Expr::StrFormat { args, .. } | Expr::NumBuiltin { args, .. } => self.exprs(args),
            Expr::StrCharAt { string, index } => self.exprs([&**string, &**index]),
            Expr::UnOp { operand: e, .. }
            | Expr::StrChars { string: e }
            | Expr::Ord { value: e }
            | Expr::Chr { value: e }
            | Expr::IntRadixStr { value: e, .. }
            | Expr::IntGroupedStr { value: e, .. }
            | Expr::FloatGroupedStr { value: e, .. }
            | Expr::FloatSciStr { value: e, .. }
            | Expr::FloatGeneralStr { value: e, .. }
            | Expr::SpaceSignStr { value: e, .. }
            | Expr::IntFromStrRadix { value: e, .. }
            | Expr::FormatSpec { value: e, .. }
            | Expr::NumCast { value: e, .. }
            | Expr::ToStr { value: e, .. }
            | Expr::ReprStr { value: e }
            | Expr::RoundToInt { value: e }
            | Expr::TupleIndex { tuple: e, .. }
            | Expr::BoolReduce { list: e, .. }
            | Expr::Reversed { list: e }
            | Expr::SetFromList { list: e }
            | Expr::Enumerate { list: e, .. }
            | Expr::Factorial { n: e }
            | Expr::Isqrt { n: e }
            | Expr::SetToList { set: e }
            | Expr::DictFromPairs { pairs: e }
            | Expr::Clone(e)
            | Expr::OptionUnwrap(e)
            | Expr::IsNone { value: e, .. }
            | Expr::FieldAccess { obj: e, .. }
            | Expr::DictView { dict: e, .. }
            | Expr::Len(e)
            | Expr::FileReadAll(e)
            | Expr::FileReadLines(e) => self.expr(e),
            Expr::StrMethod { recv, args, .. }
            | Expr::MethodCall {
                obj: recv, args, ..
            } => {
                self.expr(recv)?;
                self.exprs(args)
            }
            Expr::TupleLit(es) | Expr::ListLit(es) | Expr::SetLit(es) => self.exprs(es),
            Expr::Slice {
                collection, lo, hi, ..
            } => {
                self.expr(collection)?;
                self.exprs(lo.iter().chain(hi).map(|b| &**b))
            }
            Expr::Sum { list, start, .. } => {
                self.expr(list)?;
                self.exprs(start.iter().map(|b| &**b))
            }
            Expr::RoundToDigits { value, ndigits } | Expr::RoundIntToDigits { value, ndigits } => {
                self.exprs([&**value, &**ndigits])
            }
            Expr::Repeat { seq, n, .. } => self.exprs([&**seq, &**n]),
            Expr::Sorted { list, key, .. } => {
                self.expr(list)?;
                key.iter().try_for_each(|k| self.sort_key(k))
            }
            Expr::Gcd { a, b } | Expr::Lcm { a, b } => self.exprs([&**a, &**b]),
            Expr::Comb { n, k } | Expr::Perm { n, k } => self.exprs([&**n, &**k]),
            Expr::PowMod { base, exp, modulus } => self.exprs([&**base, &**exp, &**modulus]),
            Expr::RangeList { start, stop, .. } => self.exprs([&**start, &**stop]),
            Expr::DictMerge { entries } => {
                for (k, v) in entries {
                    self.exprs(k)?;
                    self.expr(v)?;
                }
                Ok(())
            }
            Expr::Filter { list, lambda } | Expr::Map { list, lambda } => {
                self.expr(list)?;
                self.sort_key(lambda)
            }
            Expr::Zip { left, right } => self.exprs([&**left, &**right]),
            Expr::ListMinMax {
                list, key, default, ..
            } => {
                self.expr(list)?;
                key.iter().try_for_each(|k| self.sort_key(k))?;
                self.exprs(default.iter().map(|b| &**b))
            }
            Expr::ListQuery { list, arg, .. } => self.exprs([&**list, &**arg]),
            Expr::ListPop { list, index } => {
                self.expr(list)?;
                self.exprs(index.iter().map(|b| &**b))
            }
            Expr::DictPop { dict, key, default } => {
                self.exprs([&**dict, &**key])?;
                self.exprs(default.iter().map(|b| &**b))?;
                self.key(dict, key)
            }
            Expr::DictSetDefault { dict, key, default }
            | Expr::DictGetOr { dict, key, default } => {
                self.exprs([&**dict, &**key, &**default])?;
                self.key(dict, key)?;
                match self.type_of(dict) {
                    Some(Type::Dict(_, t)) => self.number("the dict", &t, default),
                    _ => Ok(()),
                }
            }
            Expr::SetContains { set, elem } => self.exprs([&**set, &**elem]),
            Expr::ListContains { list, elem } => self.exprs([&**list, &**elem]),
            Expr::StrContains { haystack, needle } => self.exprs([&**haystack, &**needle]),
            Expr::OptionExpr(inner) => self.exprs(inner.iter().map(|b| &**b)),
            Expr::OptionTruthy { value, body, .. } => {
                self.expr(value)?;
                self.with_inner(body)
            }
            Expr::OptionOrDefault {
                value,
                body,
                default,
                ..
            } => {
                self.exprs([&**value, &**default])?;
                self.with_inner(body)
            }
            Expr::TryCatch {
                body,
                handler,
                bound_name,
                ..
            } => {
                self.expr(body)?;
                let mark = self.names.len();
                if let Some(n) = bound_name {
                    self.names.push((n, None));
                }
                self.expr(handler)?;
                self.names.truncate(mark);
                Ok(())
            }
            Expr::StructLit { name, fields } => {
                self.exprs(fields.iter().map(|(_, v)| v))?;
                let mut fields = fields.iter();
                fields.try_for_each(|(f, v)| self.field(name, f, v))
            }
            Expr::DictLit(pairs) => self.exprs(pairs.iter().flat_map(|(k, v)| [k, v])),
            Expr::Index { collection, index } => self.exprs([&**collection, &**index]),
            Expr::DictGet { dict, key }
            | Expr::DictGetOpt { dict, key }
            | Expr::DictContains { dict, key } => {
                self.exprs([&**dict, &**key])?;
                self.key(dict, key)
            }
        }
    }

    /// The truthiness test of an Optional reads the value inside it as `__v`.
    fn with_inner(&mut self, body: &'m Expr) -> Checked {
        self.names.push(("__v", None));
        self.expr(body)?;
        self.names.pop();
        Ok(())
    }
}

fn is_comparison(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq | BinOp::NotEq | BinOp::Lt | BinOp::LtEq | BinOp::Gt | BinOp::GtEq
    )
}

/// Two types of which no value of one is a value of the other in Rust, however
/// the backends convert between the number types.
fn clashes(a: &Type, b: &Type) -> bool {
    match (kind(a), kind(b)) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

fn kind(t: &Type) -> Option<u8> {
    match t {
        Type::I64 | Type::F64 | Type::Bool | Type::BigInt => Some(0),
        Type::Str => Some(1),
        Type::List(_) => Some(2),
        Type::Dict(_, _) => Some(3),
        Type::Set(_) => Some(4),
        Type::Tuple(_) => Some(5),
        _ => None,
    }
}

fn python_name(t: &Type) -> &'static str {
    match t {
        Type::I64 | Type::BigInt => "int",
        Type::F64 => "float",
        Type::Bool => "bool",
        Type::Str => "str",
        Type::List(_) => "list",
        Type::Dict(_, _) => "dict",
        Type::Set(_) => "set",
        Type::Tuple(_) => "tuple",
        _ => "value",
    }
}

fn python_op(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::FloorDiv => "//",
        BinOp::Mod => "%",
        BinOp::Eq => "==",
        BinOp::NotEq => "!=",
        BinOp::Lt => "<",
        BinOp::LtEq => "<=",
        BinOp::Gt => ">",
        BinOp::GtEq => ">=",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
        BinOp::Pow => "**",
    }
}
