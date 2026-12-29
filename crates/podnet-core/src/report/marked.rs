//! The mark of the resumable layer before a connect token of the relay.

use super::HIDDEN;

/// `layer1+TOKEN`, the connect token of a pair of the relay with the mark of
/// the resumable layer (a mark of any version) -> `layer1+<hidden>`. A word
/// of less than 8 characters after the mark is no token.
pub(super) fn hide_marked(line: &str) -> String {
    const MARK: &str = "layer";
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut from = 0;
    while let Some(i) = line[from..].find(MARK) {
        let start = from + i;
        let digits = start + MARK.len();
        let plus = line[digits..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(line.len(), |n| digits + n);
        from = digits;
        let whole = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        if !whole || bytes.get(plus) != Some(&b'+') {
            continue;
        }
        let end = line[plus + 1..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || "+-._~=/".contains(c)))
            .map_or(line.len(), |n| plus + 1 + n);
        if end - plus > 8 {
            out.push_str(&line[at..=plus]);
            out.push_str(HIDDEN);
            at = end;
            from = end;
        }
    }
    out.push_str(&line[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::super::mask;

    /// A connect token after a mark is hidden with no call of [`hide`]: in
    /// the log of another process, and in the place of a wrong argument.
    #[test]
    fn mask_hides_a_connect_token_after_its_mark() {
        for (line, want) in [
            ("x layer1+0z9y8x7w6v \"", "x layer1+<hidden> \""),
            ("layer2+0z9y8x7w6v", "layer2+<hidden>"),
            ("T=layer1+layer1+0z9y8x7w6v", "T=layer1+<hidden>"),
            ("(it knows layer1+): use", "(it knows layer1+): use"),
            (
                "the layer 1+1 of player1+0z9y8x7w6v",
                "the layer 1+1 of player1+0z9y8x7w6v",
            ),
        ] {
            assert_eq!(mask(line), want);
        }
    }
}
