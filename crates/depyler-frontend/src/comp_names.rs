//! The variables of a comprehension.
//!
//! In Python they have a scope of their own. The lowering turns a comprehension
//! into loops of the function, where `{x + y for x in a for y in b}` would share
//! `y` with the function's own `y`: Rust with an undeclared name, or, on WASM, a
//! silent overwrite. So where the function, or the module around it, binds the
//! same name, the comprehension's variable gets a new one.

use rustpython_ast::fold::{self, Fold};
use rustpython_parser::{ast, text_size::TextRange as R};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;

type Folded<T> = Result<T, Infallible>;

fn done<T>(f: Folded<T>) -> T {
    match f {
        Ok(t) => t,
        Err(never) => match never {},
    }
}

/// Rename each comprehension variable that shares its name with a variable
/// outside the comprehension.
pub(crate) fn separate(suite: Vec<ast::Stmt>) -> Vec<ast::Stmt> {
    let mut module = Names::default();
    for s in &suite {
        match s {
            ast::Stmt::FunctionDef(f) => drop(module.bound.insert(f.name.to_string())),
            ast::Stmt::ClassDef(c) => drop(module.bound.insert(c.name.to_string())),
            s => drop(done(module.fold_stmt(s.clone()))),
        }
    }
    let mut all = Names::default();
    for s in &suite {
        done(all.fold_stmt(s.clone()));
    }
    let mut rename = Rename {
        module: module.bound,
        used: all.used,
        outside: HashSet::new(),
        renamed: HashMap::new(),
        next: 0,
    };
    suite
        .into_iter()
        .map(|s| done(rename.fold_stmt(s)))
        .collect()
}

fn params(a: &ast::Arguments) -> impl Iterator<Item = String> + '_ {
    let typed = a.posonlyargs.iter().chain(&a.args).chain(&a.kwonlyargs);
    let rest = a.vararg.as_deref().into_iter().chain(a.kwarg.as_deref());
    typed.map(|p| &p.def).chain(rest).map(|p| p.arg.to_string())
}

/// Names bound outside any comprehension, and every name that occurs.
#[derive(Default)]
struct Names {
    bound: HashSet<String>,
    used: HashSet<String>,
    in_target: bool,
}

impl Fold<R> for Names {
    type TargetU = R;
    type Error = Infallible;
    type UserContext = ();
    fn will_map_user(&mut self, _: &R) {}
    fn map_user(&mut self, user: R, (): ()) -> Folded<R> {
        Ok(user)
    }

    fn fold_expr_name(&mut self, n: ast::ExprName) -> Folded<ast::ExprName> {
        self.used.insert(n.id.to_string());
        if n.ctx == ast::ExprContext::Store && !self.in_target {
            self.bound.insert(n.id.to_string());
        }
        Ok(n)
    }

    fn fold_arguments(&mut self, a: ast::Arguments) -> Folded<ast::Arguments> {
        self.used.extend(params(&a));
        self.bound.extend(params(&a));
        fold::fold_arguments(self, a)
    }

    fn fold_comprehension(&mut self, c: ast::Comprehension) -> Folded<ast::Comprehension> {
        let outer = std::mem::replace(&mut self.in_target, true);
        self.fold_expr(c.target.clone())?;
        self.in_target = outer;
        self.fold_expr(c.iter.clone())?;
        for e in &c.ifs {
            self.fold_expr(e.clone())?;
        }
        Ok(c)
    }
}

struct Rename {
    module: HashSet<String>,
    used: HashSet<String>,
    /// Names bound outside the comprehensions of the current function.
    outside: HashSet<String>,
    /// The new names in force here.
    renamed: HashMap<String, String>,
    next: usize,
}

impl Rename {
    fn fresh(&mut self) -> String {
        loop {
            let name = format!("__cv{}", self.next);
            self.next += 1;
            if !self.used.contains(&name) {
                return name;
            }
        }
    }

    /// Fold the clauses of one comprehension, then `parts`, what it yields.
    fn comprehension(
        &mut self,
        generators: Vec<ast::Comprehension>,
        parts: Vec<ast::Expr>,
    ) -> Folded<(Vec<ast::Comprehension>, Vec<ast::Expr>)> {
        let before = self.renamed.clone();
        // Python evaluates the first iterable outside the comprehension.
        let mut first = match generators.first() {
            Some(g) => Some(self.fold_expr(g.iter.clone())?),
            None => None,
        };
        let mut targets = Names::default();
        for g in &generators {
            targets.fold_expr(g.target.clone())?;
        }
        let mut names: Vec<_> = targets.bound.into_iter().collect();
        names.sort();
        for name in names {
            if name != "_" && (self.outside.contains(&name) || self.module.contains(&name)) {
                let fresh = self.fresh();
                self.renamed.insert(name, fresh);
            } else {
                self.renamed.remove(&name);
            }
        }
        let mut clauses = Vec::with_capacity(generators.len());
        for mut g in generators {
            g.iter = match first.take() {
                Some(done) => done,
                None => self.fold_expr(g.iter)?,
            };
            g.target = self.fold_expr(g.target)?;
            g.ifs = g
                .ifs
                .into_iter()
                .map(|e| self.fold_expr(e))
                .collect::<Folded<_>>()?;
            clauses.push(g);
        }
        let parts = parts
            .into_iter()
            .map(|e| self.fold_expr(e))
            .collect::<Folded<_>>()?;
        self.renamed = before;
        Ok((clauses, parts))
    }

    fn one(
        &mut self,
        generators: Vec<ast::Comprehension>,
        elt: ast::Expr,
    ) -> Folded<(Vec<ast::Comprehension>, Box<ast::Expr>)> {
        let (generators, mut parts) = self.comprehension(generators, vec![elt])?;
        Ok((generators, Box::new(parts.remove(0))))
    }
}

impl Fold<R> for Rename {
    type TargetU = R;
    type Error = Infallible;
    type UserContext = ();
    fn will_map_user(&mut self, _: &R) {}
    fn map_user(&mut self, user: R, (): ()) -> Folded<R> {
        Ok(user)
    }

    fn fold_stmt_function_def(&mut self, f: ast::StmtFunctionDef) -> Folded<ast::StmtFunctionDef> {
        let mut names = Names::default();
        names.fold_stmt_function_def(f.clone())?;
        names.bound.extend(self.outside.iter().cloned());
        let outside = std::mem::replace(&mut self.outside, names.bound);
        let f = fold::fold_stmt_function_def(self, f);
        self.outside = outside;
        f
    }

    fn fold_expr_name(&mut self, mut n: ast::ExprName) -> Folded<ast::ExprName> {
        if let Some(new) = self.renamed.get(n.id.as_str()) {
            n.id = ast::Identifier::new(new);
        }
        Ok(n)
    }

    fn fold_expr_lambda(&mut self, mut l: ast::ExprLambda) -> Folded<ast::ExprLambda> {
        let own: Vec<_> = params(&l.args).collect();
        *l.args = self.fold_arguments(*l.args)?;
        let before = self.renamed.clone();
        self.renamed.retain(|name, _| !own.contains(name));
        *l.body = self.fold_expr(*l.body)?;
        self.renamed = before;
        Ok(l)
    }

    fn fold_expr_list_comp(&mut self, mut c: ast::ExprListComp) -> Folded<ast::ExprListComp> {
        (c.generators, c.elt) = self.one(c.generators, *c.elt)?;
        Ok(c)
    }

    fn fold_expr_set_comp(&mut self, mut c: ast::ExprSetComp) -> Folded<ast::ExprSetComp> {
        (c.generators, c.elt) = self.one(c.generators, *c.elt)?;
        Ok(c)
    }

    fn fold_expr_generator_exp(
        &mut self,
        mut c: ast::ExprGeneratorExp,
    ) -> Folded<ast::ExprGeneratorExp> {
        (c.generators, c.elt) = self.one(c.generators, *c.elt)?;
        Ok(c)
    }

    fn fold_expr_dict_comp(&mut self, mut c: ast::ExprDictComp) -> Folded<ast::ExprDictComp> {
        let (generators, mut parts) = self.comprehension(c.generators, vec![*c.key, *c.value])?;
        c.generators = generators;
        *c.value = parts.remove(1);
        *c.key = parts.remove(0);
        Ok(c)
    }
}
