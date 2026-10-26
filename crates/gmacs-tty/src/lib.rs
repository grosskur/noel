//! The gmacs terminal layer (design §14): taking over the terminal with
//! termina, decoding its input into gmacs [`Key`]s and [`Event`]s, and
//! drawing [`Grid`]s with as few escape sequences as possible.
//!
//! Everything above this crate sees only `Key`, `Event` and `Grid`, through
//! [`TtyFrontend`]'s implementation of [`Frontend`].
//!
//! [`Key`]: gmacs_core::Key
//! [`Event`]: gmacs_core::Event
//! [`Grid`]: gmacs_core::Grid
//! [`Frontend`]: gmacs_core::Frontend

mod caps;
mod input;
mod render;
mod term;

pub use caps::color_depth_from_env;
pub use input::{translate_event, translate_key};
pub use render::Renderer;
pub use term::{TtyFrontend, install_panic_hook, restore_terminal};
