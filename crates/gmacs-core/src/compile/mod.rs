//! Compilation (design §18): `M-x compile`, the `*compilation*` buffer,
//! and moving through the messages in it.

pub mod mode;
pub mod nav;

pub use mode::{
    BUFFER, Compilation, compilation_buffer, compilation_start, filter, insert_output,
    parse_buffer, sentinel,
};
pub use nav::{CompileMsg, Highlight, Severity, parse_new_lines};
