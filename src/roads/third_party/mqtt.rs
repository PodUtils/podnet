//! MQTT 3.1.1 third-party road (`mqtt://HOST:PORT/TOPIC`) (T-368).
//!
//! The client speaks MQTT 3.1.1 over TCP with the shared packet codec of
//! `pod-wormhole` (`pod_wormhole::mqtt::packet`, T-679), and bridges a
//! byte stream over `PUBLISH` packets.

use anyhow::{anyhow, bail, Context, Result};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, DuplexStream};
use tokio::net::TcpStream;

use super::irc::split_host_port;

/// Default MQTT TCP port when omitted from a URL.
pub const DEFAULT_MQTT_PORT: u16 = 1883;
/// Maximum payload bytes per MQTT `PUBLISH` chunk.
pub const MAX_PUBLISH_BYTES: usize = 16 * 1024;
/// Maximum remaining length accepted when decoding a packet (256 KiB).
pub const MAX_PACKET_BYTES: usize = 256 * 1024;

/// Parsed MQTT road endpoint (`mqtt://HOST:PORT/TOPIC`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MqttEndpoint {
    pub host: String,
    pub port: u16,
    pub tx_topic: String,
    pub rx_topic: String,
    pub client_id: String,
    pub keep_alive: u16,
}

impl MqttEndpoint {
    /// Parse `mqtt://HOST[:PORT]/TOPIC[?tx=T&rx=R&client_id=ID]`.
    pub fn parse(url: &str) -> Result<Self> {
        let rest = url
            .trim()
            .strip_prefix("mqtt://")
            .ok_or_else(|| anyhow!("an MQTT road URL must start with mqtt://"))?;
        let (path_part, query) = match rest.split_once('?') {
            Some((p, q)) => (p, q),
            None => (rest, ""),
        };
        let (authority, topic) = path_part
            .split_once('/')
            .ok_or_else(|| anyhow!("an MQTT road URL needs HOST:PORT/TOPIC"))?;
        let (host, port) = split_host_port(authority, DEFAULT_MQTT_PORT)?;
        let topic = topic.trim();
        if topic.is_empty() {
            bail!("an MQTT road URL needs a non-empty topic");
        }
        let mut tx_topic = topic.to_string();
        let mut rx_topic = topic.to_string();
        let mut client_id = default_client_id();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            match k {
                "tx" if !v.is_empty() => tx_topic = v.to_string(),
                "rx" if !v.is_empty() => rx_topic = v.to_string(),
                "client_id" if !v.is_empty() => client_id = v.to_string(),
                _ => {}
            }
        }
        Ok(Self {
            host,
            port,
            tx_topic,
            rx_topic,
            client_id,
            keep_alive: 60,
        })
    }

    /// Override transmit and receive topics for duplex peering.
    pub fn with_topics(mut self, tx_topic: impl Into<String>, rx_topic: impl Into<String>) -> Self {
        self.tx_topic = tx_topic.into();
        self.rx_topic = rx_topic.into();
        self
    }

    /// Override the MQTT client identifier.
    pub fn with_client_id(mut self, client_id: impl Into<String>) -> Self {
        self.client_id = client_id.into();
        self
    }

    /// `host:port` TCP target address.
    pub fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

use pod_wormhole::mqtt::packet::{decode, encode, REFUSED};
/// The packets of MQTT 3.1.1: the shared codec of `pod-wormhole` (T-679).
pub use pod_wormhole::mqtt::packet::{Connect, Packet};

/// Encode an MQTT 3.1.1 packet into wire bytes.
pub fn encode_packet(packet: &Packet) -> Result<Vec<u8>> {
    encode(packet).map_err(|e| anyhow!("MQTT: {e}"))
}

/// Read and decode one MQTT 3.1.1 packet from `reader`. A packet with a
/// remaining length over [`MAX_PACKET_BYTES`] is refused before its body
/// is read.
pub async fn read_packet<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Packet> {
    let mut bytes = vec![0u8; 1];
    reader
        .read_exact(&mut bytes)
        .await
        .context("read MQTT fixed header")?;
    loop {
        if bytes.len() == 5 {
            bail!("malformed MQTT remaining length");
        }
        let mut byte = [0u8; 1];
        reader
            .read_exact(&mut byte)
            .await
            .context("read MQTT remaining length")?;
        bytes.push(byte[0]);
        if byte[0] & 0x80 == 0 {
            break;
        }
    }
    let remaining = bytes[1..]
        .iter()
        .rev()
        .fold(0usize, |sum, byte| sum * 128 + usize::from(byte & 0x7f));
    if remaining > MAX_PACKET_BYTES {
        bail!("MQTT packet length {remaining} exceeds limit {MAX_PACKET_BYTES}");
    }
    let head = bytes.len();
    bytes.resize(head + remaining, 0);
    reader
        .read_exact(&mut bytes[head..])
        .await
        .context("read MQTT packet body")?;
    match decode(&bytes, MAX_PACKET_BYTES).map_err(|e| anyhow!("MQTT: {e}"))? {
        Some((packet, _)) => Ok(packet),
        None => bail!("MQTT: a packet that is not whole"),
    }
}

/// Write one MQTT 3.1.1 packet to `writer`.
pub async fn write_packet<W: AsyncWrite + Unpin>(writer: &mut W, packet: &Packet) -> Result<()> {
    let bytes = encode_packet(packet)?;
    writer
        .write_all(&bytes)
        .await
        .context("write MQTT packet")?;
    writer.flush().await.context("flush MQTT packet")
}

/// Connected MQTT 3.1.1 road client ready for ping, publish, receive, or stream bridging.
pub struct MqttClient {
    stream: TcpStream,
    endpoint: MqttEndpoint,
}

impl MqttClient {
    /// Connect to an MQTT 3.1.1 broker, run `CONNECT`/`CONNACK` and `SUBSCRIBE`/`SUBACK`.
    pub async fn connect(endpoint: &MqttEndpoint) -> Result<Self> {
        crate::policy::permit_fault(&endpoint.host, endpoint.port)?;
        let mut stream = TcpStream::connect(endpoint.authority())
            .await
            .with_context(|| format!("connect MQTT road {}", endpoint.authority()))?;
        write_packet(
            &mut stream,
            &Packet::Connect(Connect {
                client_id: endpoint.client_id.clone(),
                keep_alive: endpoint.keep_alive,
                clean: true,
                login: None,
            }),
        )
        .await?;
        match read_packet(&mut stream).await? {
            Packet::ConnAck { code: 0, .. } => {}
            Packet::ConnAck { code, .. } => {
                bail!("MQTT broker refused CONNECT with code {code}");
            }
            other => bail!("expected MQTT CONNACK, got {other:?}"),
        }
        write_packet(
            &mut stream,
            &Packet::Subscribe {
                id: 1,
                filters: vec![(endpoint.rx_topic.clone(), 0)],
            },
        )
        .await?;
        match read_packet(&mut stream).await? {
            Packet::SubAck { id: 1, codes } if codes.first().is_some_and(|c| *c != REFUSED) => {}
            Packet::SubAck { codes, .. } => {
                bail!("MQTT broker refused SUBSCRIBE with codes {codes:x?}");
            }
            other => bail!("expected MQTT SUBACK, got {other:?}"),
        }
        Ok(Self {
            stream,
            endpoint: endpoint.clone(),
        })
    }

    /// Send `PINGREQ` and wait for `PINGRESP`.
    pub async fn ping(&mut self) -> Result<()> {
        write_packet(&mut self.stream, &Packet::PingReq).await?;
        match read_packet(&mut self.stream).await? {
            Packet::PingResp => Ok(()),
            other => bail!("expected MQTT PINGRESP, got {other:?}"),
        }
    }

    /// Convert this connected MQTT client into a bidirectional `AsyncRead + AsyncWrite` stream.
    pub fn into_stream(self) -> MqttStream {
        let (mut tcp_read, mut tcp_write) = tokio::io::split(self.stream);
        let (client_io, bridge_io) = tokio::io::duplex(64 * 1024);
        let (mut bridge_read, mut bridge_write) = tokio::io::split(bridge_io);
        let tx_topic = self.endpoint.tx_topic;
        let rx_topic = self.endpoint.rx_topic;

        tokio::spawn(async move {
            while let Ok(pkt) = read_packet(&mut tcp_read).await {
                match pkt {
                    Packet::Publish { topic, payload, .. } if topic == rx_topic => {
                        if payload.is_empty() {
                            let _ = bridge_write.shutdown().await;
                            break;
                        }
                        if bridge_write.write_all(&payload).await.is_err() {
                            break;
                        }
                    }
                    Packet::Disconnect => break,
                    _ => {}
                }
            }
            let _ = bridge_write.shutdown().await;
        });

        tokio::spawn(async move {
            let mut buf = vec![0u8; MAX_PUBLISH_BYTES];
            loop {
                match bridge_read.read(&mut buf).await {
                    Ok(0) => {
                        let _ = write_packet(
                            &mut tcp_write,
                            &Packet::Publish {
                                topic: tx_topic.clone(),
                                payload: Vec::new(),
                                retain: false,
                            },
                        )
                        .await;
                        let _ = write_packet(&mut tcp_write, &Packet::Disconnect).await;
                        break;
                    }
                    Ok(n) => {
                        let pkt = Packet::Publish {
                            topic: tx_topic.clone(),
                            payload: buf[..n].to_vec(),
                            retain: false,
                        };
                        if write_packet(&mut tcp_write, &pkt).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        MqttStream { inner: client_io }
    }
}

/// Bidirectional byte stream carried over MQTT 3.1.1 `PUBLISH` packets.
pub struct MqttStream {
    inner: DuplexStream,
}

impl MqttStream {
    /// Connect and immediately return a bidirectional byte stream.
    pub async fn connect(endpoint: &MqttEndpoint) -> Result<Self> {
        Ok(MqttClient::connect(endpoint).await?.into_stream())
    }
}

impl AsyncRead for MqttStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for MqttStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

fn default_client_id() -> String {
    let mut raw = [0u8; 4];
    let _ = getrandom::fill(&mut raw);
    format!(
        "podnet-{:02x}{:02x}{:02x}{:02x}",
        raw[0], raw[1], raw[2], raw[3]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // T-679: the reader of the road keeps the bounds of the shared codec:
    // a whole packet reads; a length of five bytes, a length over the
    // bound, a short body and a reserved flag each give an error.
    #[tokio::test]
    async fn the_reader_of_the_road_refuses_each_malformed_packet() {
        let publish = encode_packet(&Packet::Publish {
            topic: "t".into(),
            payload: b"hi".to_vec(),
            retain: false,
        })
        .unwrap();
        let mut over = vec![0x30];
        encode_remaining(MAX_PACKET_BYTES + 1, &mut over);
        let table: [(&str, Vec<u8>, Option<&str>); 5] = [
            ("whole", publish.clone(), None),
            (
                "five length bytes",
                vec![0x30, 0xff, 0xff, 0xff, 0xff, 0x01],
                Some("remaining length"),
            ),
            ("over the bound", over, Some("exceeds limit")),
            (
                "short body",
                publish[..publish.len() - 1].to_vec(),
                Some("packet body"),
            ),
            ("reserved flags", vec![0xc1, 0x00], Some("MQTT")),
        ];
        for (name, bytes, want) in table {
            let got = read_packet(&mut bytes.as_slice()).await;
            match want {
                None => assert!(got.is_ok(), "{name}: {got:?}"),
                Some(words) => {
                    let err = format!("{:#}", got.expect_err(name));
                    assert!(err.contains(words), "{name}: {err}");
                }
            }
        }
    }

    fn encode_remaining(length: usize, out: &mut Vec<u8>) {
        pod_wormhole::mqtt::packet::encode_length(length, out).unwrap();
    }
}
