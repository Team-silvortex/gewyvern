use crate::control_fixture::{byte, check, edit};
use crate::package_fixture::Entry;
use crate::support::{messages::tcp, remote_storage::*};
use gewyvern::ledger::{
    FactEnvelope,
    PacketDir::{Egress, Ingress},
};

fn send(port: u16, b: &[u8]) -> FactEnvelope {
    tcp(3, 42, 45000, port, Egress, b)
}

fn reply(port: u16, b: &[u8]) -> FactEnvelope {
    tcp(4, 42, 45000, port, Ingress, b)
}

#[test]
fn rdp_connect_denial_and_disconnect_are_distinct() {
    let connect = Entry::new("rdp", "connect", 3389);
    let denied = Entry::new("rdp", "denied", 3389);
    for entry in [&connect, &denied] {
        check(entry, &[], &[], None);
        check(
            entry,
            &[send(3389, &[3, 0, 0, 0, 0, 0xe0]), reply(3389, &[3])],
            &[],
            None,
        );
    }
    let req = send(3389, &x224(0xe0, Some(1)));
    let confirm = reply(3389, &x224(0xd0, Some(2)));
    let failure = reply(3389, &x224(0xd0, Some(3)));
    let sent = "send_x224_connect";
    let received = "receive_x224_confirm";
    let failed = "receive_negotiation_failure";
    check(
        &connect,
        &[req.clone(), confirm.clone()],
        &[sent, received],
        Some("rdp_connect"),
    );
    check(&connect, &[req.clone(), failure.clone()], &[sent], None);
    check(
        &denied,
        &[req.clone(), failure.clone()],
        &[sent, failed],
        Some("rdp_denied"),
    );
    check(&denied, std::slice::from_ref(&failure), &[failed], None);
    check(
        &denied,
        &[req.clone(), byte(&failure, 6, 1)],
        &[sent, failed],
        None,
    );
    check(
        &denied,
        &[req.clone(), byte(&failure, 13, 7)],
        &[sent],
        None,
    );
    let disconnect = tcp(5, 42, 45000, 3389, Ingress, &x224(0x80, None));
    check(
        &denied,
        &[req, confirm, disconnect],
        &[sent, "receive_x224_disconnect"],
        None,
    );
}

#[test]
fn rdp_channel_requires_both_directions_on_one_channel() {
    let entry = Entry::new("rdp", "channel", 3389);
    let req = send(3389, &channel(0x64, 1003));
    let res = reply(3389, &channel(0x68, 1003));
    let phases = ["send_channel_data", "receive_channel_data"];
    check(&entry, &[], &[], None);
    check(
        &entry,
        &[req.clone(), res.clone()],
        &phases,
        Some("rdp_channel"),
    );
    check(
        &entry,
        &[req.clone(), reply(3389, &channel(0x68, 1004))],
        &phases,
        None,
    );
    check(
        &entry,
        &[req.clone(), byte(&res, 13, 2)],
        &phases[..1],
        None,
    );
    check(
        &entry,
        &[byte(&req, 7, 0x68), byte(&res, 7, 0x64)],
        &[],
        None,
    );
    let mut long = channel(0x64, 1003);
    long[3] = 143;
    long[13..15].copy_from_slice(&[0x80, 128]);
    long.resize(143, 0);
    check(
        &entry,
        &[send(3389, &long), res],
        &phases,
        Some("rdp_channel"),
    );
}

#[test]
fn smb_direct_tcp_matches_command_and_full_message_id() {
    for (name, command, stem) in [
        ("negotiate", 0, "negotiate"),
        ("session", 1, "session_setup"),
        ("tree", 3, "tree_connect"),
    ] {
        let entry = Entry::new("smb", name, 445);
        let phases: [&str; 2] = [&format!("send_{stem}"), &format!("receive_{stem}")];
        let req = send(445, &smb(command, false, 7));
        let res = reply(445, &smb(command, true, 7));
        check(&entry, &[], &[], None);
        check(
            &entry,
            &[req.clone(), res.clone()],
            &phases,
            Some(&format!("smb_{name}")),
        );
        check(&entry, &[req.clone(), byte(&res, 35, 1)], &phases, None);
        check(
            &entry,
            &[
                req.clone(),
                edit(res.clone(), |p| p.local_port = Some(45001)),
            ],
            &phases,
            None,
        );
        let late = tcp(5, 42, 45000, 445, Ingress, &smb(command, true, 7));
        check(
            &entry,
            &[req.clone(), byte(&res, 35, 1), late],
            &[phases[0], phases[1], phases[1]],
            Some(&format!("smb_{name}")),
        );
        for (offset, value) in [
            (1, 1),
            (5, 0),
            (8, 32),
            (12, 1),
            (17, 1),
            (20, 0),
            (20, 3),
            (24, 8),
            (68, 0),
        ] {
            check(
                &entry,
                &[req.clone(), byte(&res, offset, value)],
                &phases[..1],
                None,
            );
        }
        check(
            &entry,
            &[
                req,
                reply(445, &smb(if command == 0 { 1 } else { 0 }, true, 7)),
            ],
            &phases[..1],
            None,
        );
    }
}

#[test]
fn s3_service_root_is_not_an_object_or_a_bucket_listing() {
    let list = Entry::new("s3", "list-buckets", 80);
    let get = Entry::new("s3", "get-object", 80);
    let root = send(80, b"GET / HTTP/1.1\r\nHost: s3.amazonaws.com\r\n\r\n");
    let object = send(80, OBJECT);
    let res = reply(80, OK);
    check(
        &list,
        &[root.clone(), res.clone()],
        &["send_list_buckets", "receive_response"],
        Some("s3_list_buckets"),
    );
    check(&get, &[root, res.clone()], &["receive_response"], None);
    check(
        &list,
        &[object.clone(), res.clone()],
        &["receive_response"],
        None,
    );
    for req in [
        &b"GET "[..],
        b"GET /fixture/ HTTP/1.1\r\nHost: s3.amazonaws.com\r\n\r\n",
        b"GET / HTTP/1.1\r\nHost: fixture.s3.amazonaws.com\r\n\r\n",
        b"GET /item?acl HTTP/1.1\r\nHost: fixture.s3.amazonaws.com\r\n\r\n",
        b"GET /fixture/item HTTP/1.1\r\nHost: example.test\r\n\r\n",
        b"GET /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com.example.test\r\n\r\n",
        b"GET /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com\r\nHost: s3.amazonaws.com\r\n\r\n",
        b"GET /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com\r\n",
    ] {
        for entry in [&list, &get] {
            check(
                entry,
                &[send(80, req), res.clone()],
                &["receive_response"],
                None,
            );
        }
    }
    for raw in [
        &b"HTTP"[..],
        b"HTTP/1.1 100 Continue\r\n\r\n",
        b"HTTP/1.1 2000 OK\r\n\r\n",
    ] {
        check(
            &get,
            &[object.clone(), reply(80, raw)],
            &["send_get_object"],
            None,
        );
    }
    let other = tcp(
        4,
        42,
        45000,
        80,
        Egress,
        b"GET / HTTP/1.1\r\nHost: example.test\r\n\r\n",
    );
    let late = tcp(5, 42, 45000, 80, Ingress, OK);
    check(
        &get,
        &[object, other, late],
        &["send_get_object", "receive_response"],
        None,
    );
}

#[test]
fn s3_method_and_final_response_shape_do_not_imply_success() {
    for (name, method, target) in [
        ("list-buckets", "GET", "s3.us-east-1.amazonaws.com"),
        ("get-object", "GET", "fixture.s3.us-east-1.amazonaws.com"),
        ("head-object", "HEAD", "fixture.s3.amazonaws.com"),
        ("put-object", "PUT", "fixture.s3.amazonaws.com"),
        ("delete-object", "DELETE", "fixture.s3.amazonaws.com"),
    ] {
        let entry = Entry::new("s3", name, 80);
        let key = if name == "list-buckets" { "" } else { "item" };
        let body = if method == "PUT" {
            "Content-Length: 3\r\n\r\nabc"
        } else {
            "\r\n"
        };
        let request = format!("{method} /{key} HTTP/1.1\r\nhOsT: {target}:80\r\n{body}");
        let req = send(80, request.as_bytes());
        let res = reply(80, b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        let stem = name.replace('-', "_");
        let phases: [&str; 2] = [&format!("send_{stem}"), "receive_response"];
        check(&entry, &[], &[], None);
        check(
            &entry,
            &[req.clone(), res.clone()],
            &phases,
            Some(&format!("s3_{stem}")),
        );
        check(&entry, std::slice::from_ref(&req), &phases[..1], None);
        check(
            &entry,
            &[req, edit(res, |p| p.sk_cookie = Some(43))],
            &phases,
            None,
        );
    }
    let entry = Entry::new("s3", "put-object", 80);
    check(&entry, &[send(80, b"PUT /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com\r\nx-amz-copy-source: /fixture/other\r\n\r\n")], &[], None);
}

#[test]
fn s3_interim_status_does_not_consume_the_final_response() {
    let entry = Entry::new("s3", "get-object", 80);
    let phases = ["send_get_object", "receive_response"];
    let req = send(80, OBJECT);
    let final_reply = tcp(5, 42, 45000, 80, Ingress, OK);
    for (middle, qualified) in [
        (&b"HTTP/1.1 100 Continue\r\n\r\n"[..], true),
        (b"HTTP/1.1 103 Early Hints\r\nLink: fixture\r\n\r\n", true),
        (b"HTTP/1.1 101 Switching Protocols\r\n\r\n", false),
        (b"HTTP/1.1 100 Continue\r\n\r\nunknown", false),
        (b"", true),
    ] {
        check(
            &entry,
            &[req.clone(), reply(80, middle), final_reply.clone()],
            &phases,
            qualified.then_some("s3_get_object"),
        );
    }
}

#[test]
fn s3_request_headers_must_fit_the_sample() {
    let entry = Entry::new("s3", "get-object", 80);
    let prefix = "GET /fixture/item HTTP/1.1\r\nHost: s3.amazonaws.com\r\nX-Fixture: ";
    for size in [512, 513] {
        let request = format!("{prefix}{}\r\n\r\n", "a".repeat(size - prefix.len() - 4));
        let req = send(80, request.as_bytes());
        if size == 512 {
            check(
                &entry,
                &[req, reply(80, OK)],
                &["send_get_object", "receive_response"],
                Some("s3_get_object"),
            );
        } else {
            check(&entry, &[req, reply(80, OK)], &["receive_response"], None);
        }
    }
}
