//! `lina::Core`: the functions every script can use without an import, split
//! by family.

pub(crate) mod collections;
mod misc;
pub(crate) mod numbers;
mod objects;
mod operators;
pub(crate) mod strings;

use crate::registry::RegistryBuilder;

pub(crate) fn register(registry: &mut RegistryBuilder) {
    collections::register(registry);
    strings::register(registry);
    numbers::register(registry);
    objects::register(registry);
    operators::register(registry);
    misc::register(registry);
}
