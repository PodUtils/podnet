//! A local SOCKS greeting for the accept loop. It uses no client slot.
use std::future::Future;

use anyhow::{ensure, Context, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::sync::{mpsc, Mutex};

use super::Door;

pub(super) struct Local {
    send: mpsc::Sender<DuplexStream>,
    receive: Mutex<mpsc::Receiver<DuplexStream>>,
}

impl Door {
    /// Let the accept loop serve the supervisor of this door.
    pub fn with_local_check(mut self) -> Self {
        let (send, receive) = mpsc::channel(8);
        self.local = Some(Local {
            send,
            receive: Mutex::new(receive),
        });
        self
    }

    /// Ask the accept loop for a SOCKS greeting. Never send a target.
    pub async fn local_check(&self) -> Result<()> {
        let clients = self.local.as_ref().context("the door has no local check")?;
        let (mut client, server) = tokio::io::duplex(16);
        client.write_all(&[5, 1, 0]).await?;
        client.shutdown().await?;
        clients.send.send(server).await?;
        let mut reply = [0; 2];
        client.read_exact(&mut reply).await?;
        ensure!(reply == [5, 0], "the door refused the greeting");
        Ok(())
    }

    pub(super) async fn accept<T>(
        &self,
        next: impl Future<Output = std::io::Result<T>>,
    ) -> std::io::Result<T> {
        let Some(clients) = &self.local else {
            return next.await;
        };
        tokio::pin!(next);
        loop {
            tokio::select! {
                result = &mut next => return result,
                Some(stream) = async { clients.receive.lock().await.recv().await } => {
                    // The stream contains just a greeting and EOF. The reader
                    // writes the method, then reaches EOF before any dial.
                    let _ = self.handle(stream).await;
                }
            }
        }
    }
}
