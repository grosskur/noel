//! Release commands and their explicit global bindings.
use noel_core::{command::Commands, commands, describe_keys, keymap::Keymaps, keymaps};
use std::collections::{BTreeMap, BTreeSet};

pub type Map = BTreeMap<String, String>;

pub fn registry() -> (BTreeSet<String>, Map) {
    let mut commands = Commands::default();
    commands::register_all(&mut commands);
    let mut maps = Keymaps::default();
    let global = keymaps::build(&mut maps, &commands);
    let names = commands
        .iter()
        .filter(|(_, c)| c.name != "debug-panic")
        .map(|(_, c)| c.name.to_string())
        .collect();
    let keys = maps
        .bindings(global)
        .into_iter()
        .map(|(keys, id)| (describe_keys(&keys), commands.get(id).name.to_string()))
        .collect();
    (names, keys)
}
