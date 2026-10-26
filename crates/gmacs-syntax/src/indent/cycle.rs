//! Cycling (design §15.5, strategy 3).

use super::{Cx, Indentation, generic};

pub(crate) fn python(cx: &Cx) -> Indentation {
    generic::indent(cx, &generic::BRACKETS)
}

pub(crate) fn yaml(cx: &Cx) -> Indentation {
    generic::indent(cx, &generic::BRACKETS)
}
