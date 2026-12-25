//! The code-generation back end of `cpic`: the width-annotated IR, the optimiser, the PIC18, PIC16 and dsPIC33 code
//! generators, the assembler driver, listings and debug information.
//!
//! It knows nothing of any source language.

pub mod asm;
pub mod codegen;
pub mod codegen16;
pub mod codegen33;
pub mod comments;
pub mod cycles;
pub mod diag;
pub mod driver;
pub mod dwarf;
pub mod expand;
mod flow;
pub mod fxhash;
pub mod hexasm;
pub mod hexdebug;
pub mod ir;
pub mod lines;
pub mod listing;
pub mod opt;
pub mod outline;
pub mod peephole;
mod tables;
pub mod toolchain;
pub mod types;
