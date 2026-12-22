//! The proxy settings of the process from its variables and a tool's file.
//! A proxy URL that [`check_unix_path`] refuses is passed over with a
//! warning that does not show it, and the settings keep it as a proxy that
//! is there but cannot be used (`Environment::skipped`, with why and the
//! name of the variable; no value): the way then carries no UDP
//! (`super::udp`), as with any proxy.

use std::cell::RefCell;
use std::ffi::OsString;

use pod_proxy::{Environment, Given, Origin};

use super::{check_unix_path, rules, NO_PROXY_VARIABLES};

/// The settings of the variables that `var` gives, then of a tool's file.
/// The process reads them with its environment; a test gives `var`.
pub(super) fn read(var: &dyn Fn(&str) -> Option<OsString>) -> Environment {
    let refused: RefCell<Vec<Given<String>>> = RefCell::new(Vec::new());
    let guarded = |name: &str| {
        let value = var(name)?;
        if NO_PROXY_VARIABLES.contains(&name) {
            return Some(value);
        }
        match check_unix_path(&value.to_string_lossy()) {
            Ok(()) => Some(value),
            Err(e) => {
                tracing::warn!("{name} is passed over: {e:#}");
                let origin = Origin::Variable(name.to_string());
                let mut refused = refused.borrow_mut();
                if !refused.iter().any(|g| g.origin == origin) {
                    let value = format!("{e:#}");
                    refused.push(Given { value, origin });
                }
                None
            }
        }
    };
    let mut env = Environment::read_with(&guarded, rules())
        .or_detected(&guarded, &pod_proxy::detect::read_file);
    for given in refused.into_inner() {
        if !env.skipped.iter().any(|s| s.origin == given.origin) {
            env.skipped.push(given);
        }
    }
    env
}
