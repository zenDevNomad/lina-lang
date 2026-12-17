//! The standard library, one file per module.
//!
//! Each module file has a `register` function that adds its builtins to the
//! registry. Functions written in Lina itself live in
//! `crates/lina/stdlib/lina/` and are compiled from source by the host's
//! module loader.

pub(crate) mod arrays;
pub(crate) mod binaries;
pub(crate) mod coercions;
pub(crate) mod core;
pub(crate) mod crypto;
pub(crate) mod dates;
pub(crate) mod diff;
pub mod lina_test;
pub(crate) mod math;
pub(crate) mod mime;
pub(crate) mod multipart;
pub(crate) mod numbers;
pub(crate) mod objects;
pub(crate) mod overloads;
pub(crate) mod periods;
pub(crate) mod prelude;
pub(crate) mod runtime;
pub(crate) mod strings;
pub(crate) mod system;
pub(crate) mod timer;
pub(crate) mod tree;
pub(crate) mod types;
pub(crate) mod uri_syntax;
pub(crate) mod url;
pub mod util;
pub(crate) mod validate;
pub(crate) mod values;

use crate::registry::RegistryBuilder;

pub(crate) fn register_all(registry: &mut RegistryBuilder) {
    core::register(registry);
    strings::register(registry);
    arrays::register(registry);
    objects::register(registry);
    numbers::register(registry);
    dates::register(registry);
    periods::register(registry);
    binaries::register(registry);
    url::register(registry);
    types::register(registry);
    crypto::register(registry);
    runtime::register(registry);
    system::register(registry);
    tree::register(registry);
    validate::register(registry);
    values::register(registry);
    diff::register(registry);
    coercions::register(registry);
    math::register(registry);
    timer::register(registry);
    mime::register(registry);
    multipart::register(registry);
    prelude::register(registry);
    lina_test::register(registry);
}
#[cfg(test)]
mod prelude_tests;
