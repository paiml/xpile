//! The forms of Ruchy 5 that can be printed. Names are written as given.

/// A binary operator: its text and how tightly it binds.
#[derive(Clone, Copy)]
pub struct Op(pub(crate) &'static str, pub(crate) u8);

impl Op {
    pub const OR: Op = Op("||", 1);
    pub const AND: Op = Op("&&", 2);
    pub const EQ: Op = Op("==", 3);
    pub const NE: Op = Op("!=", 3);
    pub const LT: Op = Op("<", 3);
    pub const LE: Op = Op("<=", 3);
    pub const GT: Op = Op(">", 3);
    pub const GE: Op = Op(">=", 3);
    pub const ADD: Op = Op("+", 4);
    pub const SUB: Op = Op("-", 4);
    pub const MUL: Op = Op("*", 5);
    pub const DIV: Op = Op("/", 5);
    pub const REM: Op = Op("%", 5);
}

/// An expression. A conversion is a call of a built-in such as `int_to_f64`.
pub enum Expr {
    Int(i64),
    F64(f64),
    F32(f32),
    Bool(bool),
    Name(String),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
}
