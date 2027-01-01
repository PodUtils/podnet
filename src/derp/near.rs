//! The nearest server of DERP for the home of a pair.

use anyhow::Result;
use futures::stream::{FuturesUnordered, StreamExt as _};
use pod_identity::Identity;

use super::{online_with, probe, Online, Probing, Road, Server};
/// [`super::online`] for a node whose home stays with its pair: the servers of tailcat's
/// fleet in `road` are asked at one time, and the first answer, the nearest server,
/// goes first. Each round trip of each session over DERP passes the home.
pub async fn online_near(me: &Identity, road: &Road) -> Result<Online> {
    let near = nearest(road, probe()).await;
    let (road, probe) = (nearest_first(road, near.as_ref()), probe());
    let check = move |server: &Server| -> Probing {
        // It answered a moment ago.
        match near.as_ref() == Some(server) {
            true => Box::pin(async { Ok(()) }),
            false => probe(server),
        }
    };
    online_with(me, &road, check).await
}

/// The first server of tailcat's fleet in `road` that answers `probe`.
async fn nearest(road: &Road, probe: impl Fn(&Server) -> Probing) -> Option<Server> {
    let fleet = road.servers.iter().filter(|server| server.in_fleet());
    let mut asked: FuturesUnordered<_> = fleet
        .map(|server| {
            let answer = probe(server);
            async move { answer.await.is_ok().then(|| server.clone()) }
        })
        .collect();
    if asked.len() < 2 {
        return None;
    }
    while let Some(answer) = asked.next().await {
        if answer.is_some() {
            return answer;
        }
    }
    None
}

/// `road` with `first` before its other servers.
fn nearest_first(road: &Road, first: Option<&Server>) -> Road {
    let mut road = road.clone();
    // A stable sort: the others keep their order.
    road.servers.sort_by_key(|server| Some(server) != first);
    road
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use pod_derp::servers;

    use super::*;

    /// The first answer of the fleet goes first, and the others keep their order. A
    /// server of the user, and one that answers with an error, are never first.
    #[tokio::test(start_paused = true)]
    async fn the_nearest_server_of_the_fleet_goes_first() {
        let fleet = servers::tailcat_fleet();
        let own = Server::parse("derp.example.org").unwrap();
        let mut list = vec![own.clone()];
        list.extend(fleet.clone());
        let road = Road::out(list.clone());
        let after = |ms: [Option<u64>; 4]| {
            let (fleet, own) = (fleet.clone(), own.clone());
            move |server: &Server| -> Probing {
                assert_ne!(*server, own, "a server of the user is not asked");
                let at = fleet.iter().position(|s| s == server).unwrap();
                Box::pin(async move {
                    tokio::time::sleep(Duration::from_millis(ms[at].unwrap_or(1))).await;
                    ms[at].map(drop).ok_or_else(|| "away".to_string().into())
                })
            }
        };
        let near = nearest(&road, after([Some(90), Some(20), None, Some(140)])).await;
        assert_eq!(near.as_ref(), Some(&fleet[1]));
        let order = nearest_first(&road, near.as_ref()).servers;
        let want = [&fleet[1], &own, &fleet[0], &fleet[2], &fleet[3]];
        assert_eq!(order.iter().collect::<Vec<_>>(), want);
        assert_eq!(nearest(&road, after([None; 4])).await, None);
        assert_eq!(nearest_first(&road, None).servers, list);
        // The list of a user with none of the fleet: nobody is asked.
        assert_eq!(
            nearest(&Road::out(vec![own.clone()]), after([None; 4])).await,
            None
        );
    }
}
