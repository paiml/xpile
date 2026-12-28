//! The lift of lists, strings and dicts in linear memory (PMAT-952), and of a
//! float division.
//!
//! The backend writes each operation as one fixed run of instructions. A
//! run is a template here, and a run that no template matches is refused, as is
//! every other instruction on memory.
//!
//! A run with a value inside it is in two parts. The first part leaves a mark on
//! the operand stack: a call to a name with a space in it, which no WAT can hold.
//! No statement is accepted while a mark waits, and one that is left is refused.

use crate::types::{Kind, Known};
use crate::{ident, nothing_waits, refuse_memory};
use std::collections::HashMap;
use std::rc::Rc;
use xpile_frontend::FrontendError;
use xpile_meta_hir::{BinOp, Expr, FloatOp, Stmt, StrMethodOp, Type};

const ELEMENT: &str = "address of an element";
const END: &str = "address of the end";
const SLOT: &str = "address of a slot";
const OPEN: &str = "address of an open literal";
const BYTES: &str = "size of a string";
const TEXT: &str = "address of a text";
const NEW: &str = "address of a new string";
const PLACE: &str = "place in a new string";
const OFFSET: &str = "offset in a new string";
const ONE_CHARACTER: &str = "string of one character";
/// The literals: their parts wait for the types of the names.
pub(crate) const LIST: &str = "list literal";
pub(crate) const DICT: &str = "dict literal";

/// The free places that a new list or dict has after its elements.
const SLACK: usize = 16;
const HEADER: usize = 8;
const DICT_ENTRY: usize = 16;

const LEN: &str = "local.get ?xs i32.load i64.extend_i32_u";

const AT: &str = "local.set $__wasm_idx \
    local.get $__wasm_idx i64.const 0 i64.lt_s if \
    local.get $__wasm_idx local.get ?xs i32.load i64.extend_i32_u i64.add \
    local.set $__wasm_idx end \
    local.get $__wasm_idx i64.const 0 i64.lt_s \
    local.get ?xs i32.load i64.extend_i32_u local.get $__wasm_idx i64.le_s i32.or \
    if unreachable end \
    local.get ?xs i32.const 8 i32.add \
    local.get $__wasm_idx i32.wrap_i64 i32.const ?stride i32.mul i32.add";

const ENTRY: &str = "local.set $__wasm_idx local.get $__wasm_idx i64.const 0 i64.lt_s \
    local.get ?d i32.load";

const APPEND: &str = "local.get ?xs i32.load local.get ?xs i32.load offset=4 i32.ge_u \
    if unreachable end \
    local.get ?xs local.get ?xs i32.load i32.const ?stride i32.mul i32.add";

const APPENDED: &str = "?store offset=8 \
    local.get ?xs local.get ?xs i32.load i32.const 1 i32.add i32.store";

const LITERAL: &str = "i32.const ?bytes call $__alloc local.set $__wasm_list_dst \
    local.get $__wasm_list_dst i32.const ?len i32.store \
    local.get $__wasm_list_dst i32.const ?cap i32.store offset=4";

/// A float division: the divisor is kept, and zero stops the program.
const DIVIDE: &str = "local.set $__wasm_fdiv_d \
    local.get $__wasm_fdiv_d f64.const 0.0 f64.eq if unreachable end \
    local.get $__wasm_fdiv_d f64.div";

const DST: &str = "local.get $__wasm_list_dst";

const DICT_LITERAL: &str = "i32.const ?bytes call $__alloc local.set $__wasm_dict_dst \
    local.get $__wasm_dict_dst i32.const 0 i32.store \
    local.get $__wasm_dict_dst i32.const ?cap i32.store offset=4";

const DICT_DST: &str = "local.get $__wasm_dict_dst";

// A concatenation, in the order of its parts. `BYTES` and `TEXT` are of an
// operand, which the backend writes again for each use.
const JOIN: &str = "i32.const 8 i32.add call $__alloc local.set $__wasm_concat_dst";
const JOIN_DST: &str = "local.get $__wasm_concat_dst";
const JOIN_SIZED: &str = "i32.store i32.const 0 local.set $__wasm_concat_off";
const JOIN_PLACE: &str = "local.get $__wasm_concat_dst i32.const 8 i32.add \
    local.get $__wasm_concat_off i32.add";
const JOIN_OFFSET: &str = "local.get $__wasm_concat_off";
const JOIN_NEXT: &str = "i32.add local.set $__wasm_concat_off";
const PAST_HEADER: &str = "i32.const 8 i32.add";

const STR_LEN: &str = "call $__wasm_str_charlen i64.extend_i32_u";
const ORD_GUARD: &str = "call $__wasm_str_charlen i32.const 1 i32.ne if unreachable end";

/// What `toks` at `pos` gives for the names of `template`, in the order of their
/// first use, and the number of tokens. A name that comes twice gives the same.
fn matched<'t>(
    toks: &'t [String],
    pos: usize,
    template: &'static str,
) -> Option<(Vec<&'t str>, usize)> {
    let mut names: Vec<(&str, &str)> = Vec::new();
    let mut n = 0;
    for want in template.split_whitespace() {
        let got = toks.get(pos + n)?.as_str();
        n += 1;
        if !want.starts_with('?') {
            if want != got {
                return None;
            }
        } else if let Some((_, first)) = names.iter().find(|(name, _)| *name == want) {
            if *first != got {
                return None;
            }
        } else {
            names.push((want, got));
        }
    }
    Some((names.into_iter().map(|(_, got)| got).collect(), n))
}

/// The element that an instruction loads or stores, and its size.
fn element(instr: &str) -> Option<(Type, usize)> {
    match instr.split_once('.')?.0 {
        "i64" => Some((Type::I64, 8)),
        "f64" => Some((Type::F64, 8)),
        "i32" => Some((Type::Bool, 4)),
        _ => None,
    }
}

fn mark(what: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: what.into(),
        args,
    }
}

fn is_mark(e: Option<&Expr>, what: &str) -> bool {
    matches!(e, Some(Expr::Call { callee, .. }) if callee == what)
}

fn char_at(string: Expr, index: Expr) -> Expr {
    Expr::StrCharAt {
        string: Box::new(string),
        index: Box::new(index),
    }
}

/// The operands of the mark on the top of the stack.
fn take_mark(stack: &mut Vec<Expr>) -> Vec<Expr> {
    match stack.pop() {
        Some(Expr::Call { args, .. }) => args,
        _ => Vec::new(),
    }
}

/// A list literal that is not complete.
struct Literal {
    elems: Vec<Expr>,
    len: usize,
    stride: usize,
    ty: Option<Type>,
}

/// A dict literal that is not complete.
struct DictLiteral {
    parts: Vec<Expr>,
    len: usize,
    key: Option<Type>,
}

/// A concatenation that is not complete.
struct Join {
    operands: Vec<Expr>,
    sized: bool,
    copied: usize,
}

/// The string literals of the module, by the address in the text.
pub(crate) type Strings = Rc<HashMap<String, String>>;

/// The memory operations of one function.
#[derive(Default)]
pub(crate) struct Memory {
    strings: Strings,
    literal: Option<Literal>,
    dict: Option<DictLiteral>,
    join: Option<Join>,
    /// What an instruction showed of a value.
    pub(crate) shown: Vec<(Expr, Known)>,
    /// The operands of a concatenation. The text runs each one three times, and
    /// the lift runs it once.
    pub(crate) run_thrice: Vec<Expr>,
    /// The operands of `i32.eq` and `i32.ne`: these compare two addresses, and
    /// not what is there.
    pub(crate) compared: Vec<Expr>,
    /// What is known of each literal, in the order of the source.
    pub(crate) literals: Vec<Known>,
    /// The lists and dicts that the function changes in place.
    pub(crate) changed: Vec<String>,
}

impl Memory {
    pub(crate) fn new(strings: &Strings) -> Self {
        Self {
            strings: strings.clone(),
            ..Self::default()
        }
    }

    /// Lift one memory pattern at `pos`. `false`: there is none.
    pub(crate) fn step(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        stack: &mut Vec<Expr>,
        stmts: &mut Vec<Stmt>,
    ) -> Result<bool, FrontendError> {
        if self.join_step(toks, pos, stack)?
            || self.dict_step(toks, pos, stack, stmts)?
            || self.string_step(toks, pos, stack)?
        {
            return Ok(true);
        }
        if let Some((names, n)) = matched(toks, *pos, LEN) {
            let xs = Expr::Ident(ident(names[0]).to_string());
            self.shown.push((xs.clone(), Known::counted()));
            stack.push(Expr::Len(Box::new(xs)));
            *pos += n;
            return Ok(true);
        }
        if let Some((names, n)) = matched(toks, *pos, AT) {
            let index = crate::pop(stack, "a list index")?;
            *pos += n;
            let instr = toks.get(*pos).map_or("", String::as_str);
            let (ty, size) = element(instr).unwrap_or((Type::Unit, 0));
            if instr.ends_with(".load") && names[1] == size.to_string() {
                let xs = self.list(names[0], Some(ty));
                stack.push(Expr::Index {
                    collection: Box::new(xs),
                    index: Box::new(index),
                });
                *pos += 1;
            } else {
                let xs = self.list(names[0], None);
                stack.push(mark(ELEMENT, vec![xs, index, stride_of(names[1])?]));
            }
            return Ok(true);
        }
        if matched(toks, *pos, ENTRY).is_some() {
            return Err(refuse_memory("a loop over the entries of a dict"));
        }
        if let Some((names, n)) = matched(toks, *pos, APPEND) {
            nothing_waits(stack, "append")?;
            let xs = self.list(names[0], None);
            stack.push(mark(END, vec![xs, stride_of(names[1])?]));
            *pos += n;
            return Ok(true);
        }
        if let Some((names, n)) = matched(toks, *pos, LITERAL) {
            self.open_literal(names[0], names[1], names[2])?;
            stack.push(mark(OPEN, Vec::new()));
            *pos += n;
            return Ok(true);
        }
        if let Some((_, n)) = matched(toks, *pos, DST) {
            let Some(literal) = &self.literal else {
                return Err(refuse_memory("$__wasm_list_dst outside a list literal"));
            };
            if literal.elems.len() < literal.len {
                stack.push(mark(SLOT, Vec::new()));
            } else {
                let done = self.literal.take().map_or(Vec::new(), |l| {
                    self.literals.push(Known::list(l.ty));
                    l.elems
                });
                self.close(LIST, done, stack)?;
            }
            *pos += n;
            return Ok(true);
        }
        if let Some((_, n)) = matched(toks, *pos, DIVIDE) {
            let (lhs, rhs) = crate::pop2(stack, "f64.div")?;
            stack.push(Expr::FloatBinOp {
                op: FloatOp::Div,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            });
            *pos += n;
            return Ok(true);
        }
        let instr = toks[*pos].as_str();
        if instr.ends_with(".store") {
            self.store(toks, pos, stack, stmts)?;
            return Ok(true);
        }
        if instr.contains(".load") || instr.starts_with("memory.") {
            return Err(refuse_memory(instr));
        }
        if matches!(
            instr,
            "i64.extend_i32_u" | "i64.reinterpret_f64" | "f64.reinterpret_i64" | "i32.wrap_i64"
        ) {
            return Err(refuse_memory(&format!(
                "`{instr}`, for a dict whose values are not ints,"
            )));
        }
        if instr == "call" && toks.get(*pos + 1).is_some_and(|f| f == "$__alloc") {
            return Err(refuse_memory("call $__alloc"));
        }
        if instr == "call"
            && toks
                .get(*pos + 1)
                .is_some_and(|f| f == "$__wasm_list_contains_i64")
        {
            let (list, elem) = crate::pop2(stack, instr)?;
            if !matches!(list, Expr::Ident(_)) {
                return Err(refuse_memory("`in` over a list that has no name"));
            }
            self.shown
                .push((list.clone(), Known::list(Some(Type::I64))));
            stack.push(Expr::ListContains {
                list: Box::new(list),
                elem: Box::new(elem),
            });
            *pos += 2;
            return Ok(true);
        }
        if matches!(instr, "i32.eq" | "i32.ne") {
            self.compared.extend(stack.iter().rev().take(2).cloned());
        }
        Ok(false)
    }

    /// The name `xs` as a list, with the element type that is known of it.
    fn list(&mut self, xs: &str, elem: Option<Type>) -> Expr {
        let xs = Expr::Ident(ident(xs).to_string());
        self.shown.push((xs.clone(), Known::list(elem)));
        xs
    }

    /// The literal at the end of its run: its number, then its parts.
    fn close(
        &mut self,
        what: &str,
        parts: Vec<Expr>,
        stack: &mut Vec<Expr>,
    ) -> Result<(), FrontendError> {
        if !is_mark(stack.last(), OPEN) {
            return Err(refuse_memory("a literal inside another"));
        }
        stack.pop();
        let mut args = vec![Expr::LitInt(self.literals.len() as i64 - 1)];
        args.extend(parts);
        stack.push(mark(what, args));
        Ok(())
    }

    fn text(&mut self, e: &Expr) {
        self.shown.push((e.clone(), Known::of(Kind::Str)));
    }

    /// The parts of a concatenation.
    fn join_step(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        stack: &mut Vec<Expr>,
    ) -> Result<bool, FrontendError> {
        let odd = || refuse_memory("a string that the backend does not write this way");
        if let Some((_, n)) = matched(toks, *pos, JOIN) {
            let operands = match is_mark(stack.last(), BYTES) {
                true => take_mark(stack),
                false => return Err(odd()),
            };
            if self.join.is_some() || operands.len() < 2 {
                return Err(odd());
            }
            self.run_thrice.extend(operands.iter().cloned());
            operands.iter().for_each(|e| self.text(e));
            self.join = Some(Join {
                operands,
                sized: false,
                copied: 0,
            });
            stack.push(mark(OPEN, Vec::new()));
            *pos += n;
            return Ok(true);
        }
        if let Some(join) = &mut self.join {
            let next = join.operands.get(join.copied);
            let is_next =
                |m: &[Expr]| matches!((m, next), ([one], Some(operand)) if one == operand);
            if let Some((_, n)) = matched(toks, *pos, JOIN_PLACE) {
                if join.sized && next.is_some() {
                    stack.push(mark(PLACE, Vec::new()));
                    *pos += n;
                    return Ok(true);
                }
            }
            if let Some((_, n)) = matched(toks, *pos, JOIN_DST) {
                *pos += n;
                if next.is_none() {
                    let whole = join
                        .operands
                        .drain(..)
                        .reduce(|lhs, rhs| Expr::Concat {
                            lhs: Box::new(lhs),
                            rhs: Box::new(rhs),
                        })
                        .ok_or_else(odd)?;
                    self.join = None;
                    if !is_mark(stack.last(), OPEN) {
                        return Err(odd());
                    }
                    stack.pop();
                    stack.push(whole);
                } else if join.sized {
                    return Err(odd());
                } else {
                    stack.push(mark(NEW, Vec::new()));
                }
                return Ok(true);
            }
            if let Some((_, n)) = matched(toks, *pos, JOIN_SIZED) {
                if !is_mark(stack.last(), BYTES)
                    || join.sized
                    || take_mark(stack) != join.operands
                    || !is_mark(stack.last(), NEW)
                {
                    return Err(odd());
                }
                stack.pop();
                join.sized = true;
                *pos += n;
                return Ok(true);
            }
            if toks[*pos] == "memory.copy" {
                let right = is_mark(stack.last(), BYTES)
                    && is_next(&take_mark(stack))
                    && is_mark(stack.last(), TEXT)
                    && is_next(&take_mark(stack))
                    && is_mark(stack.last(), PLACE);
                if !right || matched(toks, *pos + 1, JOIN_OFFSET).is_none() {
                    return Err(odd());
                }
                stack.pop();
                stack.push(mark(OFFSET, Vec::new()));
                *pos += 3;
                return Ok(true);
            }
            if let Some((_, n)) = matched(toks, *pos, JOIN_NEXT) {
                let right = is_mark(stack.last(), BYTES)
                    && is_next(&take_mark(stack))
                    && is_mark(stack.last(), OFFSET);
                if !right {
                    return Err(odd());
                }
                stack.pop();
                join.copied += 1;
                *pos += n;
                return Ok(true);
            }
        }
        if let Some((_, n)) = matched(toks, *pos, PAST_HEADER) {
            let text = crate::pop(stack, "an address")?;
            stack.push(mark(TEXT, vec![text]));
            *pos += n;
            return Ok(true);
        }
        let below = stack.len().checked_sub(2).and_then(|i| stack.get(i));
        if toks[*pos] == "i32.add" && is_mark(stack.last(), BYTES) && is_mark(below, BYTES) {
            let last = take_mark(stack);
            let mut all = take_mark(stack);
            all.extend(last);
            stack.push(mark(BYTES, all));
            *pos += 1;
            return Ok(true);
        }
        Ok(false)
    }

    /// The operations on one string, or on two.
    fn string_step(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        stack: &mut Vec<Expr>,
    ) -> Result<bool, FrontendError> {
        if let Some((_, n)) = matched(toks, *pos, STR_LEN) {
            let s = crate::pop(stack, "len")?;
            self.text(&s);
            // `Expr::Len` of a string is its bytes on Rust.
            stack.push(Expr::StrMethod {
                recv: Box::new(s),
                op: StrMethodOp::CharCount,
                args: Vec::new(),
            });
            *pos += n;
            return Ok(true);
        }
        if let Some((_, n)) = matched(toks, *pos, ORD_GUARD) {
            let s = crate::pop(stack, "ord")?;
            stack.push(mark(ONE_CHARACTER, vec![s]));
            *pos += n;
            return Ok(true);
        }
        let next = toks.get(*pos + 1).map_or("", String::as_str);
        match (toks[*pos].as_str(), next) {
            ("i32.const", at) => {
                let Some(text) = self.strings.get(at) else {
                    return Ok(false);
                };
                stack.push(Expr::LitStr(text.clone()));
            }
            // `local.get $xs i32.load …` of a list has a template of its own.
            ("i32.load", next) if !next.starts_with("offset=") => {
                let s = crate::pop(stack, "i32.load")?;
                stack.push(mark(BYTES, vec![s]));
                *pos += 1;
                return Ok(true);
            }
            ("call", "$__wasm_str_eq") => {
                let (lhs, rhs) = crate::pop2(stack, next)?;
                self.text(&lhs);
                self.text(&rhs);
                stack.push(Expr::BinOp {
                    op: BinOp::Eq,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                });
            }
            ("call", "$__wasm_str_contains") => {
                let (haystack, needle) = crate::pop2(stack, next)?;
                self.text(&haystack);
                self.text(&needle);
                stack.push(Expr::StrContains {
                    haystack: Box::new(haystack),
                    needle: Box::new(needle),
                });
            }
            ("call", "$__wasm_str_char_at") => {
                let (string, index) = crate::pop2(stack, next)?;
                self.text(&string);
                stack.push(char_at(string, index));
            }
            ("call", "$__wasm_str_ord_at") => {
                let (string, index) = crate::pop2(stack, next)?;
                self.text(&string);
                let value = if is_mark(stack.last(), ONE_CHARACTER) {
                    if take_mark(stack) != [string.clone()] || index != Expr::LitInt(0) {
                        return Err(refuse_memory(next));
                    }
                    string
                } else {
                    char_at(string, index)
                };
                stack.push(Expr::Ord {
                    value: Box::new(value),
                });
            }
            ("call", "$__wasm_chr") => {
                let value = Box::new(crate::pop(stack, next)?);
                stack.push(Expr::Chr { value });
            }
            _ => return Ok(false),
        }
        *pos += 2;
        Ok(true)
    }

    /// The operations on a dict from int or str to int. A set is written as a dict
    /// whose values are never read, and it is lifted as one.
    fn dict_step(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        stack: &mut Vec<Expr>,
        stmts: &mut Vec<Stmt>,
    ) -> Result<bool, FrontendError> {
        if let Some((names, n)) = matched(toks, *pos, DICT_LITERAL) {
            let read = |t: &str| t.parse::<usize>().ok();
            let len = read(names[1])
                .filter(|cap| read(names[0]) == Some(HEADER + cap * DICT_ENTRY))
                .and_then(|cap| cap.checked_sub(SLACK));
            let (Some(len), None) = (len, &self.dict) else {
                return Err(refuse_memory(
                    "a dict literal with a size that the backend does not write",
                ));
            };
            self.dict = Some(DictLiteral {
                parts: Vec::new(),
                len,
                key: None,
            });
            stack.push(mark(OPEN, Vec::new()));
            *pos += n;
            return Ok(true);
        }
        if let Some((_, n)) = matched(toks, *pos, DICT_DST) {
            let Some(dict) = &mut self.dict else {
                return Err(refuse_memory("$__wasm_dict_dst outside a dict literal"));
            };
            if dict.parts.len() < 2 * dict.len {
                stack.push(mark(SLOT, Vec::new()));
            } else {
                let (parts, key) = (std::mem::take(&mut dict.parts), dict.key.take());
                self.dict = None;
                self.literals.push(Known::dict(key));
                self.close(DICT, parts, stack)?;
            }
            *pos += n;
            return Ok(true);
        }
        let callee = toks.get(*pos + 1).filter(|_| toks[*pos] == "call");
        let Some((op, key_kind)) = callee
            .and_then(|f| f.strip_prefix("$__wasm_dict_"))
            .and_then(|f| f.rsplit_once('_'))
        else {
            return Ok(false);
        };
        let key_ty = match key_kind {
            "i" => Type::I64,
            "s" => Type::Str,
            _ => return Ok(false),
        };
        if !matches!(op, "get" | "has" | "pop" | "set") {
            return Ok(false);
        }
        let value = match op {
            "set" => Some(crate::pop(stack, op)?),
            _ => None,
        };
        let key = crate::pop(stack, op)?;
        if key_ty == Type::Str {
            self.text(&key);
        }
        let dict = crate::pop(stack, op)?;
        *pos += 2;
        if let (Some(value), true) = (&value, is_mark(Some(&dict), SLOT)) {
            let slot = "local.set $__wasm_dict_dst";
            let (Some(literal), Some((_, n))) = (&mut self.dict, matched(toks, *pos, slot)) else {
                return Err(refuse_memory("a dict literal in parts"));
            };
            if literal.key.get_or_insert(key_ty.clone()) != &key_ty {
                return Err(refuse_memory("a dict with keys of two types"));
            }
            literal.parts.extend([key, value.clone()]);
            *pos += n;
            return Ok(true);
        }
        let Expr::Ident(name) = &dict else {
            return Err(refuse_memory("an operation on a dict that has no name"));
        };
        let name = name.clone();
        self.shown.push((dict.clone(), Known::dict(Some(key_ty))));
        let (dict, key) = (Box::new(dict), Box::new(key));
        if let Some(value) = value {
            // The call gives the address back, because a full dict moves.
            let back = toks.get(*pos).is_some_and(|t| t == "local.set")
                && toks.get(*pos + 1).is_some_and(|t| ident(t) == name);
            if !back {
                return Err(refuse_memory("a dict whose new address goes elsewhere"));
            }
            nothing_waits(stack, "d[k] = v")?;
            self.changed.push(name.clone());
            stmts.push(Stmt::DictSet {
                dict_name: name,
                key: *key,
                value,
            });
            *pos += 2;
            return Ok(true);
        }
        if op == "pop" {
            self.changed.push(name.clone());
            if toks.get(*pos).is_some_and(|t| t == "drop") {
                nothing_waits(stack, "del d[k]")?;
                stmts.push(Stmt::DelItem {
                    name,
                    is_dict: true,
                    key: *key,
                });
                *pos += 1;
                return Ok(true);
            }
        }
        stack.push(match op {
            "get" => Expr::DictGet { dict, key },
            "has" => Expr::DictContains { dict, key },
            _ => Expr::DictPop {
                dict,
                key,
                default: None,
            },
        });
        Ok(true)
    }

    fn open_literal(&mut self, bytes: &str, len: &str, cap: &str) -> Result<(), FrontendError> {
        let odd = || refuse_memory("a list literal with a size that the backend does not write");
        let read = |t: &str| t.parse::<usize>().map_err(|_| odd());
        let (bytes, len, cap) = (read(bytes)?, read(len)?, read(cap)?);
        let stride = bytes.checked_sub(HEADER).ok_or_else(odd)? / cap.max(1);
        let known = cap == len + SLACK && matches!(stride, 4 | 8) && bytes == HEADER + cap * stride;
        if !known || self.literal.is_some() {
            return Err(odd());
        }
        self.literal = Some(Literal {
            elems: Vec::new(),
            len,
            stride,
            ty: (stride == 4).then_some(Type::Bool),
        });
        Ok(())
    }

    fn store(
        &mut self,
        toks: &[String],
        pos: &mut usize,
        stack: &mut Vec<Expr>,
        stmts: &mut Vec<Stmt>,
    ) -> Result<(), FrontendError> {
        let instr = toks[*pos].as_str();
        let odd = || refuse_memory(instr);
        let (ty, size) = element(instr).ok_or_else(odd)?;
        let value = crate::pop(stack, instr)?;
        let offset = toks.get(*pos + 1).and_then(|t| t.strip_prefix("offset="));
        if is_mark(stack.last(), SLOT) {
            stack.pop();
            let literal = self.literal.as_mut().ok_or_else(odd)?;
            let at = HEADER + literal.elems.len() * literal.stride;
            let same = literal.ty.get_or_insert(ty.clone()) == &ty && literal.stride == size;
            if !same || offset != Some(at.to_string().as_str()) {
                return Err(odd());
            }
            literal.elems.push(value);
            *pos += 2;
            return Ok(());
        }
        let stride = Expr::LitInt(size as i64);
        if is_mark(stack.last(), ELEMENT) && offset.is_none() {
            let mut args = take_mark(stack);
            if args.pop() != Some(stride) {
                return Err(odd());
            }
            nothing_waits(stack, instr)?;
            let index = args.pop().ok_or_else(odd)?;
            let list_name = self.change(args.pop(), ty).ok_or_else(odd)?;
            stmts.push(Stmt::IndexAssign {
                list_name,
                indices: vec![index],
                value,
            });
            *pos += 1;
            return Ok(());
        }
        if is_mark(stack.last(), END) {
            let mut args = take_mark(stack);
            if args.pop() != Some(stride) {
                return Err(odd());
            }
            nothing_waits(stack, instr)?;
            let list_name = self.change(args.pop(), ty).ok_or_else(odd)?;
            let (names, n) = matched(toks, *pos, APPENDED).ok_or_else(odd)?;
            if ident(names[1]) != list_name {
                return Err(odd());
            }
            stmts.push(Stmt::ListAppend {
                list_name,
                elem: value,
            });
            *pos += n;
            return Ok(());
        }
        Err(odd())
    }

    fn change(&mut self, xs: Option<Expr>, elem: Type) -> Option<String> {
        let Some(Expr::Ident(name)) = &xs else {
            return None;
        };
        let name = name.clone();
        self.shown
            .extend(xs.map(|xs| (xs, Known::list(Some(elem)))));
        self.changed.push(name.clone());
        Some(name)
    }
}

/// The string literals of the module: a `data` form with the size at the address,
/// and one with the text eight bytes after it.
pub(crate) fn strings(forms: &[&[String]]) -> Result<Strings, FrontendError> {
    let odd = || refuse_memory("a `(data …)` that is not a string of the backend");
    let part = |form: &[String]| match form {
        [_, _, _, _, at, _, text, _] => Some((at.parse::<usize>().ok()?, bytes(text)?)),
        _ => None,
    };
    let mut found = HashMap::new();
    for pair in forms.chunks(2) {
        let [size, text] = pair else {
            return Err(odd());
        };
        let (at, size) = part(size).ok_or_else(odd)?;
        let (text_at, text) = part(text).ok_or_else(odd)?;
        if text_at != at + HEADER || size != (text.len() as u32).to_le_bytes() {
            return Err(odd());
        }
        let text = String::from_utf8(text).map_err(|_| odd())?;
        found.insert(at.to_string(), text);
    }
    Ok(Rc::new(found))
}

/// The bytes of `"\\68\\69"`, the only form that the backend writes.
fn bytes(text: &str) -> Option<Vec<u8>> {
    let text = text.strip_prefix('"')?.strip_suffix('"')?;
    let mut parts = text.split('\\');
    if !parts.next()?.is_empty() {
        return None;
    }
    parts
        .map(|h| match h.len() {
            2 => u8::from_str_radix(h, 16).ok(),
            _ => None,
        })
        .collect()
}

fn stride_of(t: &str) -> Result<Expr, FrontendError> {
    t.parse()
        .map(Expr::LitInt)
        .map_err(|_| refuse_memory("an element size that is not a number"))
}
