//! `open(...)`: what a program can do with a file.
//!
//! The output has no file handle. It has three whole operations: read a file, read
//! its lines, and write a text to it. `with open(...) as f:` is rewritten to these.

use crate::FrontendError;
use rustpython_ast::fold::{self, Fold};
use rustpython_parser::{ast, text_size::TextRange as R};
use std::convert::Infallible;

type Folded<T> = Result<T, Infallible>;

fn refuse<T>(why: String) -> Result<T, FrontendError> {
    Err(FrontendError::Lower(why))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Read,
    Write,
    Append,
}

/// `open(path, mode)`, or `None` if `e` is not a call of `open`.
fn opened(e: &ast::Expr) -> Result<Option<(&ast::Expr, Mode)>, FrontendError> {
    let ast::Expr::Call(call) = e else {
        return Ok(None);
    };
    if !matches!(&*call.func, ast::Expr::Name(n) if n.id.as_str() == "open") {
        return Ok(None);
    }
    let (path, mut mode) = match call.args.as_slice() {
        [path] => (path, None),
        [path, mode] => (path, Some(mode)),
        _ => {
            return refuse("`open(...)` takes a path and a mode here, and nothing else".into());
        }
    };
    if matches!(path, ast::Expr::Starred(_)) {
        return refuse("`open(*…)` is not supported — write the path itself".into());
    }
    for k in &call.keywords {
        match k.arg.as_ref().map(|a| a.as_str()) {
            Some("mode") if mode.is_none() => mode = Some(&k.value),
            Some("encoding") => {
                let known = match text(&k.value) {
                    Some(name) => {
                        matches!(name.to_lowercase().as_str(), "utf-8" | "utf8" | "utf_8")
                    }
                    None => false,
                };
                if !known {
                    return refuse(
                        "`open(..., encoding=...)` — only the constant \"utf-8\" is supported"
                            .into(),
                    );
                }
            }
            Some(other) => {
                return refuse(format!(
                    "`open(..., {other}=...)` is not supported — only `mode` and `encoding=\"utf-8\"` are"
                ));
            }
            None => return refuse("`open(..., **…)` is not supported".into()),
        }
    }
    let mode = match mode.map(|m| (m, text(m))) {
        None => Mode::Read,
        Some((_, Some(m))) => match m {
            "r" | "rt" | "tr" => Mode::Read,
            "w" | "wt" | "tw" => Mode::Write,
            "a" | "at" | "ta" => Mode::Append,
            m if m.contains('b') => {
                return refuse(format!(
                    "`open(..., {m:?})` opens the file as bytes — only text is supported (\"r\", \"w\", \"a\")"
                ));
            }
            m => {
                return refuse(format!(
                    "`open(..., {m:?})` — this mode is not supported, only \"r\", \"w\" and \"a\" are"
                ));
            }
        },
        Some(_) => {
            return refuse(
                "`open(path, mode)` with a mode that is not a constant is not supported — the mode decides which code is written, so write \"r\", \"w\" or \"a\""
                    .into(),
            );
        }
    };
    Ok(Some((path, mode)))
}

fn text(e: &ast::Expr) -> Option<&str> {
    match e {
        ast::Expr::Constant(c) => match &c.value {
            ast::Constant::Str(s) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

/// One whole operation on a file.
pub(crate) enum FileOp<'a> {
    Read(&'a ast::Expr),
    Lines(&'a ast::Expr),
    Write {
        path: &'a ast::Expr,
        content: &'a ast::Expr,
        append: bool,
    },
}

/// `open(P).read()`, `open(P).readlines()` or `open(P, "w").write(S)`. A call that
/// has to do with `open` and is none of these is refused; any other is `None`.
pub(crate) fn operation(call: &ast::ExprCall) -> Result<Option<FileOp<'_>>, FrontendError> {
    if matches!(&*call.func, ast::Expr::Name(n) if n.id.as_str() == "open") {
        return refuse(
            "`open(...)` is used as a value — the output has no file handle; use `with open(...) as f:`, `open(...).read()` or `open(...).readlines()`"
                .into(),
        );
    }
    let ast::Expr::Attribute(method) = &*call.func else {
        return Ok(None);
    };
    let Some((path, mode)) = opened(&method.value)? else {
        return Ok(None);
    };
    let name = method.attr.as_str();
    if !call.keywords.is_empty() {
        return refuse(format!("`open(...).{name}(...)` with a keyword argument"));
    }
    Ok(Some(match (name, mode, call.args.as_slice()) {
        ("read", Mode::Read, []) => FileOp::Read(path),
        ("readlines", Mode::Read, []) => FileOp::Lines(path),
        ("write", Mode::Write | Mode::Append, [content]) => FileOp::Write {
            path,
            content,
            append: mode == Mode::Append,
        },
        ("read" | "readlines", Mode::Write | Mode::Append, _) => {
            return refuse(format!(
                "`open(...).{name}()` reads a file that is open for writing — Python raises `io.UnsupportedOperation: not readable`"
            ));
        }
        ("write", Mode::Read, _) => {
            return refuse(
                "`open(...).write(...)` writes to a file that is open for reading — Python raises `io.UnsupportedOperation: not writable`; open it with \"w\" or \"a\""
                    .into(),
            );
        }
        ("read" | "readlines", ..) => {
            return refuse(format!(
                "`open(...).{name}(n)` reads a part of a file — only the whole file is supported, `{name}()`"
            ));
        }
        _ => {
            return refuse(format!(
                "`open(...).{name}(...)` is not supported — a file has `read()`, `readlines()` and `write(text)` here"
            ));
        }
    }))
}

/// The path, if `for line in <e>` reads the lines of a file.
pub(crate) fn lines(e: &ast::Expr) -> Result<Option<&ast::Expr>, FrontendError> {
    match opened(e)? {
        Some((path, Mode::Read)) => Ok(Some(path)),
        Some(_) => refuse(
            "a `for` loop reads the lines of a file that is open for writing — Python raises `io.UnsupportedOperation: not readable`"
                .into(),
        ),
        None => Ok(None),
    }
}

/// `with open(P) as f: BODY` as statements without a handle, or `None` if the
/// first item does not open a file. `next` numbers the made-up names.
///
/// - Reading: the one `f.read()`, `f.readlines()` or `for line in f` becomes
///   `open(P).read()` and so on. It is done first, as Python opens the file first.
/// - Writing: `open(P, "w").write("")`, and each `f.write(s)` becomes
///   `open(P, "a").write(s)`, so a loop keeps all that it writes.
pub(crate) fn without_handle(
    w: &ast::StmtWith,
    next: &mut usize,
) -> Result<Option<Vec<ast::Stmt>>, FrontendError> {
    let Some((first, rest)) = w.items.split_first() else {
        return Ok(None);
    };
    let Some((path, mode)) = opened(&first.context_expr)? else {
        return Ok(None);
    };
    let handle = match first.optional_vars.as_deref() {
        Some(ast::Expr::Name(n)) => n.id.as_str(),
        Some(_) => return refuse("`with open(...) as <target>:` needs a plain name".into()),
        None => {
            return refuse("`with open(...):` without `as f` is not supported".into());
        }
    };
    // `with a, b:` is `with a: with b:`.
    let body = if rest.is_empty() {
        w.body.clone()
    } else {
        vec![ast::Stmt::With(ast::StmtWith {
            items: rest.to_vec(),
            ..w.clone()
        })]
    };
    let mut new_name = || {
        *next += 1;
        format!("__file{next}")
    };

    let mut uses = Uses {
        handle,
        mode,
        path,
        with: None,
        now: Vec::new(),
        in_loop: 0,
        in_function: 0,
        rebound: false,
        opened_again: false,
        bad: None,
    };
    let mut at_top = Vec::new();
    for s in &body {
        let before = uses.now.len();
        done(uses.fold_stmt(s.clone()));
        at_top.push(uses.now.len() - before);
    }
    if let Some(why) = uses.bad.take() {
        return refuse(why);
    }
    let Some(&op) = uses.now.first() else {
        return refuse(format!(
            "`with open(...) as {handle}:` never uses `{handle}` as a file"
        ));
    };
    if uses.opened_again && (mode != Mode::Read || op == Op::Each) {
        return refuse(format!(
            "`with open(...) as {handle}:` opens the same path again inside — Python has a part of the text in a buffer there, and the output has it in the file"
        ));
    }

    let at = w.range;
    let mut out = Vec::new();
    if mode == Mode::Read {
        if uses.now.len() > 1 {
            return refuse(format!(
                "`with open(...) as {handle}:` reads `{handle}` more than once — the second read gives nothing in Python; read it once into a name"
            ));
        }
        let method = if op == Op::Read { "read" } else { "readlines" };
        let whole = call(at, method, path.clone(), None, Vec::new());
        if at_top[0] == 1 {
            uses.with = Some(whole);
        } else {
            let name = new_name();
            out.push(assign(at, &name, whole));
            uses.with = Some(variable(at, &name, ast::ExprContext::Load));
        }
    } else {
        // One write, and it is all that the first statement does.
        let alone = uses.now.len() == 1
            && match &body[0] {
                ast::Stmt::Expr(e) => match &*e.value {
                    ast::Expr::Call(c) => c.args.iter().all(plain),
                    _ => false,
                },
                _ => false,
            };
        let path = match path {
            p if text(p).is_some() => p.clone(),
            ast::Expr::Name(_) if !uses.rebound => path.clone(),
            _ => {
                let name = new_name();
                out.push(assign(at, &name, path.clone()));
                variable(at, &name, ast::ExprContext::Load)
            }
        };
        let letter = if mode == Mode::Write { "w" } else { "a" };
        if alone {
            uses.with = Some(open(at, path, Some(letter)));
        } else {
            let nothing = constant(at, "");
            out.push(ast::Stmt::Expr(ast::StmtExpr {
                range: at,
                value: Box::new(call(at, "write", path.clone(), Some(letter), vec![nothing])),
            }));
            uses.with = Some(open(at, path, Some("a")));
        }
    }
    out.extend(body.into_iter().map(|s| done(uses.fold_stmt(s))));
    Ok(Some(out))
}

/// No call: nothing in it can look at the file.
fn plain(e: &ast::Expr) -> bool {
    struct Calls(bool);
    impl Fold<R> for Calls {
        type TargetU = R;
        type Error = Infallible;
        type UserContext = ();
        fn will_map_user(&mut self, _: &R) {}
        fn map_user(&mut self, user: R, (): ()) -> Folded<R> {
            Ok(user)
        }
        fn fold_expr_call(&mut self, c: ast::ExprCall) -> Folded<ast::ExprCall> {
            let builtin = matches!(&*c.func, ast::Expr::Name(n) if matches!(n.id.as_str(), "str" | "len" | "repr"));
            self.0 |= !builtin;
            fold::fold_expr_call(self, c)
        }
    }
    let mut calls = Calls(false);
    done(calls.fold_expr(e.clone()));
    !calls.0
}

fn done<T>(f: Folded<T>) -> T {
    match f {
        Ok(t) => t,
        Err(never) => match never {},
    }
}

fn variable(range: R, name: &str, ctx: ast::ExprContext) -> ast::Expr {
    ast::Expr::Name(ast::ExprName {
        range,
        id: name.into(),
        ctx,
    })
}

fn constant(range: R, value: &str) -> ast::Expr {
    ast::Expr::Constant(ast::ExprConstant {
        range,
        value: ast::Constant::Str(value.into()),
        kind: None,
    })
}

fn assign(range: R, name: &str, value: ast::Expr) -> ast::Stmt {
    ast::Stmt::Assign(ast::StmtAssign {
        range,
        targets: vec![variable(range, name, ast::ExprContext::Store)],
        value: Box::new(value),
        type_comment: None,
    })
}

fn open(range: R, path: ast::Expr, mode: Option<&str>) -> ast::Expr {
    let mode = mode.map(|m| constant(range, m));
    ast::Expr::Call(ast::ExprCall {
        range,
        func: Box::new(variable(range, "open", ast::ExprContext::Load)),
        args: std::iter::once(path).chain(mode).collect(),
        keywords: Vec::new(),
    })
}

/// `open(path, mode).method(args)`
fn call(
    range: R,
    method: &str,
    path: ast::Expr,
    mode: Option<&str>,
    args: Vec<ast::Expr>,
) -> ast::Expr {
    ast::Expr::Call(ast::ExprCall {
        range,
        func: Box::new(ast::Expr::Attribute(ast::ExprAttribute {
            range,
            value: Box::new(open(range, path, mode)),
            attr: method.into(),
            ctx: ast::ExprContext::Load,
        })),
        args,
        keywords: Vec::new(),
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    /// `f.read()`
    Read,
    /// `f.readlines()`
    Lines,
    /// `for line in f`
    Each,
    /// `f.write(text)`
    Write,
}

/// Finds the uses of a handle, then puts `with` in their place: for reading, in
/// place of the whole operation, for writing, in place of the handle.
struct Uses<'a> {
    handle: &'a str,
    mode: Mode,
    path: &'a ast::Expr,
    with: Option<ast::Expr>,
    now: Vec<Op>,
    in_loop: usize,
    in_function: usize,
    /// The body binds the variable that is the path.
    rebound: bool,
    /// The body opens the same path.
    opened_again: bool,
    bad: Option<String>,
}

impl Uses<'_> {
    fn is_handle(&self, e: &ast::Expr) -> bool {
        matches!(e, ast::Expr::Name(n) if n.id.as_str() == self.handle)
    }

    fn found(&mut self, op: Op) {
        let h = self.handle;
        if self.in_function > 0 {
            self.bad.get_or_insert(format!(
                "`with open(...) as {h}:` uses `{h}` in a function defined inside — not supported"
            ));
        } else if self.in_loop > 0 && op != Op::Write {
            self.bad.get_or_insert(format!(
                "`with open(...) as {h}:` reads `{h}` in a loop — from the second time on, Python reads nothing; read it once into a name before the loop"
            ));
        }
        self.now.push(op);
    }

    /// The iterable of a `for`, which is evaluated once.
    fn iterable(&mut self, e: ast::Expr) -> Folded<ast::Expr> {
        if self.is_handle(&e) && self.mode == Mode::Read {
            self.found(Op::Each);
            return Ok(self.with.clone().unwrap_or(e));
        }
        self.fold_expr(e)
    }

    fn looped<T>(&mut self, part: T, f: impl FnOnce(&mut Self, T) -> Folded<T>) -> Folded<T> {
        self.in_loop += 1;
        let part = f(self, part);
        self.in_loop -= 1;
        part
    }

    fn block(&mut self, b: Vec<ast::Stmt>) -> Folded<Vec<ast::Stmt>> {
        b.into_iter().map(|s| self.fold_stmt(s)).collect()
    }

    /// The clauses of a comprehension, then what it yields.
    fn comprehension(
        &mut self,
        generators: Vec<ast::Comprehension>,
        yields: Vec<ast::Expr>,
    ) -> Folded<(Vec<ast::Comprehension>, Vec<ast::Expr>)> {
        let mut clauses = Vec::new();
        for (i, mut g) in generators.into_iter().enumerate() {
            g.iter = match i {
                0 => self.iterable(g.iter)?,
                _ => self.looped(g.iter, |s, e| s.iterable(e))?,
            };
            g.target = self.fold_expr(g.target)?;
            g.ifs = self.looped(g.ifs, |s, all| {
                all.into_iter().map(|e| s.fold_expr(e)).collect()
            })?;
            clauses.push(g);
        }
        let yields = self.looped(yields, |s, all| {
            all.into_iter().map(|e| s.fold_expr(e)).collect()
        })?;
        Ok((clauses, yields))
    }
}

impl Fold<R> for Uses<'_> {
    type TargetU = R;
    type Error = Infallible;
    type UserContext = ();
    fn will_map_user(&mut self, _: &R) {}
    fn map_user(&mut self, user: R, (): ()) -> Folded<R> {
        Ok(user)
    }

    fn fold_expr(&mut self, e: ast::Expr) -> Folded<ast::Expr> {
        if let ast::Expr::Call(c) = &e {
            if let Ok(Some((path, _))) = opened(&e) {
                self.opened_again |= match (path, self.path) {
                    (ast::Expr::Name(a), ast::Expr::Name(b)) => a.id == b.id,
                    (a, b) => text(a).is_some() && text(a) == text(b),
                };
            }
            if let ast::Expr::Attribute(a) = &*c.func {
                if self.is_handle(&a.value) {
                    let write = self.mode != Mode::Read;
                    let op = match (a.attr.as_str(), write, c.args.len()) {
                        _ if !c.keywords.is_empty() => None,
                        ("read", false, 0) => Some(Op::Read),
                        ("readlines", false, 0) => Some(Op::Lines),
                        ("write", true, 1) => Some(Op::Write),
                        _ => None,
                    };
                    let Some(op) = op else {
                        let has = if write {
                            "`write(text)`"
                        } else {
                            "`read()`, `readlines()` and `for line in f`"
                        };
                        self.bad.get_or_insert(format!(
                            "`with open(...) as {h}:` uses `{h}.{}(...)` — a file that is open for {} has {has} here",
                            a.attr,
                            if write { "writing" } else { "reading" },
                            h = self.handle,
                        ));
                        return Ok(e);
                    };
                    self.found(op);
                    let Some(with) = self.with.clone() else {
                        return fold::fold_expr(
                            self,
                            ast::Expr::Tuple(ast::ExprTuple {
                                range: c.range,
                                elts: c.args.clone(),
                                ctx: ast::ExprContext::Load,
                            }),
                        );
                    };
                    if op != Op::Write {
                        return Ok(with);
                    }
                    let mut c = c.clone();
                    let args = std::mem::take(&mut c.args);
                    c.args = args
                        .into_iter()
                        .map(|a| self.fold_expr(a))
                        .collect::<Folded<_>>()?;
                    c.func = Box::new(ast::Expr::Attribute(ast::ExprAttribute {
                        value: Box::new(with),
                        ..a.clone()
                    }));
                    return Ok(ast::Expr::Call(c));
                }
            }
        }
        fold::fold_expr(self, e)
    }

    fn fold_expr_name(&mut self, n: ast::ExprName) -> Folded<ast::ExprName> {
        if n.id.as_str() == self.handle {
            self.bad.get_or_insert(format!(
                "`with open(...) as {h}:` uses the name `{h}` other than to read or write the file",
                h = self.handle
            ));
        }
        if n.ctx != ast::ExprContext::Load {
            self.rebound |= matches!(self.path, ast::Expr::Name(p) if p.id == n.id);
        }
        Ok(n)
    }

    fn fold_stmt_for(&mut self, mut f: ast::StmtFor) -> Folded<ast::StmtFor> {
        f.iter = Box::new(self.iterable(*f.iter)?);
        f.target = Box::new(self.fold_expr(*f.target)?);
        f.body = self.looped(f.body, Self::block)?;
        f.orelse = self.block(f.orelse)?;
        Ok(f)
    }

    fn fold_stmt_while(&mut self, mut w: ast::StmtWhile) -> Folded<ast::StmtWhile> {
        w.test = Box::new(self.looped(*w.test, |s, e| s.fold_expr(e))?);
        w.body = self.looped(w.body, Self::block)?;
        w.orelse = self.block(w.orelse)?;
        Ok(w)
    }

    fn fold_expr_list_comp(&mut self, mut c: ast::ExprListComp) -> Folded<ast::ExprListComp> {
        let (generators, mut out) = self.comprehension(c.generators, vec![*c.elt])?;
        c.generators = generators;
        c.elt = Box::new(out.remove(0));
        Ok(c)
    }

    fn fold_expr_set_comp(&mut self, mut c: ast::ExprSetComp) -> Folded<ast::ExprSetComp> {
        let (generators, mut out) = self.comprehension(c.generators, vec![*c.elt])?;
        c.generators = generators;
        c.elt = Box::new(out.remove(0));
        Ok(c)
    }

    fn fold_expr_generator_exp(
        &mut self,
        mut c: ast::ExprGeneratorExp,
    ) -> Folded<ast::ExprGeneratorExp> {
        let (generators, mut out) = self.comprehension(c.generators, vec![*c.elt])?;
        c.generators = generators;
        c.elt = Box::new(out.remove(0));
        Ok(c)
    }

    fn fold_expr_dict_comp(&mut self, mut c: ast::ExprDictComp) -> Folded<ast::ExprDictComp> {
        let (generators, mut out) = self.comprehension(c.generators, vec![*c.key, *c.value])?;
        c.generators = generators;
        c.value = Box::new(out.remove(1));
        c.key = Box::new(out.remove(0));
        Ok(c)
    }

    fn fold_stmt_function_def(&mut self, f: ast::StmtFunctionDef) -> Folded<ast::StmtFunctionDef> {
        self.in_function += 1;
        let f = fold::fold_stmt_function_def(self, f);
        self.in_function -= 1;
        f
    }

    fn fold_expr_lambda(&mut self, l: ast::ExprLambda) -> Folded<ast::ExprLambda> {
        self.in_function += 1;
        let l = fold::fold_expr_lambda(self, l);
        self.in_function -= 1;
        l
    }
}
