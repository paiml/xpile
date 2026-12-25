//! #2484: the reader knows a builtin by its name alone. Where the module binds
//! such a name for itself, a call of it is refused.

use rustpython_ast::fold::{self, Fold};
use rustpython_parser::{ast, text_size::TextRange as R};
use std::collections::HashSet;
use xpile_frontend::FrontendError;

const RESERVED: &str = "abs aiter all anext any ascii bin bool breakpoint bytearray bytes \
    callable chr classmethod compile complex delattr dict dir divmod enumerate eval exec filter \
    float format frozenset getattr globals hasattr hash help hex id input int isinstance \
    issubclass iter len list locals map max memoryview min next object oct open ord pow print \
    property range repr reversed round set setattr slice sorted staticmethod str sum super tuple \
    type vars zip dataclass Enum";

/// One walk, run twice: to collect what the module binds, then to refuse.
#[derive(Default)]
struct Walk {
    module: HashSet<String>,
    /// How many functions and classes are around the walk.
    depth: usize,
    checking: bool,
}

impl Walk {
    fn bind(&mut self, name: &str) {
        if !self.checking && self.depth == 0 {
            self.module.insert(name.to_string());
        }
    }

    /// An import under the thing's own name binds nothing new.
    fn import(&mut self, alias: &ast::Alias, relative: bool) {
        let name = alias.asname.as_ref().unwrap_or(&alias.name).as_str();
        if relative || name != alias.name.as_str() {
            self.bind(name);
        }
    }

    fn refuse(&self, used: &ast::Expr) -> Result<(), String> {
        let name = match used {
            ast::Expr::Call(c) => return self.refuse(&c.func),
            ast::Expr::Name(n) if self.checking => n.id.as_str(),
            _ => return Ok(()),
        };
        // A relative `import *` may bind any name.
        let bound = self.module.contains(name) || self.module.contains("*");
        if bound && RESERVED.split_whitespace().any(|r| r == name) {
            return Err(format!(
                "the name `{name}`, which the reader can take for another, cannot be used here: \
                 this module binds it (or may, by a relative `import *`)"
            ));
        }
        Ok(())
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
        let (name, uses) = match &node {
            ast::Stmt::FunctionDef(f) => (&f.name, f.decorator_list.iter().chain(&[])),
            ast::Stmt::ClassDef(c) => (&c.name, c.decorator_list.iter().chain(&c.bases)),
            ast::Stmt::Import(i) => {
                i.names.iter().for_each(|a| self.import(a, false));
                return Ok(node);
            }
            ast::Stmt::ImportFrom(i) => {
                let relative = i.level.as_ref().is_some_and(|l| l.to_u32() > 0);
                i.names.iter().for_each(|a| self.import(a, relative));
                return Ok(node);
            }
            _ => return fold::fold_stmt(self, node),
        };
        let mut uses = uses;
        uses.try_for_each(|used| self.refuse(used))?;
        self.bind(name);
        self.depth += 1;
        let out = fold::fold_stmt(self, node);
        self.depth -= 1;
        out
    }

    fn fold_expr(&mut self, node: ast::Expr) -> Result<ast::Expr, String> {
        match &node {
            ast::Expr::Name(n) if !matches!(n.ctx, ast::ExprContext::Load) => self.bind(&n.id),
            ast::Expr::Call(c) => self.refuse(&c.func)?,
            _ => {}
        }
        fold::fold_expr(self, node)
    }
}

pub(crate) fn check(suite: &[ast::Stmt]) -> Result<(), FrontendError> {
    let mut walk = Walk::default();
    for checking in [false, true] {
        walk.checking = checking;
        walk.fold(suite.to_vec()).map_err(FrontendError::Lower)?;
    }
    Ok(())
}
