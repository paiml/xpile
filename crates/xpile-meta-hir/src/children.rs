//! The direct children of a statement or an expression, in evaluation order.
//! The matches name every variant, so a new one does not compile until it is here.

use crate::{Block, CaseArm, Expr, LoopKind, PairIterKind, SortKey, Stmt, TryHandler};

/// A child of a node: one of the two sorts of node.
pub enum Child<'a> {
    Expr(&'a Expr),
    Stmt(&'a Stmt),
}

/// A child of a node, to change in place.
pub enum ChildMut<'a> {
    Expr(&'a mut Expr),
    Stmt(&'a mut Stmt),
}

macro_rules! children {
    ($d:tt $child:ident, $of_expr:ident, $of_stmt:ident, $iter:ident $(, $m:tt)?) => {
        impl<'a> $child<'a> {
            fn block(b: &'a $($m)? Block, out: &mut Vec<Self>) {
                out.extend(b.stmts.$iter().map($child::Stmt));
                out.push($child::Expr(& $($m)? b.trailing_return));
            }

            fn key(k: &'a $($m)? SortKey, out: &mut Vec<Self>) {
                out.push($child::Expr(& $($m)? *k.body));
            }
        }

        pub fn $of_expr<'a>(e: &'a $($m)? Expr) -> Vec<$child<'a>> {
            let mut out = Vec::new();
            macro_rules! add {
                ($d($e:expr),*) => {{ $d(out.push($child::Expr(& $($m)? **$e));)* }};
            }
            match e {
                Expr::Unit
                | Expr::Ident(_)
                | Expr::LitInt(_)
                | Expr::LitFloat(_)
                | Expr::LitBool(_)
                | Expr::LitStr(_)
                | Expr::EnumVariant { .. }
                | Expr::QuotedString { .. }
                | Expr::ShellVar(_)
                | Expr::ShellSpecial(_) => {}
                Expr::CommandSubstitution(s) => out.push($child::Stmt(& $($m)? **s)),
                Expr::Block(b) => $child::block(b, &mut out),
                Expr::FloatBinOp { lhs, rhs, .. }
                | Expr::BinOp { lhs, rhs, .. }
                | Expr::SetOp { lhs, rhs, .. }
                | Expr::SetPred { lhs, rhs, .. }
                | Expr::Concat { lhs, rhs }
                | Expr::ListConcat { lhs, rhs } => add!(lhs, rhs),
                Expr::Len(v)
                | Expr::FileReadAll(v)
                | Expr::FileReadLines(v)
                | Expr::Clone(v)
                | Expr::OptionUnwrap(v)
                | Expr::DictView { dict: v, .. }
                | Expr::IsNone { value: v, .. }
                | Expr::FieldAccess { obj: v, .. }
                | Expr::TupleIndex { tuple: v, .. }
                | Expr::StrChars { string: v }
                | Expr::Ord { value: v }
                | Expr::Chr { value: v }
                | Expr::IntRadixStr { value: v, .. }
                | Expr::IntGroupedStr { value: v, .. }
                | Expr::FloatGroupedStr { value: v, .. }
                | Expr::FloatSciStr { value: v, .. }
                | Expr::FloatGeneralStr { value: v, .. }
                | Expr::SpaceSignStr { value: v, .. }
                | Expr::IntFromStrRadix { value: v, .. }
                | Expr::FormatSpec { value: v, .. }
                | Expr::BoolReduce { list: v, .. }
                | Expr::NumCast { value: v, .. }
                | Expr::ToStr { value: v, .. }
                | Expr::ReprStr { value: v }
                | Expr::RoundToInt { value: v }
                | Expr::Reversed { list: v }
                | Expr::Factorial { n: v }
                | Expr::Isqrt { n: v }
                | Expr::SetFromList { list: v }
                | Expr::SetToList { set: v }
                | Expr::DictFromPairs { pairs: v }
                | Expr::Enumerate { list: v, .. }
                | Expr::UnOp { operand: v, .. } => add!(v),
                Expr::Index { collection: a, index: b }
                | Expr::DictGet { dict: a, key: b }
                | Expr::DictGetOpt { dict: a, key: b }
                | Expr::DictContains { dict: a, key: b }
                | Expr::SetContains { set: a, elem: b }
                | Expr::ListContains { list: a, elem: b }
                | Expr::StrContains { haystack: a, needle: b }
                | Expr::OptionTruthy { value: a, body: b, .. }
                | Expr::TryCatch { body: a, handler: b, .. }
                | Expr::StrCharAt { string: a, index: b }
                | Expr::Repeat { seq: a, n: b, .. }
                | Expr::RoundToDigits { value: a, ndigits: b }
                | Expr::RoundIntToDigits { value: a, ndigits: b }
                | Expr::MixedIntFloatCmp { int: a, float: b, .. }
                | Expr::Gcd { a, b }
                | Expr::Lcm { a, b }
                | Expr::Comb { n: a, k: b }
                | Expr::Perm { n: a, k: b }
                | Expr::RangeList { start: a, stop: b, .. }
                | Expr::Zip { left: a, right: b }
                | Expr::ListQuery { list: a, arg: b, .. } => add!(a, b),
                Expr::DictGetOr { dict: a, key: b, default: c }
                | Expr::DictSetDefault { dict: a, key: b, default: c }
                | Expr::OptionOrDefault { value: a, body: b, default: c, .. }
                | Expr::IfExpr { cond: a, then_expr: b, else_expr: c }
                | Expr::PowMod { base: a, exp: b, modulus: c } => add!(a, b, c),
                Expr::Slice { collection, lo, hi, .. } => {
                    add!(collection);
                    for v in [lo, hi].into_iter().flatten() {
                        add!(v);
                    }
                }
                Expr::Sum { list: a, start: b, .. }
                | Expr::ListPop { list: a, index: b } => {
                    add!(a);
                    if let Some(v) = b {
                        add!(v);
                    }
                }
                Expr::DictPop { dict, key, default } => {
                    add!(dict, key);
                    if let Some(v) = default {
                        add!(v);
                    }
                }
                Expr::OptionExpr(v) => {
                    if let Some(v) = v {
                        add!(v);
                    }
                }
                Expr::DictLit(pairs) => {
                    for (k, v) in pairs {
                        out.push($child::Expr(k));
                        out.push($child::Expr(v));
                    }
                }
                Expr::DictMerge { entries } => {
                    for (k, v) in entries {
                        out.extend(k.$iter().map($child::Expr));
                        out.push($child::Expr(v));
                    }
                }
                Expr::ListLit(es)
                | Expr::SetLit(es)
                | Expr::TupleLit(es)
                | Expr::StrFormat { args: es, .. }
                | Expr::Call { args: es, .. }
                | Expr::NumBuiltin { args: es, .. } => {
                    out.extend(es.$iter().map($child::Expr));
                }
                Expr::MethodCall { obj: recv, args, .. } | Expr::StrMethod { recv, args, .. } => {
                    add!(recv);
                    out.extend(args.$iter().map($child::Expr));
                }
                Expr::StructLit { fields, .. } => {
                    for (_, v) in fields {
                        out.push($child::Expr(v));
                    }
                }
                Expr::Sorted { list, key, .. } => {
                    add!(list);
                    if let Some(k) = key {
                        $child::key(k, &mut out);
                    }
                }
                Expr::Filter { list, lambda } | Expr::Map { list, lambda } => {
                    add!(list);
                    $child::key(lambda, &mut out);
                }
                Expr::ListMinMax { list, key, default, .. } => {
                    add!(list);
                    if let Some(k) = key {
                        $child::key(k, &mut out);
                    }
                    if let Some(v) = default {
                        add!(v);
                    }
                }
            }
            out
        }

        pub fn $of_stmt<'a>(s: &'a $($m)? Stmt) -> Vec<$child<'a>> {
            let mut out = Vec::new();
            macro_rules! add {
                ($d($e:expr),*) => {{ $d(out.push($child::Expr($e));)* }};
            }
            macro_rules! body {
                ($e:expr) => {
                    out.extend($e.$iter().map($child::Stmt))
                };
            }
            match s {
                Stmt::Continue | Stmt::Break | Stmt::ListMutate { .. } => {}
                Stmt::Return(e)
                | Stmt::Let { value: e, .. }
                | Stmt::Assign { value: e, .. }
                | Stmt::ClosureLet { body: e, .. }
                | Stmt::LetTuple { value: e, .. }
                | Stmt::FieldAssign { value: e, .. }
                | Stmt::DelItem { key: e, .. }
                | Stmt::ListAppend { elem: e, .. }
                | Stmt::SetAdd { elem: e, .. }
                | Stmt::SetRemove { elem: e, .. }
                | Stmt::ListExtend { other: e, .. }
                | Stmt::SideEffectCall { call: e }
                | Stmt::DictUpdate { other: e, .. }
                | Stmt::ListRemoveValue { value: e, .. }
                | Stmt::Raise { message: e }
                | Stmt::ShellAssign { value: e, .. } => add!(e),
                Stmt::NestedFn { body, .. } => $child::block(body, &mut out),
                Stmt::If { cond, then_body, else_body }
                | Stmt::ShellIf { cond, then_body, else_body } => {
                    add!(cond);
                    body!(then_body);
                    body!(else_body);
                }
                Stmt::While { cond: e, body } | Stmt::ForEach { iter: e, body, .. } => {
                    add!(e);
                    body!(body);
                }
                Stmt::ForRange { start, stop, body, .. } => {
                    add!(start, stop);
                    body!(body);
                }
                Stmt::Print { args, .. } | Stmt::Cmd { args, .. } => {
                    out.extend(args.$iter().map($child::Expr));
                }
                Stmt::IndexAssign { indices, value, .. } => {
                    out.extend(indices.$iter().map($child::Expr));
                    add!(value);
                }
                Stmt::DictSet { key: a, value: b, .. }
                | Stmt::IndexAppend { index: a, elem: b, .. }
                | Stmt::ListInsert { index: a, elem: b, .. }
                | Stmt::FileWrite { path: a, content: b, .. } => add!(a, b),
                Stmt::DictSetdefaultAppend { key, default, elem, .. } => add!(key, default, elem),
                Stmt::NestedSubscriptAssign { steps, value, .. }
                | Stmt::FieldIndexAssign { steps, value, .. } => {
                    for (e, _) in steps {
                        add!(e);
                    }
                    add!(value);
                }
                Stmt::ForEachPair { iter, kind, body, .. } => {
                    add!(iter);
                    match kind {
                        PairIterKind::Zip(other) => add!(other),
                        PairIterKind::Enumerate { .. } | PairIterKind::Pairs => {}
                    }
                    body!(body);
                }
                Stmt::ForEachZip3 { iter1, iter2, iter3, body, .. } => {
                    add!(iter1, iter2, iter3);
                    body!(body);
                }
                Stmt::Assert { cond, msg } => {
                    add!(cond);
                    out.extend(msg.$iter().map($child::Expr));
                }
                Stmt::TryCatch { body, handler, extra_handlers, finally, .. } => {
                    body!(body);
                    body!(handler);
                    for TryHandler { body, .. } in extra_handlers {
                        body!(body);
                    }
                    body!(finally);
                }
                Stmt::Pipeline { stages: body } => body!(body),
                Stmt::ShellLoop { kind, body } => {
                    match kind {
                        LoopKind::For { items, .. } => {
                            out.extend(items.$iter().map($child::Expr));
                        }
                        LoopKind::While { cond } | LoopKind::Until { cond } => add!(cond),
                    }
                    body!(body);
                }
                Stmt::ShellCase { word, arms } => {
                    add!(word);
                    for CaseArm { body, .. } in arms {
                        body!(body);
                    }
                }
            }
            out
        }
    };
}

children!($ Child, expr_children, stmt_children, iter);
children!($ ChildMut, expr_children_mut, stmt_children_mut, iter_mut, mut);
