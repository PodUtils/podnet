//! The flows of `mode: failover` keep their WAN (GitHub #1005, ask 4).
//!
//! In failover mode the aggregate route holds one WAN: the first healthy
//! one. When it changes (the primary fails, or comes back), a flow that
//! started on the old WAN must not move: its source address is the old
//! WAN's (a local socket chose it at connect, or the masquerade wrote it),
//! so on the new WAN the peer sees another address and the flow breaks. So
//! the table `podnet_router` gets three chains, and conntrack keeps the WAN
//! of each flow in its mark:
//!
//! * `sticky_save` (hook postrouting, priority -150): the first packet of a
//!   flow with no fwmark that leaves by the device of a WAN gives the flow
//!   that WAN's mark: `oifname DEV meta mark 0 ct state new ct mark set M`;
//! * `sticky_in` (hook prerouting, priority -150, a forwarded flow) and
//!   `sticky_out` (a `route` chain of hook output, priority -150: the kernel
//!   routes the packet again when its mark changes): each later packet of
//!   the flow with no fwmark takes the mark back: `meta mark 0 ct mark M
//!   meta mark set M`. The rule `fwmark M lookup T` then sends it into the
//!   table of its WAN, whatever the aggregate route holds now.
//!
//! A packet with a fwmark (tailscaled's 0x80000/0xff0000, the probe of a
//! WAN, a mark of the user) is not touched. Only the marks of the WANs of
//! the plan are restored, so another user of the conntrack mark keeps its
//! values.

use super::{Builder, Plan, NFT_REG_1};

const NF_INET_PRE_ROUTING: u32 = 0;
const NF_INET_LOCAL_OUT: u32 = 3;
/// The priority of the chains: `mangle`.
pub const PRIORITY: i32 = -150;
const NFT_META_MARK: u32 = 3;
const NFT_CT_STATE: u32 = 0;
const NFT_CT_MARK: u32 = 3;
/// `ct state new`: the bit of IP_CT_NEW (`1 << (2 + 1)`).
const CT_STATE_NEW: u32 = 8;
const NFT_CMP_NEQ: u32 = 1;

impl Builder {
    /// `meta mark` into register 1.
    fn load_meta_mark(&mut self) {
        self.expr("meta", |b| {
            b.be32(1, NFT_REG_1); // NFTA_META_DREG
            b.be32(2, NFT_META_MARK); // NFTA_META_KEY
        });
    }

    /// `ct KEY` into register 1.
    fn load_ct(&mut self, key: u32) {
        self.expr("ct", |b| {
            b.be32(1, NFT_REG_1); // NFTA_CT_DREG
            b.be32(2, key); // NFTA_CT_KEY
        });
    }

    /// Register 1 = `mark` (a mark is in host order).
    fn immediate_mark(&mut self, mark: u32) {
        self.expr("immediate", |b| {
            b.be32(1, NFT_REG_1); // NFTA_IMMEDIATE_DREG
            b.value(2, &mark.to_ne_bytes()); // NFTA_IMMEDIATE_DATA
        });
    }

    /// `meta mark 0 ct mark M meta mark set M`.
    fn restore_mark(&mut self, mark: u32) {
        self.load_meta_mark();
        self.cmp_eq(&0u32.to_ne_bytes());
        self.load_ct(NFT_CT_MARK);
        self.cmp_eq(&mark.to_ne_bytes());
        self.immediate_mark(mark);
        self.expr("meta", |b| {
            b.be32(2, NFT_META_MARK); // NFTA_META_KEY
            b.be32(3, NFT_REG_1); // NFTA_META_SREG
        });
    }

    /// `oifname DEV meta mark 0 ct state new ct mark set M`.
    fn save_mark(&mut self, dev: &str, mark: u32) {
        self.oifname(dev);
        self.load_meta_mark();
        self.cmp_eq(&0u32.to_ne_bytes());
        self.load_ct(NFT_CT_STATE);
        self.expr("bitwise", |b| {
            b.be32(1, NFT_REG_1); // NFTA_BITWISE_SREG
            b.be32(2, NFT_REG_1); // NFTA_BITWISE_DREG
            b.be32(3, 4); // NFTA_BITWISE_LEN
            b.value(4, &CT_STATE_NEW.to_ne_bytes()); // NFTA_BITWISE_MASK
            b.value(5, &0u32.to_ne_bytes()); // NFTA_BITWISE_XOR
        });
        self.expr("cmp", |b| {
            b.be32(1, NFT_REG_1); // NFTA_CMP_SREG
            b.be32(2, NFT_CMP_NEQ); // NFTA_CMP_OP
            b.value(3, &0u32.to_ne_bytes()); // NFTA_CMP_DATA
        });
        self.immediate_mark(mark);
        self.expr("ct", |b| {
            b.be32(2, NFT_CT_MARK); // NFTA_CT_KEY
            b.be32(4, NFT_REG_1); // NFTA_CT_SREG
        });
    }
}

/// The three chains of [`self`] for `plan`, in the table that the batch
/// made.
pub(super) fn chains(b: &mut Builder, plan: &Plan) {
    b.chain(
        "sticky_save",
        "filter",
        super::NF_INET_POST_ROUTING,
        PRIORITY,
    );
    for w in &plan.wans {
        b.rule("sticky_save", |b| b.save_mark(&w.dev, w.mark));
    }
    b.chain("sticky_in", "filter", NF_INET_PRE_ROUTING, PRIORITY);
    for w in &plan.wans {
        b.rule("sticky_in", |b| b.restore_mark(w.mark));
    }
    b.chain("sticky_out", "route", NF_INET_LOCAL_OUT, PRIORITY);
    for w in &plan.wans {
        b.rule("sticky_out", |b| b.restore_mark(w.mark));
    }
}
