mod config;
mod model;
mod render;
mod rows;
mod shared;
#[cfg(test)]
mod test_support;

use std::collections::BTreeMap;
use zellij_tile::prelude::*;

#[derive(Default)]
struct State;

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {}
}
