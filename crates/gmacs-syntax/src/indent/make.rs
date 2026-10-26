//! Makefiles: `TAB` in a recipe inserts a tab; elsewhere, generic nesting.

use super::{Cx, Indentation, generic};
use crate::Lang;

pub(crate) fn indent(cx: &Cx) -> Indentation {
    generic::indent(cx, generic::nesting_for(Lang::Make))
}
