//! The keyed carriers `tcp`, `ws` and `h2` of `link dial` and `link
//! listen`: each needs the key of this install and the allow list. A build
//! without the feature of one exits 69.

#[cfg(feature = "tcp")]
pub(super) mod tcp {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        address: &str,
        via: Option<Arc<dyn podnet::network::Dial>>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match via {
            Some(via) => podnet::link_tcp::carrier_via(me, &allow, via),
            None => podnet::link_tcp::carrier(me, &allow),
        };
        podnet::link_tcp::dial(&carrier, &allow, address, settings).await
    }

    pub(crate) async fn listen(me: &Identity, allow: &AllowList, address: &str) -> Result<Door> {
        let carrier = podnet::link_tcp::carrier(me, allow);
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
        _: &str,
        _: Option<Arc<dyn podnet::network::Dial>>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("tcp").map(|()| unreachable!())
    }

    pub(crate) async fn listen(_: &Identity, _: &AllowList, _: &str) -> Result<Door> {
        podnet::build_features::require("tcp").map(|()| unreachable!())
    }
}

#[cfg(feature = "ws")]
pub(super) mod ws {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        address: &str,
        via: Option<Arc<dyn podnet::network::Dial>>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match via {
            Some(via) => podnet::link_ws::carrier_via(me, &allow, via),
            None => podnet::link_ws::carrier(me, &allow),
        };
        podnet::link_ws::dial(&carrier, &allow, address, settings).await
    }

    pub(crate) async fn listen(me: &Identity, allow: &AllowList, address: &str) -> Result<Door> {
        let carrier = podnet::link_ws::carrier(me, allow);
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
        _: &str,
        _: Option<Arc<dyn podnet::network::Dial>>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("ws").map(|()| unreachable!())
    }

    pub(crate) async fn listen(_: &Identity, _: &AllowList, _: &str) -> Result<Door> {
        podnet::build_features::require("ws").map(|()| unreachable!())
    }
}

#[cfg(feature = "h2")]
pub(super) mod h2 {
    use super::super::*;

    pub(crate) async fn dial(
        me: &Identity,
        allow: AllowList,
        address: &str,
        via: Option<Arc<dyn podnet::network::Dial>>,
        settings: Settings,
    ) -> Result<(Link, PublicKey)> {
        let carrier = match via {
            Some(via) => podnet::link_h2::carrier_via(me, &allow, via),
            None => podnet::link_h2::carrier(me, &allow),
        };
        podnet::link_h2::dial(&carrier, &allow, address, settings).await
    }

    pub(crate) async fn listen(me: &Identity, allow: &AllowList, address: &str) -> Result<Door> {
        let carrier = podnet::link_h2::carrier(me, allow);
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
        _: &str,
        _: Option<Arc<dyn podnet::network::Dial>>,
        _: Settings,
    ) -> Result<(Link, PublicKey)> {
        podnet::build_features::require("h2").map(|()| unreachable!())
    }

    pub(crate) async fn listen(_: &Identity, _: &AllowList, _: &str) -> Result<Door> {
        podnet::build_features::require("h2").map(|()| unreachable!())
    }
}
