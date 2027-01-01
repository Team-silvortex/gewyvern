use super::*;

#[test]
fn describe_and_suspended_portal_use_the_correct_operation_slots() {
    let r = diagnose(EXTENDED).unwrap();
    assert_eq!(r.assessment, Assessment::Observed);
    let summary = r.exchange_summary.unwrap();
    assert_eq!(
        (summary.cycles, summary.syncs, summary.portal_suspensions),
        (2, 1, 1)
    );
    let cycles = r.observations[0].cycles.as_ref().unwrap();
    let ops = &cycles[0].operations;
    assert_eq!(ops.len(), 7);
    assert_eq!(ops[1].request, Kind::DescribeStatement);
    assert_eq!(ops[1].parameter_description_index, Some(8));
    assert_eq!(ops[1].terminal_index, Some(9));
    assert_eq!(ops[3].request, Kind::DescribePortal);
    assert_eq!(ops[3].terminal_index, Some(11));
    assert_eq!(ops[4].data_rows, 1);
    assert_eq!(ops[4].disposition, Disposition::Suspended);
    assert_eq!(ops[5].data_rows, 1);
    assert_eq!(ops[5].disposition, Disposition::Completed);
    assert_eq!(ops[6].terminal_index, Some(19));
    assert_eq!(cycles[1].mode, Mode::Simple);
    assert_eq!(cycles[1].previous_ready, cycles[0].ready);
    assert_eq!(cycles[1].ready.unwrap().state, State::I);
}

#[test]
fn async_events_flush_and_multiple_simple_completions_do_not_acknowledge_requests() {
    let v = trace(
        "I query row_description data_row notification_response command_complete command_complete I parse flush notice_response parse_complete bind bind_complete describe_portal no_data execute sync parameter_status empty_query_response I",
    );
    let r = read(&v);
    let summary = r.exchange_summary.unwrap();
    assert_eq!((summary.cycles, summary.syncs_with_ready), (2, 1));
    assert_eq!(r.totals.notifications, 1);
    let cycles = r.observations[0].cycles.as_ref().unwrap();
    assert_eq!(cycles[0].operations[0].data_rows, 1);
    assert_eq!(cycles[0].operations[0].terminal_index, Some(7));
    assert_eq!(cycles[1].operations[0].terminal_index, Some(11));
    assert_eq!(cycles[1].operations[3].terminal_index, Some(19));
    assert_eq!(
        read(&trace("I query error E"))
            .exchange_summary
            .unwrap()
            .errors_with_sync_and_ready,
        0
    );
}

#[test]
fn only_an_empty_simple_result_ends_the_sequence_before_ready() {
    let r = read(&trace(
        "I query query command_complete notice_response error I empty_query_response notification_response I",
    ));
    let cycles = r.observations[0].cycles.as_ref().unwrap();
    assert_eq!(cycles[0].error_stage, Some(Kind::Query));
    assert_eq!(cycles[0].error_index, Some(5));
    assert_eq!(cycles[1].status, Status::Ready);
    assert_eq!(cycles[1].previous_ready, cycles[0].ready);
    assert_eq!(cycles[1].operations[0].terminal_index, Some(9));

    let r = read(&trace("I execute sync empty_query_response error E"));
    let cycle = &r.observations[0].cycles.as_ref().unwrap()[0];
    assert_eq!(cycle.error_stage, Some(Kind::Sync));
    assert_eq!(cycle.operations[0].disposition, Disposition::Completed);
}

#[test]
fn every_supported_extended_stage_can_fail_and_realign_at_its_own_sync() {
    for (request, stage) in [
        ("parse", Kind::Parse),
        ("bind", Kind::Bind),
        ("describe_portal", Kind::DescribePortal),
        ("describe_statement", Kind::DescribeStatement),
        ("execute", Kind::Execute),
        ("close", Kind::Close),
    ] {
        let v = trace(&format!(
            "I {request} flush error close sync bind sync I bind_complete I"
        ));
        let r = read(&v);
        let cycles = r.observations[0].cycles.as_ref().unwrap();
        assert_eq!(cycles[0].error_stage, Some(stage));
        assert_eq!(
            cycles[0].operations[1].disposition,
            Disposition::InferredSkipped
        );
        assert_eq!(cycles[1].status, Status::Ready);
    }
    let v = trace("I describe_statement sync parameter_description error I");
    assert_eq!(
        read(&v).observations[0].cycles.as_ref().unwrap()[0].error_stage,
        Some(Kind::DescribeStatement)
    );
}

#[test]
fn impossible_reply_order_does_not_resynchronize_by_searching_a_later_cycle() {
    for sequence in [
        "parse sync parse_complete I",
        "I I",
        "I error",
        "I command_complete",
        "I parse bind sync bind_complete parse_complete I",
        "I parse sync bind sync bind_complete I parse_complete I",
        "I bind sync bind_complete bind_complete I",
        "I describe_statement sync no_data I",
        "I describe_statement sync parameter_description parameter_description no_data I",
        "I describe_portal sync parameter_description row_description I",
        "I execute sync row_description command_complete I",
        "I execute sync data_row empty_query_response I",
        "I execute sync portal_suspended command_complete I",
        "I close sync I",
        "I execute command_complete I",
        "I parse bind flush error bind_complete sync I",
        "I parse flush error I",
        "I parse sync error error I",
        "I sync sync I I I",
        "I query I",
        "I query data_row command_complete I",
        "I query row_description I",
        "I query empty_query_response command_complete I",
        "I parse query",
    ] {
        reject(&trace(sequence));
    }
}

#[test]
fn unclosed_groups_do_not_invent_state_or_claim_an_unseen_ready() {
    for (sequence, status) in [
        ("I parse", Status::AwaitingResponse),
        ("I parse parse_complete", Status::AwaitingSync),
        ("I parse sync parse_complete", Status::AwaitingReady),
        ("I query command_complete", Status::AwaitingReady),
    ] {
        let r = read(&trace(sequence));
        assert_eq!(r.assessment, Assessment::Gaps);
        let c = &r.observations[0].cycles.as_ref().unwrap()[0];
        assert_eq!(c.status, status, "{sequence}");
        assert!(c.ready.is_none());
    }
    let r = read(&trace("I parse sync execute sync"));
    let cycles = r.observations[0].cycles.as_ref().unwrap();
    assert_eq!(cycles[0].previous_ready.unwrap().state, State::I);
    assert!(cycles[1].previous_ready.is_none());
}
