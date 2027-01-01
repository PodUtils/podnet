//! A door of a router: its layers, its limits and its counters over one dial.

use super::*;

/// One door of a router.
pub struct RouterDoor {
    pub listen: ProxyListen,
    pub door: Arc<Door>,
    /// The label of the dial of the door.
    pub label: String,
    /// The network or the group of `via`.
    pub via: String,
    /// The rules file of the door, if any.
    pub rules: Option<Arc<RulesFile>>,
    /// The rules, by their layers, and the way of `via` after them.
    pub layers: Arc<rules_layers::Layers>,
    /// The DNS door over the same dial: its address and its upstream.
    pub dns: Option<(std::net::SocketAddr, Target)>,
    /// The dial of the door (its rules, or the way of `via`), with the
    /// counters of the door (T-327).
    pub dial: Arc<dyn Dial>,
    /// The flows and the bytes of the door.
    pub stats: Arc<door_stats::DoorStats>,
    /// The same by the way that carried them.
    pub(super) ledger: Arc<carry::Ledger>,
    /// The resolver of a name whose addresses meet the rules ([`door_found`]).
    #[cfg(test)]
    pub(super) resolve: door_found::Resolver,
}

impl RouterDoor {
    /// The door of `config` over the `ways`. `what` names it in an error
    /// (`doors[0]`, or `door` for a door that the control socket adds).
    /// `usage` is the usage file of a door with limits; `None` keeps no
    /// usage (a dry run writes nothing).
    pub(super) fn build(
        what: &str,
        door: &DoorConfig,
        ways: &HashMap<String, Way>,
        usage: Option<PathBuf>,
        keep: &user_rules::Keep,
        closed: &Arc<door_names::Closed>,
    ) -> Result<RouterDoor> {
        let keys = rules_layers::Keys {
            user_rules: door.user_rules.as_deref(),
            rules: door.rules.as_deref(),
            allow_shadowed: door.allow_shadowed_rules,
            tailscale: None,
            via: &door.via,
            opens: None,
            old: None,
        };
        let layers = Arc::new(rules_layers::Layers::build(what, &keys, ways, keep)?);
        let ledger = Arc::new(carry::Ledger::default());
        let resolve = door_found::Resolver::default();
        let dial = door_found::wrap(&layers, &resolve);
        let inner = dial_limit::wrap(what, dial, door.dial_timeout.as_ref());
        ledger.change(door.fallback);
        let inner = ledger.owned(inner);
        let label = inner.label();
        let limits = door.limits(what)?;
        let stats = Arc::new(if limits.is_none() {
            door_stats::DoorStats::default()
        } else {
            let file = usage.map(|f| (f, door.listen.clone()));
            door_stats::DoorStats::limited(Arc::new(door_limit::Limiter::new(limits, file)))
        });
        let dial: Arc<dyn Dial> =
            Arc::new(door_stats::Counting::new(inner, stats.clone()).logged(&door.listen));
        let listen =
            ProxyListen::parse(&door.listen).map_err(|e| anyhow::anyhow!("{what}.listen: {e}"))?;
        // A UDP ASSOCIATE answers with the address of the door (T-098).
        let mut udp_door = Door::new(dial.clone())
            .with_local_check()
            .named(&format!("the door {}", door.listen));
        if let ProxyListen::Tcp(addr) = &listen {
            udp_door = udp_door.with_udp_bind(addr.ip());
        }
        let mut udp_door = door_names::wrap(udp_door, &layers, door.fallback, closed);
        // An association goes over `via`, and a `reject` holds for it too.
        if layers.rules().is_some() || layers.user().is_some() {
            let layers = layers.clone();
            let lets = move |to: &Target, found: Option<std::net::SocketAddr>| match found {
                Some(at) => layers.refuses_found(to, at, true).is_none(),
                None => layers.lets(to),
            };
            udp_door = udp_door.with_datagram_rules(Arc::new(lets));
        }
        Ok(RouterDoor {
            listen,
            door: Arc::new(udp_door),
            label,
            via: door.via.clone(),
            rules: layers.rules().cloned(),
            layers,
            dns: door
                .dns(0)
                .map_err(|e| anyhow::anyhow!("{}", e.to_string().replace("doors[0]", what)))?,
            dial,
            stats,
            ledger,
            #[cfg(test)]
            resolve,
        })
    }
}
