//! Compilation (design §18): `M-x compile`, the `*compilation*` buffer,
//! reading the messages and colors in its output, and moving through the
//! messages.

pub mod mode;
pub mod nav;
pub mod patterns;
pub mod sgr;

pub use mode::{
    BUFFER, Compilation, compilation_buffer, compilation_start, filter, insert_output,
    parse_buffer, sentinel,
};
pub use nav::{CompileMsg, Highlight, Severity, parse_new_lines};
