//! The hello of a link (T-265): each end proves its Ed25519 key to the
//! other end before the link offers any service.
//!
//! A carrier of `pod-link` moves bytes and knows no peer key. A unix
//! socket checks the uid of the peer only. The hello runs on the first
//! stream of the link, which the dialer opens. It has four steps:
//!
//! 1. Dialer to listener: the tag, the public key of the dialer, a nonce.
//! 2. Listener to dialer: its public key, a nonce, and its signature over
//!    the transcript. The dialer checks the signature, and checks the key
//!    against its allow list. A key that the list does not hold ends the
//!    hello at the dialer (exit 77).
//! 3. Dialer to listener: its signature over the transcript.
//! 4. Listener to dialer: one byte, 0 for admitted, 1 for refused. The
//!    listener checks the signature and its allow list before it sends the
//!    byte (exit 77 for a key that the list does not hold).
//!
//! The transcript holds both public keys and both nonces, and the role of
//! the signer, so a signature of one role is no proof for the other role
//! and a signature of another hello is no proof for this one.
//!
//! Limit: the hello proves the keys of the two ends, but it makes no key
//! for the link and does not bind the streams after it. It is for the
//! carriers whose channel the kernel keeps on this host (unix, memory). A
//! carrier that crosses a network must not rely on it: a party between the
//! ends could pass the hello on and then take the link. Such a carrier
//! takes the end-to-end handshake of `pod-e2e` (T-298) or its own TLS
//! handshake with the pinned key (T-268).

use std::time::Duration;

use anyhow::{anyhow, Context};
use pod_core::entropy::{Entropy, OsEntropy};
use pod_identity::PublicKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use crate::exit::{self, Fault};
use crate::identity::{AllowList, Identity};
use crate::link::{Link, Stream};

/// The first bytes of a hello.
const TAG: &[u8; 8] = b"PNLINK01";

/// The time that a hello can take.
pub const LIMIT: Duration = Duration::from_secs(10);

const ADMITTED: u8 = 0;
const REFUSED: u8 = 1;

fn transcript(
    role: &str,
    dialer: &PublicKey,
    listener: &PublicKey,
    nd: &[u8],
    nl: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(160);
    out.extend_from_slice(b"podnet link hello 1 ");
    out.extend_from_slice(role.as_bytes());
    out.extend_from_slice(&dialer.0);
    out.extend_from_slice(&listener.0);
    out.extend_from_slice(nd);
    out.extend_from_slice(nl);
    out
}

fn nonce() -> anyhow::Result<[u8; 32]> {
    let mut n = [0u8; 32];
    OsEntropy.fill(&mut n).map_err(|e| {
        exit::fault(
            Fault::OsError,
            anyhow!("no random bytes for the hello: {e}"),
        )
    })?;
    Ok(n)
}

fn refused(key: &PublicKey, why: &str) -> anyhow::Error {
    exit::fault(
        Fault::NoPermission,
        anyhow!("the peer {}: {why}", key.display_fingerprint()),
    )
}

/// The link ended before the first stream of the hello. A peer that broke
/// the protocol of the link (a far end that does not speak `pod-link`, as
/// a listener with `--resume` for a dialer without it) is 69, as a hello
/// that ends in a read (T-701). The other failures keep their class.
fn ended(error: crate::link::Error) -> anyhow::Error {
    if error.class() == pod_core::Class::Protocol {
        return exit::fault(
            Fault::Unavailable,
            anyhow::Error::new(error).context("the peer ended the hello"),
        );
    }
    crate::link::fault(error)
}

async fn read<const N: usize>(stream: &mut Stream) -> anyhow::Result<[u8; N]> {
    let mut buf = [0u8; N];
    stream
        .read_exact(&mut buf)
        .await
        .context("the peer ended the hello")
        .map_err(|e| exit::fault(Fault::Unavailable, e))?;
    Ok(buf)
}

async fn write(stream: &mut Stream, bytes: &[u8]) -> anyhow::Result<()> {
    stream
        .write_all(bytes)
        .await
        .context("the peer ended the hello")
        .map_err(|e| exit::fault(Fault::Unavailable, e))
}

async fn within<T>(f: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    match timeout(LIMIT, f).await {
        Ok(r) => r,
        Err(_) => Err(exit::fault(
            Fault::Timeout,
            anyhow!("the hello did not end in {} s", LIMIT.as_secs()),
        )),
    }
}

/// The first bytes of a far end of the link that did not start with the
/// preface of `pod-link` (`FrameError::Preface`, also in an I/O error of a
/// stream; at most `pod_link::frame::PREFACE_SEEN` bytes, podcrates
/// v0.91.0, T-3053). `None` when the preface was not the fault.
fn no_preface(err: &anyhow::Error) -> Option<Vec<u8>> {
    use pod_link::FrameError;
    let preface = |e: &(dyn std::error::Error + 'static)| -> Option<Vec<u8>> {
        if let Some(FrameError::Preface(seen)) = e.downcast_ref::<FrameError>() {
            return Some(seen.clone());
        }
        match e.downcast_ref::<crate::link::Error>() {
            Some(crate::link::Error::Frame(FrameError::Preface(seen))) => Some(seen.clone()),
            _ => None,
        }
    };
    let faulted = err
        .chain()
        .find_map(|e| e.downcast_ref::<exit::Faulted>())
        .map(|f| f.inner());
    err.chain()
        .chain(faulted.into_iter().flat_map(|e| e.chain()))
        .find_map(|e| {
            preface(e).or_else(|| {
                e.downcast_ref::<std::io::Error>()
                    .and_then(|io| io.get_ref())
                    .and_then(|inner| preface(inner))
            })
        })
}

/// The line of a far end that did not start `pod-link` (T-760): a listener
/// with `--resume` speaks the layer of `pod-session` first. The line gives
/// the first bytes that came (`seen`), as hex. Exit 69.
fn not_a_link(seen: &[u8]) -> anyhow::Error {
    let sent = if seen.is_empty() {
        String::new()
    } else {
        let hex: String = seen.iter().map(|b| format!("{b:02x}")).collect();
        format!(" (it sent 0x{hex})")
    };
    exit::fault(
        Fault::Unavailable,
        anyhow!(
            "the listener did not start pod-link{sent}: it runs --resume, or it is no podnet link; give --resume at both ends, or check the address"
        ),
    )
}

/// Run the hello as the dialer of `link`: open its first stream and prove
/// `me`. The listener must prove a key that `allow` holds. The result is
/// the key of the listener. A far end that does not start `pod-link`
/// exits 69 with one line (`not_a_link`).
pub async fn dial(link: &Link, me: &Identity, allow: AllowList) -> anyhow::Result<PublicKey> {
    let proved = dial_hello(link, me, allow).await;
    proved.map_err(|e| match no_preface(&e) {
        Some(seen) => {
            tracing::debug!(error = %format!("{e:#}"), "the hello of the dialer failed");
            not_a_link(&seen)
        }
        None => e,
    })
}

async fn dial_hello(link: &Link, me: &Identity, allow: AllowList) -> anyhow::Result<PublicKey> {
    within(async {
        let mut s = link.open().map_err(ended)?;
        let (mine, nd) = (me.public(), nonce()?);
        let mut hello = Vec::with_capacity(72);
        hello.extend_from_slice(TAG);
        hello.extend_from_slice(&mine.0);
        hello.extend_from_slice(&nd);
        write(&mut s, &hello).await?;
        let reply = read::<128>(&mut s).await?;
        let theirs = PublicKey(reply[..32].try_into()?);
        let nl = &reply[32..64];
        let sig_l: [u8; 64] = reply[64..].try_into()?;
        if !theirs.verifies(&transcript("listener", &mine, &theirs, &nd, nl), &sig_l) {
            return Err(refused(&theirs, "its signature is wrong"));
        }
        allow.check(&theirs)?;
        let sig = me
            .key()
            .sign(&transcript("dialer", &mine, &theirs, &nd, nl));
        write(&mut s, &sig).await?;
        match read::<1>(&mut s).await?[0] {
            ADMITTED => Ok(theirs),
            _ => Err(exit::fault(
                Fault::NoPermission,
                anyhow!(
                    "the peer {} does not admit this install ({}): add it to the allow list of the peer",
                    theirs.display_fingerprint(),
                    me.fingerprint()
                ),
            )),
        }
    })
    .await
}

/// Run the hello as the listener of `link`: wait for its first stream and
/// prove `me`. The dialer must prove a key that `allow` holds. The result
/// is the key of the dialer. A dialer that `allow` does not hold gets the
/// byte 1, and the result is an error (exit 77).
pub async fn accept(link: &Link, me: &Identity, allow: AllowList) -> anyhow::Result<PublicKey> {
    within(async {
        let mut s = link.accept().await.map_err(ended)?;
        let head = read::<72>(&mut s).await?;
        if &head[..8] != TAG {
            return Err(exit::fault(
                Fault::Unavailable,
                anyhow!("the peer does not speak the hello of podnet link"),
            ));
        }
        let theirs = PublicKey(head[8..40].try_into()?);
        let nd = &head[40..72];
        let (mine, nl) = (me.public(), nonce()?);
        let sig = me
            .key()
            .sign(&transcript("listener", &theirs, &mine, nd, &nl));
        let mut reply = Vec::with_capacity(128);
        reply.extend_from_slice(&mine.0);
        reply.extend_from_slice(&nl);
        reply.extend_from_slice(&sig);
        write(&mut s, &reply).await?;
        let sig_d: [u8; 64] = read::<64>(&mut s).await?;
        let proved = theirs.verifies(&transcript("dialer", &theirs, &mine, nd, &nl), &sig_d);
        let verdict = if proved {
            allow.check(&theirs)
        } else {
            Err(refused(&theirs, "its signature is wrong"))
        };
        let byte = if verdict.is_ok() { ADMITTED } else { REFUSED };
        write(&mut s, &[byte]).await?;
        verdict.map(|()| theirs)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-760: the far end of a dial sends other bytes than the preface of
    /// `pod-link` (the first record of `pod-session` of a listener with
    /// `--resume`, or a stranger): one line that names --resume, exit 69.
    /// A far end that closes at once stays a hello that ended.
    #[tokio::test]
    async fn a_far_end_that_does_not_start_pod_link_names_resume() {
        let dir = tempfile::tempdir().unwrap();
        let (mine, theirs) = (dir.path().join("me"), dir.path().join("peer"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::create_dir_all(&theirs).unwrap();
        let me = crate::identity::create(&mine).unwrap();
        let peer = crate::identity::create(&theirs).unwrap();
        let allow = AllowList::of_peers(&[peer.fingerprint()]).unwrap();
        // The line gives the first bytes, at most 16 (pod-link v0.91.0).
        let cases: [(&[u8], &str); 3] = [
            (
                b"podssh-session\x00\x01",
                "pod-link (it sent 0x706f647373682d73657373696f6e0001): it runs --resume",
            ),
            (
                b"SSH-2.0-OpenSSH_9.6\r\n",
                "pod-link (it sent 0x5353482d322e302d4f70656e5353485f): it runs --resume",
            ),
            (b"", "the peer ended the hello"),
        ];
        for (bytes, words) in cases {
            let (near, mut far) = pod_link::unix::pair().unwrap();
            let link =
                crate::link::from_io(near, crate::link::Role::Dialer, Default::default()).unwrap();
            far.write_all(bytes).await.unwrap();
            if bytes.is_empty() {
                drop(far);
                let err = dial(&link, &me, allow.clone()).await.unwrap_err();
                let text = format!("{err:#}");
                assert_eq!(exit::code_of(&err), 69, "{text}");
                assert!(!text.contains("--resume"), "{text}");
                continue;
            }
            let err = dial(&link, &me, allow.clone()).await.unwrap_err();
            let text = format!("{err:#}");
            assert_eq!(exit::code_of(&err), 69, "{bytes:?}: {text}");
            assert!(text.contains(words), "{bytes:?}: {text}");
            assert!(!text.contains("broke the link protocol"), "{text}");
            drop(far);
        }
    }
}
