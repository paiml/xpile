//! `Stmt::ForRange` written out as a counter loop.
//!
//! A target without a counted loop of its own calls [`expand_for_ranges`] on
//! entry and then never meets a `ForRange`. There is one expansion, so every
//! such target runs the same loop:
//!
//! ```text
//! let mut __forc0 = <start>;
//! let mut i = __forc0;            // only when the loop declares `i`
//! let __forstop1 = <stop>;        // only when `stop` is not a literal
//! while __forc0 < __forstop1 {    // `>` when the step is negative
//!     i = __forc0;
//!     <body>                      // `continue` first adds the step
//!     __forc0 = __forc0 + <step>;
//! }
//! ```
//!
//! The counter is not the user's variable, so a body that assigns `i` does not
//! change how often the loop runs, and an empty range leaves `i` alone.

use crate::{BinOp, Block, Expr, Function, Item, Module, Stmt, TryHandler};
use std::borrow::Cow;

/// `module` without a `ForRange`; borrowed when it has none.
pub fn expand_for_ranges(module: &Module) -> Cow<'_, Module> {
    let functions = |item: &Item| match item {
        Item::Function(f) => has_for_range(&f.body.stmts),
        Item::Struct { methods, .. } => methods.iter().any(|m| has_for_range(&m.body.stmts)),
        Item::Const { .. } | Item::Enum { .. } => false,
    };
    if !module.items.iter().any(functions) {
        return Cow::Borrowed(module);
    }
    let mut module = module.clone();
    for item in &mut module.items {
        match item {
            Item::Function(f) => expand_function(f),
            Item::Struct { methods, .. } => methods.iter_mut().for_each(expand_function),
            Item::Const { .. } | Item::Enum { .. } => {}
        }
    }
    Cow::Owned(module)
}

fn expand_function(f: &mut Function) {
    expand_block(&mut f.body);
}

fn expand_block(b: &mut Block) {
    expand(&mut b.stmts);
}

/// The statement lists directly inside `s`.
fn suites(s: &Stmt) -> Vec<&Vec<Stmt>> {
    match s {
        Stmt::If {
            then_body,
            else_body,
            ..
        } => vec![then_body, else_body],
        Stmt::While { body, .. }
        | Stmt::ForRange { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::ForEachPair { body, .. }
        | Stmt::ForEachZip3 { body, .. } => vec![body],
        Stmt::TryCatch {
            body,
            handler,
            extra_handlers,
            finally,
            ..
        } => [body, handler, finally]
            .into_iter()
            .chain(extra_handlers.iter().map(|h| &h.body))
            .collect(),
        Stmt::NestedFn { body, .. } => vec![&body.stmts],
        Stmt::ClosureLet {
            body: Expr::Block(b),
            ..
        } => vec![&b.stmts],
        _ => Vec::new(),
    }
}

fn suites_mut(s: &mut Stmt) -> Vec<&mut Vec<Stmt>> {
    match s {
        Stmt::If {
            then_body,
            else_body,
            ..
        } => vec![then_body, else_body],
        Stmt::While { body, .. }
        | Stmt::ForRange { body, .. }
        | Stmt::ForEach { body, .. }
        | Stmt::ForEachPair { body, .. }
        | Stmt::ForEachZip3 { body, .. } => vec![body],
        Stmt::TryCatch {
            body,
            handler,
            extra_handlers,
            finally,
            ..
        } => [body, handler, finally]
            .into_iter()
            .chain(extra_handlers.iter_mut().map(|h| &mut h.body))
            .collect(),
        Stmt::NestedFn { body, .. } => vec![&mut body.stmts],
        Stmt::ClosureLet {
            body: Expr::Block(b),
            ..
        } => vec![&mut b.stmts],
        _ => Vec::new(),
    }
}

fn has_for_range(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| {
        matches!(s, Stmt::ForRange { .. }) || suites(s).into_iter().any(|b| has_for_range(b))
    })
}

fn expand(stmts: &mut Vec<Stmt>) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut s in std::mem::take(stmts) {
        suites_mut(&mut s).into_iter().for_each(expand);
        let Stmt::ForRange {
            var,
            ty,
            start,
            stop,
            step,
            declares,
            label,
            body,
        } = s
        else {
            out.push(s);
            continue;
        };
        let counter = format!("__forc{label}");
        let name = |n: &str| Expr::Ident(n.to_string());
        let declare = |name: &str, value: Expr, mutable: bool| Stmt::Let {
            name: name.to_string(),
            ty: ty.clone(),
            value,
            mutable,
        };
        out.push(declare(&counter, start, true));
        if declares {
            out.push(declare(&var, name(&counter), true));
        }
        // Python evaluates the bound once, before the first pass.
        let stop = if matches!(stop, Expr::LitInt(_)) {
            stop
        } else {
            let bound = format!("__forstop{}", label + 1);
            out.push(declare(&bound, stop, false));
            name(&bound)
        };
        let advance = Stmt::Assign {
            name: counter.clone(),
            value: Expr::BinOp {
                op: BinOp::Add,
                lhs: Box::new(name(&counter)),
                rhs: Box::new(Expr::LitInt(step)),
            },
        };
        let mut looped = vec![Stmt::Assign {
            name: var,
            value: name(&counter),
        }];
        looped.extend(advance_before_continue(body, &advance));
        looped.push(advance);
        out.push(Stmt::While {
            cond: Expr::BinOp {
                op: if step > 0 { BinOp::Lt } else { BinOp::Gt },
                lhs: Box::new(name(&counter)),
                rhs: Box::new(stop),
            },
            body: looped,
        });
    }
    *stmts = out;
}

/// Put `advance` before each `continue` that belongs to this loop. A nested
/// loop owns its own. The body of a `try` is a closure in the emitted code, and
/// the frontend refuses a `continue` that would leave it, so it is not searched.
fn advance_before_continue(stmts: Vec<Stmt>, advance: &Stmt) -> Vec<Stmt> {
    let mut out = Vec::with_capacity(stmts.len());
    for s in stmts {
        match s {
            Stmt::Continue => out.extend([advance.clone(), Stmt::Continue]),
            Stmt::If {
                cond,
                then_body,
                else_body,
            } => out.push(Stmt::If {
                cond,
                then_body: advance_before_continue(then_body, advance),
                else_body: advance_before_continue(else_body, advance),
            }),
            Stmt::TryCatch {
                body,
                handler,
                except_types,
                bound_name,
                extra_handlers,
                finally,
                finally_only,
            } => out.push(Stmt::TryCatch {
                body,
                handler: advance_before_continue(handler, advance),
                except_types,
                bound_name,
                extra_handlers: extra_handlers
                    .into_iter()
                    .map(|h| TryHandler {
                        body: advance_before_continue(h.body, advance),
                        ..h
                    })
                    .collect(),
                finally: advance_before_continue(finally, advance),
                finally_only,
            }),
            other => out.push(other),
        }
    }
    out
}
