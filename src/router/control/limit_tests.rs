//! A verb and its time limit (T-1025).

use std::sync::Arc;

use crate::router::optional::lab::{sleep, Act, Lab};

const BASE: &str = "networks:\n  out: direct\nguests:\n  - wire: unix:/unused\n    net: 10.66.0.0/24\n    via: out\n";

/// A change whose network does not come up in the time of the verb is taken back.
#[tokio::test(start_paused = true)]
async fn a_reload_past_its_time_changes_nothing() {
    let lab = Lab::new([Act::Hang]);
    let router = Arc::new(lab.router(BASE).await);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.yml");
    let text = BASE.replace(
        "  out: direct",
        "  out: direct\n  extra: direct\n  warp: warp",
    );
    std::fs::write(&path, text).unwrap();
    router.set_file(Some(path));
    let before = router.control.specs();
    let err = router.within("POST", "/route/reload", b"{}").await;
    assert_eq!(err.unwrap_err().code, 504);
    assert_eq!(lab.starts(), 1);
    assert_eq!(router.control.specs(), before);
}

/// The time limit of the answer does not end the change.
#[tokio::test(start_paused = true)]
async fn a_late_change_goes_on_to_its_end() {
    let router = Arc::new(Lab::new([]).router(BASE).await);
    let other = router.live.ops.lock().await;
    let body = br#"{"name":"late","spec":"direct"}"#;
    let err = router.within("POST", "/route/add-network", body).await;
    assert_eq!(err.unwrap_err().code, 504);
    drop(other);
    sleep(1).await;
    assert!(router
        .control
        .specs()
        .iter()
        .any(|(name, _)| name == "late"));
}
