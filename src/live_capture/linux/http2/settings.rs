use super::{Flow, Value, json};

// SETTINGS ACKs have no ID. Both TCP directions are ordered separately; the
// server-side ACK count stored with a promise indexes the client's FIFO.
pub(super) fn join(server: &Flow, client: &Flow) -> Result<Value, &'static str> {
    let (sent, acks) = (client.settings_frames, server.settings_acks);
    if sent == 0 || sent > 16 || acks > 16 || server.count > 24 {
        return Err("invalid_map_record");
    }
    if acks > sent {
        return Err("unmatched_ack");
    }
    if sent < 16 && client.settings_changes >> (sent * 2) != 0 {
        return Err("invalid_map_record");
    }
    let mut states = [None; 17];
    let mut frames = Vec::new();
    for i in 0..sent as usize {
        let change = match (client.settings_changes >> (i * 2)) & 3 {
            0 => None,
            1 => Some(false),
            2 => Some(true),
            _ => return Err("invalid_map_record"),
        };
        states[i + 1] = change.or(states[i]);
        frames.push(json!({"round":i+1,"enable_push":change}));
    }
    let mut promises = Vec::new();
    let mut previous = 0;
    for (&tag, item) in server.tags[..server.count as usize]
        .iter()
        .zip(&server.items)
    {
        if tag & 7 != 5 {
            continue;
        }
        let round = u32::from(tag >> 3);
        if round < previous || round > acks {
            return Err("invalid_map_record");
        }
        previous = round;
        let evidence = match states[round as usize] {
            None => "default_enabled",
            Some(true) => "acknowledged_enabled",
            Some(false) => "acknowledged_disabled",
        };
        promises.push(
            json!({"parent_stream_id":item.stream,"promised_stream_id":item.detail,
            "acknowledged_round":round,"evidence":evidence}),
        );
    }
    Ok(
        json!({"status":"framed","client_frames":frames,"acks_received":acks,"pending_frames":sent-acks,
              "advertised_enabled":states[sent as usize].unwrap_or(true),
              "acknowledged_enabled":states[acks as usize].unwrap_or(true),"promises":promises}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_capture::linux::http2::{Item, pair_settings};

    fn client(sent: u32, changes: u32) -> Flow {
        Flow {
            port: 80,
            preface: 1,
            magic: 24,
            settings_frames: sent,
            settings_changes: changes,
            ..Flow::default()
        }
    }
    fn server(acks: u32, rounds: &[u8]) -> Flow {
        let mut s = Flow {
            port: 80,
            preface: 1,
            settings_acks: acks,
            count: rounds.len() as u32,
            ..Flow::default()
        };
        for (i, round) in rounds.iter().enumerate() {
            s.tags[i] = 5 | (round << 3);
            s.items[i] = Item {
                stream: 1,
                detail: 2 * (1 + i as u32),
            };
        }
        s
    }
    #[test]
    fn promises_use_ack_at_promise_not_at_detach() {
        // Empty first frame; disable, unrelated, re-enable, pending disable.
        let (row, partial) = pair_settings(
            1,
            Some(server(4, &[0, 1, 2, 3, 4])),
            Some(client(5, 1 << 2 | 2 << 6 | 1 << 8)),
        );
        assert!(!partial);
        let d = &row["push_settings"];
        assert_eq!(d["pending_frames"], 1);
        assert_eq!(d["advertised_enabled"], false);
        assert_eq!(d["acknowledged_enabled"], true);
        let expected = [
            "default_enabled",
            "default_enabled",
            "acknowledged_disabled",
            "acknowledged_disabled",
            "acknowledged_enabled",
        ];
        for (p, s) in d["promises"].as_array().unwrap().iter().zip(expected) {
            assert_eq!(p["evidence"], s);
        }
        assert_eq!(row["server"]["events"].as_array().unwrap().len(), 5);
    }
    #[test]
    fn cannot_join_incomplete_or_inconsistent_directions() {
        for (s, c, status) in [
            (server(0, &[]), None, "unavailable"),
            (server(2, &[]), Some(client(1, 0)), "unmatched_ack"),
            (server(1, &[1, 0]), Some(client(1, 0)), "invalid_map_record"),
            (server(0, &[1]), Some(client(1, 0)), "invalid_map_record"),
            (server(0, &[]), Some(client(1, 3)), "invalid_map_record"),
            (server(0, &[]), Some(client(1, 4)), "invalid_map_record"),
        ] {
            let (v, partial) = pair_settings(7, Some(s), c);
            assert!(partial);
            assert_eq!(v["push_settings"], json!({"status":status}));
        }
        assert!(join(&server(16, &[16]), &client(16, 2 << 30)).is_ok());
    }
}
