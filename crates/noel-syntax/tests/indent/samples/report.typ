// 2-space Typst sample (`typstyle` style)
#set page(
  margin: 2cm,
  numbering: "1",
)

#let badge(title, body) = {
  if title != "" {
    [*#title*: #body]
  } else {
    [#body]
  }
}

= Overview

This document tests Typst indentation across code, markup, and math.

== Examples

#badge(
  "Note",
  [
    = Nested Heading
    - First item
    - Second item
  ],
)

$
  a & = b + c \
    & = d
$

```rust
    // raw block keeps inner indentation
fn main() {}
```
