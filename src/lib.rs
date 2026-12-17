//! `cpic`: a C compiler for PIC microcontrollers.

pub mod asmpp;
pub mod ast;
mod bitint;
pub mod config;
pub mod ctype;
pub mod devheader;
pub mod devices;
mod cx;
pub mod expr;
pub mod front;
pub mod lex;
mod link;
pub mod ll;
pub mod lower;
pub mod parse;
pub mod pp;
pub mod vla;
