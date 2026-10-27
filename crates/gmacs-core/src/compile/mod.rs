//! Compilation (design §18): `M-x compile`, the `*compilation*` buffer,
//! reading the messages in its output, and moving through them.

pub mod mode;
pub mod nav;
pub mod patterns;

pub use mode::{
    BUFFER, Compilation, compilation_buffer, compilation_start, filter, insert_output,
    parse_buffer, sentinel,
};
pub use nav::{CompileMsg, Highlight, Severity, parse_new_lines};
