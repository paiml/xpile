//! #2481: this reader and the writers make up names such as `__chain`. A name
//! of that form in the source would be hidden by one, so it is renamed first.

use rustpython_ast::fold::{self, Fold};
use rustpython_parser::{ast, text_size::TextRange as R};
use std::collections::{HashMap, HashSet};
use xpile_frontend::FrontendError;

/// `__chain` could be a made-up name. `__init__` could not, and the last two
/// are globals of the WASM output, which hide nothing in a function.
fn could_be_made_up(name: &str) -> bool {
    name.starts_with("__") && !name.ends_with("__") && !matches!(name, "__heap_ptr" | "__alloc")
}

/// The names of the source that were changed, new to old.
pub(crate) struct Renamed(HashMap<String, String>);

impl Renamed {
    /// `error`, with the names that the source has.
    pub(crate) fn in_source_terms(&self, error: FrontendError) -> FrontendError {
        let restore = |mut text: String| {
            // A longer name can start with a shorter one.
            let mut names: Vec<_> = self.0.iter().collect();
            names.sort_by_key(|(new, _)| std::cmp::Reverse(new.len()));
            for (new, old) in names {
                text = text.replace(new, old);
            }
            text
        };
        match error {
            FrontendError::Parse(text) => FrontendError::Parse(restore(text)),
            FrontendError::Lower(text) => FrontendError::Lower(restore(text)),
            other => other,
        }
    }
}

#[derive(Default)]
struct Walk {
    /// Names others can see: these stay as they are.
    kept: HashSet<String>,
    /// The functions of the program: a keyword in a call of one is a parameter.
    functions: HashSet<String>,
    /// Old to new. Empty while the names are collected.
    new_names: HashMap<String, String>,
    /// The names that a function binds.
    bound: HashSet<String>,
    seen: HashSet<String>,
    renaming: bool,
    /// How many functions the walk is in.
    depth: usize,
}

impl Walk {
    fn name(&mut self, name: &mut ast::Identifier) {
        if self.renaming {
            if let Some(new) = self.new_names.get(name.as_str()) {
                *name = new.as_str().into();
            }
        } else {
            self.seen.insert(name.to_string());
        }
    }

    fn binding(&mut self, name: &mut ast::Identifier) {
        if self.depth > 0 {
            self.bound.insert(name.to_string());
        } else if name.starts_with("__wasm_") {
            // The WASM writer refuses such a name for the module, and says why.
            self.kept.insert(name.to_string());
        }
        self.name(name);
    }

    fn function(
        &mut self,
        mut f: ast::StmtFunctionDef,
        method: bool,
    ) -> Result<ast::StmtFunctionDef, String> {
        if !method {
            self.functions.insert(f.name.to_string());
            if self.depth == 0 {
                self.kept.insert(f.name.to_string());
            }
            self.binding(&mut f.name);
        }
        f.decorator_list = self.fold(f.decorator_list)?;
        f.returns = self.fold(f.returns)?;
        self.depth += 1;
        f.args = self.fold(f.args)?;
        f.body = self.fold(f.body)?;
        self.depth -= 1;
        Ok(f)
    }
}

impl Fold<R> for Walk {
    type TargetU = R;
    type Error = String;
    type UserContext = ();
    fn will_map_user(&mut self, _: &R) {}
    fn map_user(&mut self, user: R, _: ()) -> Result<R, String> {
        Ok(user)
    }

    fn fold_stmt(&mut self, node: ast::Stmt) -> Result<ast::Stmt, String> {
        match node {
            ast::Stmt::FunctionDef(f) => self.function(f, false).map(ast::Stmt::FunctionDef),
            ast::Stmt::ClassDef(mut c) => {
                self.kept.insert(c.name.to_string());
                c.decorator_list = self.fold(c.decorator_list)?;
                c.bases = self.fold(c.bases)?;
                c.keywords = self.fold(c.keywords)?;
                let body = std::mem::take(&mut c.body);
                for stmt in body {
                    // Fields and methods are attributes: they hide nothing.
                    c.body.push(match stmt {
                        ast::Stmt::FunctionDef(f) => {
                            ast::Stmt::FunctionDef(self.function(f, true)?)
                        }
                        field => field,
                    });
                }
                Ok(ast::Stmt::ClassDef(c))
            }
            ast::Stmt::Global(mut g) => {
                g.names.iter_mut().for_each(|n| self.name(n));
                Ok(ast::Stmt::Global(g))
            }
            ast::Stmt::Nonlocal(mut n) => {
                n.names.iter_mut().for_each(|n| self.name(n));
                Ok(ast::Stmt::Nonlocal(n))
            }
            _ => fold::fold_stmt(self, node),
        }
    }

    fn fold_alias(&mut self, node: ast::Alias) -> Result<ast::Alias, String> {
        let name = node.asname.as_ref().unwrap_or(&node.name);
        self.kept.insert(name.to_string());
        Ok(node)
    }

    fn fold_arg(&mut self, mut node: ast::Arg) -> Result<ast::Arg, String> {
        self.binding(&mut node.arg);
        fold::fold_arg(self, node)
    }

    fn fold_excepthandler(
        &mut self,
        node: ast::ExceptHandler,
    ) -> Result<ast::ExceptHandler, String> {
        let ast::ExceptHandler::ExceptHandler(mut h) = node;
        h.name.iter_mut().for_each(|n| self.binding(n));
        fold::fold_excepthandler(self, ast::ExceptHandler::ExceptHandler(h))
    }

    fn fold_pattern(&mut self, mut node: ast::Pattern) -> Result<ast::Pattern, String> {
        let captured = match &mut node {
            ast::Pattern::MatchAs(p) => p.name.as_mut(),
            ast::Pattern::MatchStar(p) => p.name.as_mut(),
            ast::Pattern::MatchMapping(p) => p.rest.as_mut(),
            _ => None,
        };
        captured.into_iter().for_each(|n| self.binding(n));
        fold::fold_pattern(self, node)
    }

    fn fold_expr(&mut self, mut node: ast::Expr) -> Result<ast::Expr, String> {
        match &mut node {
            ast::Expr::Name(n) if matches!(n.ctx, ast::ExprContext::Load) => self.name(&mut n.id),
            ast::Expr::Name(n) => self.binding(&mut n.id),
            ast::Expr::Call(c) => {
                // Elsewhere a keyword is a field or a key, as in `dict(__k=1)`.
                let of_a_parameter = match c.func.as_ref() {
                    ast::Expr::Name(f) => self.functions.contains(f.id.as_str()),
                    ast::Expr::Attribute(a) => a.attr.as_str() != "format",
                    _ => false,
                };
                if of_a_parameter {
                    let keywords = c.keywords.iter_mut();
                    keywords
                        .filter_map(|k| k.arg.as_mut())
                        .for_each(|n| self.name(n));
                }
            }
            // A lambda binds its parameters wherever it stands.
            ast::Expr::Lambda(_) => {
                self.depth += 1;
                let out = fold::fold_expr(self, node);
                self.depth -= 1;
                return out;
            }
            _ => {}
        }
        fold::fold_expr(self, node)
    }
}

/// Renames in `suite` each name that a made-up one could hide. `source` is the
/// text of the program: no new name occurs in it.
pub(crate) fn rename(source: &str, suite: &mut ast::Suite) -> Result<Renamed, FrontendError> {
    if !source.contains("__") {
        return Ok(Renamed(HashMap::new()));
    }
    let mut walk = Walk::default();
    walk.fold(suite.clone()).map_err(FrontendError::Lower)?;
    let taken = |name: &&String| could_be_made_up(name);
    let mut hidden: Vec<_> = walk.bound.intersection(&walk.kept).filter(taken).collect();
    hidden.sort();
    if let Some(name) = hidden.first() {
        return Err(FrontendError::Lower(format!(
            "the name `{name}` is bound both in a function and as a function, a class or an \
             import: names that start with `__` cannot be hidden here; rename one of them"
        )));
    }
    for old in walk.seen.difference(&walk.kept).filter(taken) {
        let mut new = format!("py{old}");
        while source.contains(&new) {
            new.insert(2, 'y');
        }
        walk.new_names.insert(old.clone(), new);
    }
    walk.renaming = true;
    *suite = walk
        .fold(std::mem::take(suite))
        .map_err(FrontendError::Lower)?;
    let back = walk.new_names.into_iter().map(|(old, new)| (new, old));
    Ok(Renamed(back.collect()))
}
