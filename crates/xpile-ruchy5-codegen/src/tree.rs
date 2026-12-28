//! The forms of Ruchy 5 that can be printed. Names are written as given.

/// A type, by the name Ruchy gives it.
#[derive(Clone, Copy, PartialEq)]
pub struct Ty(pub(crate) &'static str);

impl Ty {
    pub const INT: Ty = Ty("Int");
    pub const F64: Ty = Ty("f64");
    pub const F32: Ty = Ty("f32");
    pub const BOOL: Ty = Ty("Bool");
    pub const NAT: Ty = Ty("Nat");
    pub const INTS: Ty = Ty("Vec Int ?");
    pub const F64S: Ty = Ty("Vec f64 ?");
    pub const BOOLS: Ty = Ty("Vec Bool ?");

    /// The type of the values in a vector of this type.
    pub fn element(self) -> Option<Ty> {
        match self {
            Ty::INTS => Some(Ty::INT),
            Ty::F64S => Some(Ty::F64),
            Ty::BOOLS => Some(Ty::BOOL),
            _ => None,
        }
    }
}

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
    /// `xs[i]`, where `i` is a `Nat`.
    Index(String, Box<Expr>),
    /// `xs.len`, a `Nat`.
    Len(String),
}

pub enum Stmt {
    /// `let`, or `let mut` when the flag is true.
    Let(bool, String, Ty, Expr),
    Assign(String, Expr),
    /// An empty second block means there is no `else`.
    If(Expr, Vec<Stmt>, Vec<Stmt>),
    While(Expr, Vec<Stmt>),
    /// `for name in low..high do`.
    For(String, Expr, Expr, Vec<Stmt>),
    /// An expression on its own line: the value of a block when it is last.
    Value(Expr),
}

pub struct Function {
    pub comments: Vec<String>,
    pub name: String,
    pub params: Vec<(String, Ty)>,
    pub ret: Ty,
    pub body: Vec<Stmt>,
}
