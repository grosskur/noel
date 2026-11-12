//! Keymaps (design §10.3).

use std::collections::HashMap;

use crate::command::CommandId;
use crate::key::{Key, KeyCode, Mods, describe_keys, parse_keys};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeymapId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    Command(CommandId),
    Prefix(KeymapId),
}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pub name: String,
    pub map: HashMap<Key, Binding>,
    /// Command for printable characters with no binding
    /// (`self-insert-command` in the global map).
    pub default: Option<CommandId>,
    /// The keymap's parent, consulted when a key isn't bound here (Emacs's
    /// keymap inheritance, e.g. `minibuffer-local-completion-map` inherits
    /// `minibuffer-local-map`).
    pub parent: Option<KeymapId>,
}

/// The result of looking up a key sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Command(CommandId),
    /// A prefix of a longer binding: read more keys.
    Prefix,
    Undefined,
}

#[derive(Default)]
pub struct Keymaps {
    maps: Vec<Keymap>,
    by_name: HashMap<String, KeymapId>,
}

impl Keymaps {
    pub fn create(&mut self, name: &str, parent: Option<KeymapId>) -> KeymapId {
        let id = KeymapId(self.maps.len() as u32);
        self.maps.push(Keymap {
            name: name.to_string(),
            parent,
            ..Keymap::default()
        });
        self.by_name.insert(name.to_string(), id);
        id
    }

    pub fn get(&self, id: KeymapId) -> &Keymap {
        &self.maps[id.0 as usize]
    }

    pub fn get_mut(&mut self, id: KeymapId) -> &mut Keymap {
        &mut self.maps[id.0 as usize]
    }

    pub fn by_name(&self, name: &str) -> Option<KeymapId> {
        self.by_name.get(name).copied()
    }

    /// Every keymap, prefix maps included.
    pub fn ids(&self) -> impl Iterator<Item = KeymapId> + use<> {
        (0..self.maps.len() as u32).map(KeymapId)
    }

    /// The binding of one key in one map, following parents.
    pub fn lookup_key(&self, map: KeymapId, key: Key) -> Option<Binding> {
        let mut m = Some(map);
        while let Some(id) = m {
            let km = self.get(id);
            if let Some(b) = km.map.get(&key) {
                return Some(*b);
            }
            if let Some(d) = km.default
                && key.insertable_char().is_some()
            {
                return Some(Binding::Command(d));
            }
            m = km.parent;
        }
        None
    }

    /// Binds `keys` (in `kbd` notation) to a command in `map`, creating
    /// prefix maps as needed.
    pub fn bind(&mut self, map: KeymapId, keys: &str, cmd: CommandId) {
        let seq = parse_keys(keys).unwrap_or_else(|e| panic!("{e}"));
        self.bind_seq(map, &seq, Binding::Command(cmd));
    }

    pub fn bind_seq(&mut self, map: KeymapId, seq: &[Key], binding: Binding) {
        let mut m = map;
        for (i, &k) in seq.iter().enumerate() {
            if i + 1 == seq.len() {
                self.get_mut(m).map.insert(k, binding);
                return;
            }
            m = match self.get(m).map.get(&k) {
                Some(Binding::Prefix(p)) => *p,
                _ => {
                    let name = format!("{} {}", self.get(m).name, k);
                    let p = self.create(&name, None);
                    self.get_mut(m).map.insert(k, Binding::Prefix(p));
                    p
                }
            };
        }
    }

    pub fn unbind(&mut self, map: KeymapId, keys: &str) {
        let seq = parse_keys(keys).unwrap_or_else(|e| panic!("{e}"));
        let mut m = map;
        for (i, k) in seq.iter().enumerate() {
            if i + 1 == seq.len() {
                self.get_mut(m).map.remove(k);
                return;
            }
            match self.get(m).map.get(k) {
                Some(Binding::Prefix(p)) => m = *p,
                _ => return,
            }
        }
    }

    /// Looks up a key sequence in the active maps, highest priority first.
    /// `ESC` followed by a key is looked up as Meta plus that key when no
    /// map binds `ESC` itself (Emacs's `meta-prefix-char`).
    pub fn lookup(&self, maps: &[KeymapId], seq: &[Key]) -> Lookup {
        let seq = meta_fold(seq);
        let mut current: Vec<KeymapId> = maps.to_vec();
        for (i, &k) in seq.iter().enumerate() {
            let last = i + 1 == seq.len();
            let mut next = Vec::new();
            let mut found = None;
            for &m in &current {
                match self.lookup_key(m, k) {
                    Some(Binding::Command(c)) => {
                        if next.is_empty() {
                            found = Some(c);
                        }
                        break;
                    }
                    Some(Binding::Prefix(p)) => next.push(p),
                    None => {}
                }
            }
            if let Some(c) = found {
                return if last {
                    Lookup::Command(c)
                } else {
                    Lookup::Undefined
                };
            }
            if next.is_empty() {
                // A lone ESC (or ESC ESC) with nothing bound waits for the
                // key it modifies.
                if last
                    && k.code == KeyCode::Esc
                    && !k.mods.contains(Mods::META)
                    && self.esc_is_prefix(&current)
                {
                    return Lookup::Prefix;
                }
                return Lookup::Undefined;
            }
            if last {
                return Lookup::Prefix;
            }
            current = next;
        }
        Lookup::Undefined
    }

    /// Whether some map has a Meta binding, so `ESC` acts as a prefix.
    fn esc_is_prefix(&self, maps: &[KeymapId]) -> bool {
        maps.iter().any(|&m| {
            let mut cur = Some(m);
            while let Some(id) = cur {
                let km = self.get(id);
                if km.map.keys().any(|k| k.mods.contains(Mods::META)) {
                    return true;
                }
                cur = km.parent;
            }
            false
        })
    }

    /// All key sequences bound to `cmd` in `map` (for `C-h w`), shortest
    /// first.
    pub fn where_is(&self, map: KeymapId, cmd: CommandId) -> Vec<Vec<Key>> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        self.collect(map, cmd, &mut Vec::new(), &mut out, &mut seen);
        out.sort_by(|a, b| {
            a.len()
                .cmp(&b.len())
                .then_with(|| key_order(a).cmp(&key_order(b)))
        });
        out
    }

    fn collect(
        &self,
        map: KeymapId,
        cmd: CommandId,
        prefix: &mut Vec<Key>,
        out: &mut Vec<Vec<Key>>,
        seen: &mut std::collections::HashSet<KeymapId>,
    ) {
        if !seen.insert(map) {
            return;
        }
        let km = self.get(map);
        for (k, b) in &km.map {
            prefix.push(*k);
            match b {
                Binding::Command(c) if *c == cmd => out.push(prefix.clone()),
                Binding::Prefix(p) => self.collect(*p, cmd, prefix, out, seen),
                _ => {}
            }
            prefix.pop();
        }
        if let Some(p) = km.parent {
            self.collect(p, cmd, prefix, out, seen);
        }
        seen.remove(&map);
    }

    /// Every binding in `map` as `(keys, command)`, for `C-h b`.
    pub fn bindings(&self, map: KeymapId) -> Vec<(Vec<Key>, CommandId)> {
        let mut out = Vec::new();
        fn walk(
            km: &Keymaps,
            m: KeymapId,
            prefix: &mut Vec<Key>,
            out: &mut Vec<(Vec<Key>, CommandId)>,
        ) {
            for (k, b) in &km.get(m).map {
                prefix.push(*k);
                match b {
                    Binding::Command(c) => out.push((prefix.clone(), *c)),
                    Binding::Prefix(p) => walk(km, *p, prefix, out),
                }
                prefix.pop();
            }
        }
        walk(self, map, &mut Vec::new(), &mut out);
        out.sort_by_key(|a| key_order(&a.0));
        out
    }
}

/// Sort key for key sequences: plain keys before modified ones, then by
/// description.
fn key_order(keys: &[Key]) -> (usize, String) {
    let mods: usize = keys.iter().map(|k| k.mods.is_empty() as usize ^ 1).sum();
    (mods, describe_keys(keys))
}

/// Turns `ESC k` into `M-k` throughout a sequence.
pub fn meta_fold(seq: &[Key]) -> Vec<Key> {
    let mut out = Vec::with_capacity(seq.len());
    let mut i = 0;
    while i < seq.len() {
        let k = seq[i];
        if k.code == KeyCode::Esc
            && k.mods.is_empty()
            && i + 1 < seq.len()
            && !seq[i + 1].mods.contains(Mods::META)
        {
            out.push(seq[i + 1].with_mods(Mods::META));
            i += 2;
        } else {
            out.push(k);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_with_prefixes_and_meta() {
        let mut km = Keymaps::default();
        let g = km.create("global", None);
        let local = km.create("local", None);
        km.bind(g, "C-x C-f", CommandId(1));
        km.bind(g, "M-x", CommandId(2));
        km.bind(g, "M-ESC ESC", CommandId(3));
        km.bind(local, "C-x C-f", CommandId(4));
        km.get_mut(g).default = Some(CommandId(9));
        let maps = [local, g];
        let k = |s: &str| parse_keys(s).unwrap().to_vec();
        assert_eq!(km.lookup(&maps, &k("C-x")), Lookup::Prefix);
        assert_eq!(
            km.lookup(&maps, &k("C-x C-f")),
            Lookup::Command(CommandId(4))
        );
        assert_eq!(
            km.lookup(&[g], &k("C-x C-f")),
            Lookup::Command(CommandId(1))
        );
        assert_eq!(km.lookup(&maps, &k("ESC")), Lookup::Prefix);
        assert_eq!(km.lookup(&maps, &k("ESC x")), Lookup::Command(CommandId(2)));
        assert_eq!(km.lookup(&maps, &k("ESC ESC")), Lookup::Prefix);
        assert_eq!(
            km.lookup(&maps, &k("ESC ESC ESC")),
            Lookup::Command(CommandId(3))
        );
        assert_eq!(km.lookup(&maps, &k("a")), Lookup::Command(CommandId(9)));
        assert_eq!(km.lookup(&maps, &k("C-x C-z")), Lookup::Undefined);
        assert_eq!(km.where_is(g, CommandId(1)), vec![k("C-x C-f")]);
    }
}
