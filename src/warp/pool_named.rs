//! The dial of a name through a session, when the flow has a check of addresses
//! ([`crate::egress::screen`]): the resolver in the tunnel gives the addresses, as for
//! UDP, and the dial goes to the checked ones only.

use tokio::time::Instant;

use crate::egress::screen::{screened, FlowScreen};
use crate::network::{Connected, Dial, Failure, Target};

pub(super) async fn dial<D: Dial + ?Sized>(
    session: &D,
    target: &Target,
    deadline: Instant,
) -> Result<Connected, Failure> {
    let (host, port) = match target {
        Target::Name { host, port } if FlowScreen::of(host, *port).is_some() => (host, *port),
        _ => return session.dial(target, deadline).await,
    };
    let (_, found) = session.datagrams_to(target).await?;
    let addrs = screened(host, port, found)?;
    session.dial_addrs(host, &addrs, deadline).await
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::network::{BoxFuture, Class, Datagrams, Stage, SystemDatagrams};

    /// A session whose resolver gives two addresses. It notes each dial.
    #[derive(Default)]
    struct Session(Mutex<Vec<String>>);

    impl Dial for Session {
        fn label(&self) -> String {
            "session".into()
        }

        fn dial<'a>(
            &'a self,
            target: &'a Target,
            _deadline: Instant,
        ) -> BoxFuture<'a, Result<Connected, Failure>> {
            self.0.lock().unwrap().push(target.to_string());
            Box::pin(async { Err(Failure::new(Stage::Connect, Class::Refused, "noted")) })
        }

        fn datagrams_to<'a>(
            &'a self,
            _target: &'a Target,
        ) -> BoxFuture<'a, Result<(Arc<dyn Datagrams>, Vec<SocketAddr>), Failure>> {
            Box::pin(async {
                let socket = SystemDatagrams::bind("0.0.0.0:0".parse().unwrap()).await;
                let found = ["10.1.2.3:80", "93.184.216.34:80"];
                let found = found.map(|addr| addr.parse().unwrap()).into();
                Ok((Arc::new(socket.unwrap()) as Arc<dyn Datagrams>, found))
            })
        }
    }

    #[tokio::test]
    async fn the_tunnel_gives_the_addresses_to_the_check() {
        crate::test_host::need_loopback!();
        let target = Target::new("x.test", 80);
        let deadline = Instant::now() + Duration::from_secs(5);
        for (refused, want, class) in [
            (
                "none",
                &["10.1.2.3:80", "93.184.216.34:80"][..],
                Class::Refused,
            ),
            ("10.", &["93.184.216.34:80"], Class::Refused),
            ("", &[], Class::Policy),
        ] {
            let session = Session::default();
            let check = move |at: SocketAddr| {
                let text = at.to_string();
                text.starts_with(refused)
                    .then(|| format!("{text} is refused"))
            };
            let screen = FlowScreen::new("x.test", 80, Arc::new(check));
            let done = screen.scope(dial(&session, &target, deadline)).await;
            assert_eq!(done.expect_err("noted").class, class, "{refused:?}");
            assert_eq!(*session.0.lock().unwrap(), want, "{refused:?}");
        }
        // No check, or the check of another target: the name goes on.
        let session = Session::default();
        let other = FlowScreen::new("other.test", 80, Arc::new(|_| Some("no".into())));
        let _ = dial(&session, &target, deadline).await;
        let _ = other.scope(dial(&session, &target, deadline)).await;
        assert_eq!(*session.0.lock().unwrap(), ["x.test:80", "x.test:80"]);
    }
}
