//! The words of the verdicts and the text of the backend rows of `podnet
//! pod doctor`.

/// The verdict word of `podnet doctor` for a probe that passed or failed.
pub fn verdict(ok: bool) -> &'static str {
    if ok {
        "ok"
    } else {
        "fail"
    }
}

/// The row of the netns-kernel backend after its name (T-786, GitHub
/// #941): the verdict, then the cause of a fail, then the note. The backend
/// needs the netns backend (`netns`: `Err` holds the reason that netns
/// cannot start) and the netfilter plane (`netfilter`, with the `detail` of
/// its probe).
pub(crate) fn netns_kernel(netns: Result<(), String>, netfilter: bool, detail: &str) -> String {
    const NOTE: &str = "--backend netns-kernel only; auto does not take it";
    match (netns, netfilter) {
        (Ok(()), true) => format!("ok ({NOTE})"),
        (Err(why), _) => format!("fail (the netns backend cannot start: {why}; {NOTE})"),
        (Ok(()), false) => format!("fail (netfilter in a namespace: {detail}; {NOTE})"),
    }
}

#[cfg(test)]
mod tests {
    use super::netns_kernel;

    /// Each pair of the two conditions: a fail names its cause, and an ok
    /// keeps the note alone.
    #[test]
    fn the_row_of_netns_kernel_names_the_cause_of_a_fail() {
        const NOTE: &str = "--backend netns-kernel only; auto does not take it";
        let no_userns = "unshare(NEWUSER|NEWNET): Operation not permitted (os error 1)";
        let no_nf = "nft: Operation not permitted";
        // (netns, netfilter, the detail of the netfilter probe, the row)
        let rows = [
            (Ok(()), true, "allowed", format!("ok ({NOTE})")),
            (
                Err(no_userns),
                true,
                "allowed",
                format!("fail (the netns backend cannot start: {no_userns}; {NOTE})"),
            ),
            (
                Err(no_userns),
                false,
                no_nf,
                format!("fail (the netns backend cannot start: {no_userns}; {NOTE})"),
            ),
            (
                Ok(()),
                false,
                no_nf,
                format!("fail (netfilter in a namespace: {no_nf}; {NOTE})"),
            ),
        ];
        for (netns, netfilter, detail, row) in rows {
            let got = netns_kernel(netns.map_err(str::to_string), netfilter, detail);
            assert_eq!(got, row);
        }
    }
}
