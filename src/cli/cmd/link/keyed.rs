//! The keyed carriers `tcp`, `ws` and `h2` of `link dial` and `link
//! listen`: each needs the key of this install and the allow list. A build
//! without the feature of one exits 69.

use std::sync::Arc;

/// Where a dial goes: the address, the way out (the chain of --egress) and
/// the profile of the handshake timeout (--link-profile, T-687).
#[cfg_attr(
    not(any(feature = "tcp", feature = "ws", feature = "h2")),
    allow(dead_code)
)]
pub(crate) struct At<'a> {
    pub(crate) address: &'a str,
    pub(crate) via: Option<Arc<dyn podnet::network::Dial>>,
    pub(crate) profile: pod_link::Profile,
}

#[cfg(feature = "tcp")]
pub(super) mod tcp {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        at: super::At<'_>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match at.via {
            Some(via) => podnet::link_tcp::carrier_via(me, &allow, via),
            None => podnet::link_tcp::carrier(me, &allow),
        };
        let carrier = podnet::timed!(carrier, &at.profile);
        podnet::link_tcp::dial(&carrier, &allow, at.address, settings).await
    }

    pub(crate) async fn listen(
        me: &Identity,
        allow: &AllowList,
        address: &str,
        profile: &pod_link::Profile,
    ) -> Result<Door> {
        let carrier = podnet::timed!(podnet::link_tcp::carrier(me, allow), profile);
        podnet::link_tcp::listen(&carrier, address).await
    }
}

/// This build has no `tcp` carrier: `open_carrier` already exited 69.
#[cfg(not(feature = "tcp"))]
pub(super) mod tcp {
    use super::super::*;

    pub(crate) async fn dial(
        _: &Identity,
        _: AllowList,
        _: super::At<'_>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("tcp").map(|()| unreachable!())
    }

    pub(crate) async fn listen(
        _: &Identity,
        _: &AllowList,
        _: &str,
        _: &pod_link::Profile,
    ) -> Result<Door> {
        podnet::build_features::require("tcp").map(|()| unreachable!())
    }
}

#[cfg(feature = "ws")]
pub(super) mod ws {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        at: super::At<'_>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match at.via {
            Some(via) => podnet::link_ws::carrier_via(me, &allow, via),
            None => podnet::link_ws::carrier(me, &allow),
        };
        let carrier = podnet::timed!(carrier, &at.profile);
        podnet::link_ws::dial(&carrier, &allow, at.address, settings).await
    }

    pub(crate) async fn listen(
        me: &Identity,
        allow: &AllowList,
        address: &str,
        profile: &pod_link::Profile,
    ) -> Result<Door> {
        let carrier = podnet::timed!(podnet::link_ws::carrier(me, allow), profile);
        podnet::link_ws::listen(&carrier, address).await
    }
}

/// This build has no `ws` carrier: `open_carrier` already exited 69.
#[cfg(not(feature = "ws"))]
pub(super) mod ws {
    use super::super::*;

    pub(crate) async fn dial(
        _: &Identity,
        _: AllowList,
        _: super::At<'_>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("ws").map(|()| unreachable!())
    }

    pub(crate) async fn listen(
        _: &Identity,
        _: &AllowList,
        _: &str,
        _: &pod_link::Profile,
    ) -> Result<Door> {
        podnet::build_features::require("ws").map(|()| unreachable!())
    }
}

#[cfg(feature = "h2")]
pub(super) mod h2 {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        at: super::At<'_>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match at.via {
            Some(via) => podnet::link_h2::carrier_via(me, &allow, via),
            None => podnet::link_h2::carrier(me, &allow),
        };
        let carrier = podnet::timed!(carrier, &at.profile);
        podnet::link_h2::dial(&carrier, &allow, at.address, settings).await
    }

    pub(crate) async fn listen(
        me: &Identity,
        allow: &AllowList,
        address: &str,
        profile: &pod_link::Profile,
    ) -> Result<Door> {
        let carrier = podnet::timed!(podnet::link_h2::carrier(me, allow), profile);
        podnet::link_h2::listen(&carrier, address).await
    }
}

/// This build has no `h2` carrier: `open_carrier` already exited 69.
#[cfg(not(feature = "h2"))]
pub(super) mod h2 {
    use super::super::*;

    pub(crate) async fn dial(
        _: &Identity,
        _: AllowList,
        _: super::At<'_>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("h2").map(|()| unreachable!())
    }

    pub(crate) async fn listen(
        _: &Identity,
        _: &AllowList,
        _: &str,
        _: &pod_link::Profile,
    ) -> Result<Door> {
        podnet::build_features::require("h2").map(|()| unreachable!())
    }
}
