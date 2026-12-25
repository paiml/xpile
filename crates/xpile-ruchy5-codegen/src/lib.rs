//! A small syntax tree for Ruchy 5, its printer, and the lowering of
//! straight-line number functions to it. `--target ruchy5` uses it.

mod lower;
mod print;
pub mod tree;

pub use lower::{lower_expr, lower_module};
pub use print::{expr, print};

#[cfg(test)]
mod lower_tests;
#[cfg(test)]
mod module_tests;
#[cfg(test)]
mod tests;
