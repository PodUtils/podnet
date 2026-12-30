use super::{usage, Failure};

/// One group of `--group NAME=a*2,b*1`: the name, and each member with its
/// weight (1 when the member has no `*N`).
pub fn parse_group(spec: &str) -> Result<(String, Vec<(String, u32)>), Failure> {
    let (name, list) = spec
        .split_once('=')
        .ok_or_else(|| usage(format!("--group {spec:?}: give NAME=MEMBER*WEIGHT,...")))?;
    let name = name.trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(usage(format!(
            "--group {spec:?}: the name is letters, digits, - and _"
        )));
    }
    let mut members = Vec::new();
    for item in list.split(',').map(str::trim).filter(|i| !i.is_empty()) {
        let (member, weight) = match item.split_once('*') {
            Some((m, w)) => {
                let weight = w
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|w| (1..=1000).contains(w))
                    .ok_or_else(|| {
                        usage(format!("--group {name}: the weight of {m} is 1 to 1000"))
                    })?;
                (m.trim(), weight)
            }
            None => (item, 1),
        };
        if member.is_empty() {
            return Err(usage(format!("--group {name}: a member has no name")));
        }
        if members.iter().any(|(m, _): &(String, u32)| m == member) {
            return Err(usage(format!(
                "--group {name}: the member {member} is there twice"
            )));
        }
        members.push((member.to_string(), weight));
    }
    if members.is_empty() {
        return Err(usage(format!("--group {name}: give one member or more")));
    }
    Ok((name.to_string(), members))
}
