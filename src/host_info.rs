//! Background-refreshed snapshot of host network state.
//!
//! Gathering this needs a fork (`ip`) and sysfs reads, which must never happen on the
//! UI thread. A single task refreshes it periodically; consumers just read the latest
//! snapshot from a `watch` channel.

use crate::system::{self, InterfaceIpInfo};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

const REFRESH_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Debug, Default, Clone)]
pub struct HostInfo {
    pub ifaces: HashMap<String, InterfaceIpInfo>,
    pub taps: Vec<String>,
}

impl HostInfo {
    pub fn ipv4(&self, ifname: &str) -> Option<&InterfaceIpInfo> {
        self.ifaces.get(ifname)
    }
}

pub type HostInfoRx = watch::Receiver<Arc<HostInfo>>;

fn collect() -> HostInfo {
    HostInfo {
        ifaces: system::query_host_ipv4(),
        taps: system::list_host_tap_devices(),
    }
}

/// Spawn the refresh task. The first snapshot is gathered before returning, so
/// consumers never observe an empty placeholder. The task ends when every receiver
/// has been dropped.
pub async fn spawn() -> HostInfoRx {
    let initial = tokio::task::spawn_blocking(collect)
        .await
        .unwrap_or_default();
    let (tx, rx) = watch::channel(Arc::new(initial));
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(REFRESH_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await; // first tick fires immediately; we already have a snapshot
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                _ = tx.closed() => break,
            }
            if let Ok(info) = tokio::task::spawn_blocking(collect).await {
                tx.send_replace(Arc::new(info));
            }
        }
    });
    rx
}
