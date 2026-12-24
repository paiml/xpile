//! A small syntax tree for Ruchy 5 and its printer, without vectors. Not used yet.

mod print;
pub mod tree;

pub use print::{expr, print};

#[cfg(test)]
mod tests;
