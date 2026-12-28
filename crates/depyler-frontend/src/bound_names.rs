//! #2484: the reader knows a builtin by its name alone. Where the program binds
//! such a name for itself, a call of it is refused.

use rustpython_ast::fold::{self, Fold};
use rustpython_ast::Ranged;
use rustpython_parser::{ast, lexer::lex, text_size::TextRange as R, Mode, Tok};
use std::collections::HashSet;
use unicode_normalization::{is_nfkc, UnicodeNormalization};
use xpile_frontend::FrontendError;

const RESERVED: &str = "abs aiter all anext any ascii bin bool breakpoint bytearray bytes \
    callable chr classmethod compile complex delattr dict dir divmod enumerate eval exec filter \
    float format frozenset getattr globals hasattr hash help hex id input int isinstance \
    issubclass iter len list locals map max memoryview min next object oct open ord pow print \
    property range repr reversed round set setattr slice sorted staticmethod str sum super tuple \
    type vars zip dataclass Enum \
    BaseException BaseExceptionGroup GeneratorExit KeyboardInterrupt SystemExit Exception \
    ArithmeticError FloatingPointError OverflowError ZeroDivisionError AssertionError \
    AttributeError BufferError EOFError ImportError ModuleNotFoundError LookupError IndexError \
    KeyError MemoryError NameError UnboundLocalError OSError BlockingIOError ChildProcessError \
    ConnectionError BrokenPipeError ConnectionAbortedError ConnectionRefusedError \
    ConnectionResetError FileExistsError FileNotFoundError InterruptedError IsADirectoryError \
    NotADirectoryError PermissionError ProcessLookupError TimeoutError ReferenceError \
    RuntimeError NotImplementedError RecursionError PythonFinalizationError StopAsyncIteration \
    StopIteration SyntaxError IndentationError TabError SystemError TypeError ValueError \
    UnicodeError UnicodeDecodeError UnicodeEncodeError UnicodeTranslateError Warning BytesWarning \
    DeprecationWarning EncodingWarning FutureWarning ImportWarning PendingDeprecationWarning \
    ResourceWarning RuntimeWarning SyntaxWarning UnicodeWarning UserWarning ExceptionGroup \
    EnvironmentError IOError";

/// The modules whose attributes the reader reads by the module's name.
const MODULES: [&str; 2] = ["math", "subprocess"];

/// The names that the reader takes for a type in an annotation.
const TYPES: &str = "int float str bool bytes list dict set tuple frozenset \
    List Dict Set Tuple FrozenSet Optional";

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Body,
    Class,
    Comprehension,
}

/// One walk, run twice: to collect what each scope binds, then to refuse.
#[derive(Default)]
struct Walk<'s> {
    /// What each scope binds, in the order the walk meets them; the module is first.
    scopes: Vec<HashSet<String>>,
    /// The scopes around the walk, outermost first.
    open: Vec<(usize, Scope)>,
    next: usize,
    checking: bool,
    source: &'s str,
    /// The functions around the walk, outermost first.
    functions: Vec<String>,
}

impl Walk<'_> {
    fn bind(&mut self, name: &str) {
        if let (false, Some(&(scope, _))) = (self.checking, self.open.last()) {
            self.scopes[scope].insert(name.to_string());
        }
    }

    /// Whether the program binds `name` where the walk is, or may do so.
    fn binds(&self, name: &str) -> bool {
        // A relative `import *` may bind any name.
        self.binds_one_of(&[name, "*"])
    }

    fn binds_one_of(&self, names: &[&str]) -> bool {
        self.open
            .iter()
            .rev()
            .enumerate()
            .any(|(out, &(scope, kind))| {
                // A class body is seen only by the code directly in it.
                let bound = &self.scopes[scope];
                (out == 0 || kind != Scope::Class) && names.iter().any(|&n| bound.contains(n))
            })
    }

    /// Walks `run` in a new scope that holds `names`.
    fn scoped<'a>(
        &mut self,
        kind: Scope,
        names: impl IntoIterator<Item = &'a str>,
        run: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if !self.checking {
            self.scopes.push(HashSet::new());
        }
        self.open.push((self.next, kind));
        self.next += 1;
        names.into_iter().for_each(|n| self.bind(n));
        let out = run(self);
        self.open.pop();
        out
    }

    /// The first iterable is evaluated outside; the rest has a scope of its own.
    fn comprehension(
        &mut self,
        generators: &[ast::Comprehension],
        elements: Vec<ast::Expr>,
    ) -> Result<(), String> {
        let Some((first, rest)) = generators.split_first() else {
            return Ok(());
        };
        self.fold(first.iter.clone())?;
        self.scoped(Scope::Comprehension, [], |w| {
            w.fold(first.target.clone())?;
            w.fold(first.ifs.clone())?;
            w.fold(rest.to_vec())?;
            w.fold(elements).map(drop)
        })
    }

    /// A name imported from a module under its own name binds nothing new. A
    /// whole module does so only if the reader means that very module.
    fn import(&mut self, alias: &ast::Alias, whole: bool, relative: bool) {
        let name = alias.asname.as_ref().unwrap_or(&alias.name).as_str();
        let renamed = name != alias.name.as_str();
        // `import a.b` binds `a`.
        let name = name.split('.').next().unwrap_or(name);
        if relative || renamed || whole && !MODULES.contains(&name) {
            self.bind(name);
        }
    }

    /// `used` is called, or is a decorator or a base class.
    fn refuse(&self, used: &ast::Expr) -> Result<(), String> {
        match used {
            ast::Expr::Call(c) => self.refuse(&c.func),
            ast::Expr::Name(n) if RESERVED.split_whitespace().any(|r| r == n.id.as_str()) => {
                self.refuse_name(&n.id, n.range)
            }
            _ => Ok(()),
        }
    }

    /// `used` is a value in a place where the reader gives names a meaning.
    fn refuse_value(&self, used: &ast::Expr) -> Result<(), String> {
        match used {
            ast::Expr::Tuple(t) => t.elts.iter().try_for_each(|e| self.refuse_value(e)),
            ast::Expr::Attribute(a) => self.refuse_value(&a.value),
            _ => self.refuse(used),
        }
    }

    /// The reader reads the callee of a call, and some of what it is passed.
    fn call(&self, c: &ast::ExprCall) -> Result<(), String> {
        self.refuse(&c.func)?;
        let callee = match c.func.as_ref() {
            ast::Expr::Name(n) => n.id.as_str(),
            ast::Expr::Attribute(a) if a.attr.as_str() == "sort" => "sort",
            _ => return Ok(()),
        };
        let passed = match callee {
            "map" | "filter" => c.args.first(),
            "isinstance" => c.args.get(1),
            _ => None,
        };
        passed.map_or(Ok(()), |arg| self.refuse_value(arg))?;
        if !matches!(callee, "sorted" | "min" | "max" | "sort") {
            return Ok(());
        }
        let mut keys = c
            .keywords
            .iter()
            .filter(|k| k.arg.as_deref() == Some("key"));
        keys.try_for_each(|k| self.refuse_value(&k.value))
    }

    /// `annotation` is read as a type. One that Python does not evaluate, as
    /// `local` is, can only name what the module binds. An `import *` is taken
    /// to leave the types alone: most programs that have one use `int`.
    fn annotation(&self, annotation: &ast::Expr, local: bool) -> Result<(), String> {
        let read = |name: &str| {
            let known = TYPES.split_whitespace().any(|t| t == name);
            if known && self.binds_one_of(&[name]) && (!local || self.scopes[0].contains(name)) {
                return self.refuse_name(name, annotation.range());
            }
            Ok(())
        };
        match annotation {
            ast::Expr::Name(n) => read(&n.id),
            ast::Expr::Constant(c) => c.value.as_str().map_or(Ok(()), |s| read(s)),
            ast::Expr::Subscript(s) => {
                self.annotation(&s.value, local)?;
                self.annotation(&s.slice, local)
            }
            ast::Expr::Tuple(t) => t.elts.iter().try_for_each(|e| self.annotation(e, local)),
            ast::Expr::List(t) => t.elts.iter().try_for_each(|e| self.annotation(e, local)),
            ast::Expr::BinOp(b) => {
                self.annotation(&b.left, local)?;
                self.annotation(&b.right, local)
            }
            _ => Ok(()),
        }
    }

    fn refuse_name(&self, name: &str, at: R) -> Result<(), String> {
        if self.checking && self.binds(name) {
            return Err(format!(
                "the name `{name}`, which the reader can take for another, cannot be used here: \
                 this program binds it (or may, by a relative `import *`), {}",
                self.place(at)
            ));
        }
        Ok(())
    }

    fn place(&self, at: R) -> String {
        let line = line_of(self.source, at.start().to_usize());
        match self.functions.last() {
            Some(function) => format!("in function `{function}`, line {line}"),
            None => format!("line {line}"),
        }
    }
}

fn line_of(source: &str, offset: usize) -> usize {
    let before = source.bytes().take(offset);
    before.filter(|&b| b == b'\n').count() + 1
}

/// Python reads a name in its normal form (NFKC): `\u{ff4c}en` is `len`.
fn not_normal(name: &str, line: usize) -> String {
    let normal: String = name.nfkc().collect();
    format!("Python reads the name `{name}` as `{normal}`; write it so, line {line}")
}

/// Whether `e` is `type(...)`.
fn is_type_of(e: &ast::Expr) -> bool {
    let ast::Expr::Call(c) = e else { return false };
    matches!(c.func.as_ref(), ast::Expr::Name(n) if n.id.as_str() == "type")
}

fn type_param(p: &ast::TypeParam) -> &str {
    match p {
        ast::TypeParam::TypeVar(t) => &t.name,
        ast::TypeParam::ParamSpec(t) => &t.name,
        ast::TypeParam::TypeVarTuple(t) => &t.name,
    }
}

fn params(a: &ast::Arguments) -> impl Iterator<Item = &str> {
    let typed = a.posonlyargs.iter().chain(&a.args).chain(&a.kwonlyargs);
    let rest = a.vararg.as_deref().into_iter().chain(a.kwarg.as_deref());
    typed.map(|p| &p.def).chain(rest).map(|p| p.arg.as_str())
}

impl Fold<R> for Walk<'_> {
    type TargetU = R;
    type Error = String;
    type UserContext = ();
    fn will_map_user(&mut self, _: &R) {}
    fn map_user(&mut self, user: R, _: ()) -> Result<R, String> {
        Ok(user)
    }

    fn fold_stmt(&mut self, node: ast::Stmt) -> Result<ast::Stmt, String> {
        match &node {
            ast::Stmt::AsyncFunctionDef(f) => {
                let f = f.clone();
                self.fold_stmt(ast::Stmt::FunctionDef(ast::StmtFunctionDef {
                    name: f.name,
                    args: f.args,
                    body: f.body,
                    decorator_list: f.decorator_list,
                    returns: f.returns,
                    type_comment: f.type_comment,
                    type_params: f.type_params,
                    range: f.range,
                }))?;
            }
            ast::Stmt::FunctionDef(f) => {
                f.decorator_list.iter().try_for_each(|d| self.refuse(d))?;
                self.bind(&f.name);
                // Python evaluates these outside the function.
                self.fold(f.decorator_list.clone())?;
                self.fold(f.args.clone())?;
                let returns = f.returns.iter();
                returns
                    .clone()
                    .try_for_each(|r| self.annotation(r, false))?;
                self.fold(f.returns.clone())?;
                let names = params(&f.args).chain(f.type_params.iter().map(type_param));
                self.functions.push(f.name.to_string());
                self.scoped(Scope::Body, names, |w| w.fold(f.body.clone()).map(drop))?;
                self.functions.pop();
            }
            ast::Stmt::ClassDef(c) => {
                let mut uses = c.decorator_list.iter().chain(&c.bases);
                uses.try_for_each(|used| self.refuse(used))?;
                self.bind(&c.name);
                self.fold(c.decorator_list.clone())?;
                // Unlike the class body, its methods see the type parameters.
                self.scoped(Scope::Body, c.type_params.iter().map(type_param), |w| {
                    w.fold(c.bases.clone())?;
                    w.fold(c.keywords.clone())?;
                    w.scoped(Scope::Class, [], |w| w.fold(c.body.clone()).map(drop))
                })?;
            }
            ast::Stmt::AnnAssign(a) => {
                self.annotation(&a.annotation, true)?;
                return fold::fold_stmt(self, node);
            }
            ast::Stmt::Raise(r) => {
                let mut raised = r.exc.iter().chain(&r.cause);
                raised.try_for_each(|used| self.refuse_value(used))?;
                return fold::fold_stmt(self, node);
            }
            ast::Stmt::Global(g) if !self.checking => {
                // The name is then the module's.
                let names = g.names.iter().map(ToString::to_string);
                self.scopes[0].extend(names);
            }
            ast::Stmt::Import(i) => i.names.iter().for_each(|a| self.import(a, true, false)),
            ast::Stmt::ImportFrom(i) => {
                let relative = i.level.as_ref().is_some_and(|l| l.to_u32() > 0);
                i.names.iter().for_each(|a| self.import(a, false, relative));
            }
            _ => return fold::fold_stmt(self, node),
        }
        Ok(node)
    }

    fn fold_arg(&mut self, node: ast::Arg) -> Result<ast::Arg, String> {
        let mut annotation = node.annotation.iter();
        annotation.try_for_each(|a| self.annotation(a, false))?;
        fold::fold_arg(self, node)
    }

    fn fold_excepthandler(
        &mut self,
        node: ast::ExceptHandler,
    ) -> Result<ast::ExceptHandler, String> {
        let ast::ExceptHandler::ExceptHandler(h) = &node;
        h.type_
            .iter()
            .try_for_each(|used| self.refuse_value(used))?;
        h.name.iter().for_each(|n| self.bind(n));
        fold::fold_excepthandler(self, node)
    }

    fn fold_pattern(&mut self, node: ast::Pattern) -> Result<ast::Pattern, String> {
        let captured = match &node {
            ast::Pattern::MatchAs(p) => p.name.as_ref(),
            ast::Pattern::MatchStar(p) => p.name.as_ref(),
            ast::Pattern::MatchMapping(p) => p.rest.as_ref(),
            _ => None,
        };
        captured.iter().for_each(|n| self.bind(n));
        fold::fold_pattern(self, node)
    }

    fn fold_expr(&mut self, node: ast::Expr) -> Result<ast::Expr, String> {
        match &node {
            // The text of an f-string is no token of its own.
            ast::Expr::Name(n) if !is_nfkc(&n.id) => {
                let line = line_of(self.source, n.range.start().to_usize());
                return Err(not_normal(&n.id, line));
            }
            ast::Expr::Name(n) if !matches!(n.ctx, ast::ExprContext::Load) => self.bind(&n.id),
            ast::Expr::NamedExpr(n) => {
                // A walrus binds outside of the comprehensions it is in.
                let mut open = self.open.iter().rev();
                let body = open.find(|(_, kind)| *kind != Scope::Comprehension);
                if let (false, Some(&(scope, _)), ast::Expr::Name(name)) =
                    (self.checking, body, n.target.as_ref())
                {
                    self.scopes[scope].insert(name.id.to_string());
                }
                self.fold((*n.value).clone())?;
                return Ok(node);
            }
            ast::Expr::Call(c) => self.call(c)?,
            ast::Expr::Compare(c) => {
                // `type(x) == T`: the reader reads `T` as the type it names.
                let mut sides = std::iter::once(c.left.as_ref()).chain(&c.comparators);
                if sides.clone().any(is_type_of) {
                    sides.try_for_each(|used| self.refuse_value(used))?;
                }
            }
            ast::Expr::Attribute(a) => match a.value.as_ref() {
                ast::Expr::Name(n) if MODULES.contains(&n.id.as_str()) => {
                    self.refuse_name(&n.id, n.range)?
                }
                _ => {}
            },
            ast::Expr::Lambda(l) => {
                self.fold(l.args.clone())?;
                let body = (*l.body).clone();
                self.scoped(Scope::Body, params(&l.args), |w| w.fold(body).map(drop))?;
                return Ok(node);
            }
            ast::Expr::ListComp(c) => {
                self.comprehension(&c.generators, vec![(*c.elt).clone()])?;
                return Ok(node);
            }
            ast::Expr::SetComp(c) => {
                self.comprehension(&c.generators, vec![(*c.elt).clone()])?;
                return Ok(node);
            }
            ast::Expr::GeneratorExp(c) => {
                self.comprehension(&c.generators, vec![(*c.elt).clone()])?;
                return Ok(node);
            }
            ast::Expr::DictComp(c) => {
                let pair = vec![(*c.key).clone(), (*c.value).clone()];
                self.comprehension(&c.generators, pair)?;
                return Ok(node);
            }
            _ => {}
        }
        fold::fold_expr(self, node)
    }
}

pub(crate) fn check(source: &str, suite: &[ast::Stmt]) -> Result<(), FrontendError> {
    // The parser has reported any error of the lexer.
    for (token, at) in lex(source, Mode::Module).flatten() {
        if let Tok::Name { name } = token {
            if !is_nfkc(&name) {
                let line = line_of(source, at.start().to_usize());
                return Err(FrontendError::Lower(not_normal(&name, line)));
            }
        }
    }
    let mut walk = Walk {
        source,
        ..Walk::default()
    };
    for checking in [false, true] {
        (walk.checking, walk.next) = (checking, 0);
        let module = |w: &mut Walk| w.fold(suite.to_vec()).map(drop);
        walk.scoped(Scope::Body, [], module)
            .map_err(FrontendError::Lower)?;
    }
    Ok(())
}
