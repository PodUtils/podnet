//! The ways of a dry run.

use tokio::time::Instant;

use crate::network::{BoxFuture, Class, Connected, Dial, Failure, Stage, Target};

/// A way that names a network and does not dial: the ways of a dry run.
pub(super) struct Named(pub String);

impl Dial for Named {
    fn label(&self) -> String {
        self.0.clone()
    }

    fn dial<'a>(
        &'a self,
        target: &'a Target,
        _deadline: Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            Err(Failure::new(
                Stage::Connect,
                Class::Usage,
                format!("{}: a dry run does not dial {target}", self.0),
            ))
        })
    }
}
