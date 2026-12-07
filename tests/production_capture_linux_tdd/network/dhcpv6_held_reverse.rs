//! Keep the old retry reply in one queue while the new transaction goes through another.
use super::*;

pub(super) fn measure(
    dir: &Path,
    b: &str,
    scope: &Scope,
    mid_scope: &Scope,
    wire: &[(u8, [u8; 3])],
) {
    let confirmed_path = dir.join("confirmed-before-stale");
    let both_path = dir.join("completed-plus-stale");
    let tail_path = dir.join("stale-only");
    let confirmed = observer(scope, &confirmed_path);
    let both = observer(mid_scope, &both_path);

    plug(b, "release");
    until(|| depth(b) == 1);
    // The higher priority filter only affects future enqueues. The existing skb stays on 30:.
    add_plug(b, "1:2", "20:", "1");
    assert_eq!(plug_depth(b, "20:"), 0);
    fs::write(dir.join("first-b-released"), []).unwrap();
    until(|| plug_depth(b, "20:") == 1);
    assert_eq!(depth(b), 1);
    change_plug(b, "1:2", "20:", "release_indefinite");
    until(|| dir.join("got-first-followup").is_file());
    assert_eq!(plug_depth(b, "20:"), 0);
    assert_eq!(depth(b), 1);
    checkpoint(
        confirmed,
        &confirmed_path,
        &dir.join("confirmed-oracle.json"),
        &wire[..3],
        true,
    );

    // A matching operation already exists in the longer window. Test the late datagram
    // independently rather than using its unchanged operation-kind count as proof.
    let tail = observer(scope, &tail_path);
    assert_eq!(depth(b), 1);
    plug(b, "release_indefinite");
    fs::write(dir.join("b-released"), []).unwrap();
    until(|| dir.join("got-last-followup").is_file());
    assert_eq!(depth(b), 0);
    assert_eq!(plug_depth(b, "20:"), 0);
    checkpoint(
        tail,
        &tail_path,
        &dir.join("tail-oracle.json"),
        &wire[3..],
        false,
    );
    checkpoint(
        both,
        &both_path,
        &dir.join("completed-plus-stale-oracle.json"),
        wire,
        true,
    );
}

#[test]
#[ignore = "Linux root/BPF, dnsmasq and tc plug/flower; GEWY_DHCP6_NEW_FIRST_OUT=fresh directory"]
fn production_cli_dhcpv6_new_reply_before_stale_retry() {
    let out = PathBuf::from(std::env::var_os("GEWY_DHCP6_NEW_FIRST_OUT").unwrap());
    assert!(out.is_absolute());
    run_entry(
        &out,
        Case::HeldRenew(Held::NextRenew(ReplyOrder::NewFirst)),
        "renew",
    );
}
