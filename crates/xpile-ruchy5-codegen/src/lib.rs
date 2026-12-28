//! A small syntax tree for Ruchy 5, its printer, and the lowering of
//! number functions to it. `--target ruchy5` uses it.

mod helpers;
mod loops;
mod lower;
mod names;
mod print;
pub mod tree;

pub use lower::lower_module;
pub use names::name;
pub use print::{expr, print};

#[cfg(test)]
mod lower_tests;
#[cfg(test)]
mod module_tests;
#[cfg(test)]
mod tests;
