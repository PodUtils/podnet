//! The static table of networks of this build ([`super::networks`]).

use crate::network::Caps;

/// One row of the registry: a scheme, its forms and what it gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The scheme of [`crate::network::Network::scheme`].
    pub scheme: &'static str,
    /// The forms of a spec of this scheme.
    pub forms: &'static [&'static str],
    /// What the network is, in one line.
    pub about: &'static str,
    /// What the network gives.
    pub caps: Caps,
}

pub(super) const ROWS: [Row; 18] = [
    Row {
        scheme: "direct",
        forms: &["direct"],
        about: "TCP and UDP from this host, with no proxy",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
    Row {
        scheme: "process",
        forms: &["process"],
        about: "the way of the process: the proxy of --proxy, of the variables or of a tool file, else direct",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
    Row {
        scheme: "proxy",
        forms: &[
            "http://[USER:PASS@]HOST[:PORT]",
            "socks5://[USER:PASS@]HOST[:PORT]",
            "socks5h://[USER:PASS@]HOST[:PORT]",
            "SCHEME+unix:/PATH",
            "SCHEME://unix:/PATH",
            "SCHEME+exec:COMMAND",
            "unix:/PATH",
            "HOST:PORT",
        ],
        about: "TCP through an HTTP CONNECT or a SOCKS5 proxy",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "relay",
        forms: &["relay", "relay:URL", "relay:HOST"],
        about: "TCP to a name or to an IPv4 address through the WebSocket relay; the relay resolves the name",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "tailscale",
        forms: &["tailscale:/PATH/tailscaled.sock"],
        about: "TCP into a tailnet through the LocalAPI of tailscaled",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "netbird",
        forms: &["netbird", "netbird:[PORT]"],
        about: "TCP to a peer address through the SOCKS5 listener of NetBird netstack mode",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "wg",
        forms: &["wg:FILE"],
        about: "TCP and UDP through a WireGuard peer of a wg-quick file, on a userspace stack",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
    Row {
        scheme: "turn",
        forms: &["turn://HOST[:PORT]", "turns://HOST[:PORT]"],
        about: "UDP through an allocation on a TURN server (RFC 8656) and TCP through a TCP allocation (RFC 6062), over UDP (turn) or over TLS on TCP (turns)",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
    Row {
        scheme: "devtunnel",
        forms: &["devtunnel://NAME", "devtunnel://ID.CLUSTER"],
        about: "TCP to a port of the host of a Microsoft Dev Tunnels tunnel, through the relay (WebSocket and SSH); the target is 127.0.0.1:PORT of the tunnel host",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "https",
        forms: &["https://[USER@]HOST[:PORT]"],
        about: "TCP through a forward proxy over TLS, by CONNECT on HTTP/2 or HTTP/1.1; the credentials come from PODNET_HTTPS_PROXY_AUTH_FILE",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "cfaccess",
        forms: &["cfaccess://HOST[,HOST...]"],
        about: "TCP through a Cloudflare tunnel with a socks-proxy or TCP SOCKS5 origin, over wss://HOST/ with optional Cloudflare Access service token files",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "wstunnel",
        forms: &[
            "wstunnel:wss://HOST[:PORT]",
            "wstunnel:ws://HOST[:PORT]",
            "wstunnel:HOST[:PORT]",
        ],
        about: "TCP through a wstunnel server (erebe/wstunnel 9.1 to 11); the secret comes from PODNET_WSTUNNEL_SECRET_FILE",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "vless",
        forms: &["vless://HOST:PORT?type=ws|xhttp&security=tls|none&sni=&host=&path=&mode="],
        about: "TCP through a VLESS server (Xray-core, sing-box) over a WebSocket or XHTTP; the ID comes from PODNET_VLESS_ID_FILE",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "shadowsocks",
        forms: &["ss://HOST:PORT"],
        about: "TCP through a Shadowsocks server (the AEAD form or Shadowsocks 2022); the key (METHOD:PASSWORD or an access key of Outline) comes from PODNET_SHADOWSOCKS_KEY_FILE",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "wisp",
        forms: &[
            "wisp:wss://HOST[:PORT]/PATH",
            "wisp:ws://HOST[:PORT]/PATH",
            "wisp+wss://HOST[:PORT]/PATH",
        ],
        about: "TCP streams over one WebSocket to a Wisp server (versions 1 and 2); a password comes from PODNET_WISP_LOGIN_FILE",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "warp",
        forms: &[
            "warp",
            "warp:identity=FILE",
            "warp:lanes=N",
            "warp:tor=MODE",
            "warp:cfaccess=HOST",
        ],
        about: "TCP and UDP through a multi-lane WARP pool (MASQUE), with names resolved inside the tunnel; the device is kept in the identity file, else in warp.json of the state directory of the network",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
    Row {
        scheme: "peer",
        forms: &["peer:FINGERPRINT/SERVICE"],
        about: "one stream to a service of a peer, over a link that a running podnet link instance holds (a peer way: it meets a peer, it dials no destination)",
        caps: Caps::EGRESS_TCP,
    },
    Row {
        scheme: "chain",
        forms: &["SPEC over SPEC"],
        about: "a network over the way of the network below it (wg:FILE over warp: the UDP of WireGuard through a WARP session); the top layer comes first, and it gives what the top layer gives",
        caps: Caps::EGRESS_TCP.with(Caps::EGRESS_UDP),
    },
];
