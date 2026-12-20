//! Going up a syntax tree.
//!
//! tree-sitter keeps no parent in a node: `Node::parent` finds it by
//! going down from the root each time. So going up from a node one
//! parent after another takes the tree's depth squared, and a tree can
//! be as deep as its text is long: eight thousand `(` in a row are eight
//! thousand levels, and one walk up from the last took seconds. Here the
//! way down is gone once, and the nodes along it kept.

use tree_sitter::Node;

/// The nodes from `root` down to `node`, both included.
fn path<'t>(root: Node<'t>, node: Node<'t>) -> Vec<Node<'t>> {
    let (start, end) = (node.start_byte(), node.end_byte());
    let mut path = vec![root];
    // A nonempty node has a unique path. Seek to its first byte
    // instead of visiting all the siblings of every ancestor.
    if start < end {
        let mut cursor = root.walk();
        while cursor.node().id() != node.id() {
            if cursor.goto_first_child_for_byte(start).is_none() {
                return vec![node];
            }
            path.push(cursor.node());
        }
        return path;
    }
    // At each level, the children around `node` not looked under yet:
    // more than one only where empty nodes meet at its position.
    let mut untried: Vec<Vec<Node<'t>>> = Vec::new();
    loop {
        let top = path[path.len() - 1];
        if top.id() == node.id() {
            return path;
        }
        let mut cursor = top.walk();
        let mut around = Vec::new();
        let found = if start == 0 {
            cursor.goto_first_child()
        } else {
            cursor.goto_first_child_for_byte(start - 1).is_some()
        };
        if found {
            loop {
                let child = cursor.node();
                if child.start_byte() > start {
                    break;
                }
                around.push(child);
                if !cursor.goto_next_sibling() {
                    break;
                }
            }
            around.reverse();
        } else if cursor.goto_last_child() {
            // A seek by byte can miss trailing zero-width children
            // after whitespace, e.g. Bash's missing closing brace.
            while cursor.node().start_byte() == start {
                around.push(cursor.node());
                if !cursor.goto_previous_sibling() {
                    break;
                }
            }
        }
        untried.push(around);
        loop {
            match untried.last_mut().and_then(Vec::pop) {
                Some(child) => {
                    path.push(child);
                    break;
                }
                None => {
                    untried.pop();
                    path.pop();
                    if path.is_empty() {
                        // Not under `root`: it has no way up from here.
                        return vec![node];
                    }
                }
            }
        }
    }
}

/// `node` and then its ancestors, nearest first, up to `root`.
pub(crate) fn chain<'t>(root: Node<'t>, node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    path(root, node).into_iter().rev()
}

/// `node`'s ancestors, nearest first, up to `root`.
pub(crate) fn ancestors<'t>(root: Node<'t>, node: Node<'t>) -> impl Iterator<Item = Node<'t>> {
    chain(root, node).skip(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lang;

    fn parse(lang: Lang, src: &str) -> tree_sitter::Tree {
        let mut p = tree_sitter::Parser::new();
        p.set_language(&lang.grammar()).unwrap();
        p.parse(src, None).unwrap()
    }

    /// The chain up from every node of a tree is the one `Node::parent`
    /// gives, empty and missing nodes included.
    #[test]
    fn the_chain_is_the_parents() {
        for (lang, src) in [
            (Lang::Go, "package p\n\nfunc f() {\n\t_ = a[a()]\n}\n"),
            (Lang::C, "int f (void) { if (x) { return g (1, (2) ; }\n"),
            (
                Lang::Cpp,
                "#include <a>\nnamespace n { class A { int f () { return 1 } }; \n",
            ),
            (Lang::Python, "def f(x):\n    if x:\n        return [1,\n"),
            (Lang::Json, "{\"a\": [1, {\"b\": null}]}\n"),
            (Lang::Bash, "foo() {\n  if true; then echo hello; fi\n\n  "),
        ] {
            let tree = parse(lang, src);
            let root = tree.root_node();
            let mut stack = vec![root];
            let mut seen = 0;
            while let Some(n) = stack.pop() {
                seen += 1;
                let mut want = vec![n];
                while let Some(p) = want[want.len() - 1].parent() {
                    want.push(p);
                }
                let got: Vec<Node> = chain(root, n).collect();
                let ids = |ns: &[Node]| ns.iter().map(Node::id).collect::<Vec<_>>();
                assert_eq!(ids(&got), ids(&want), "{lang:?} {n:?}");
                let mut c = n.walk();
                stack.extend(n.children(&mut c));
            }
            assert!(seen > 10, "{lang:?}");
        }
    }

    /// A tree as deep as its text is long is gone up in one pass.
    #[test]
    fn a_deep_tree_is_gone_up_at_once() {
        let src = format!("{}1{}", "[".repeat(6000), "]".repeat(6000));
        let tree = parse(Lang::Json, &src);
        let root = tree.root_node();
        let leaf = root.descendant_for_byte_range(6000, 6001).unwrap();
        assert_eq!(leaf.kind(), "number");
        assert!(chain(root, leaf).count() > 6000);
    }
}
