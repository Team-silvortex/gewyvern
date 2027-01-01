using System.Text.Json;
using System.Text.Json.Serialization;

// Project only the answer, never a SavedComparison (paths, aliases, source
// identities and capture details are not desktop action parameters or results).
internal sealed record DesktopLeseAnswer(string Assessment, SavedTimeline Timeline, string? Rule,
    string? BindingA, string? BindingB)
{
    internal static DesktopLeseAnswer From(SavedComparison result) => new(
        result.Assessment switch
        {
            "overlapping_facts" or "separate_spans" or "gaps" or "same_runtime" or "indistinguishable"
                or "unknown_span" => result.Assessment,
            _ => throw new InvalidDataException("Unknown comparison result"),
        },
        result.Timeline, // Only after ShowTimeline and CheckTimeline validate the rendered rows.
        result.LeseCheck?.Status switch
        {
            null => null,
            "passed" or "rejected" or "unavailable" or "unreadable" or "read_failed" or "compile_error"
                or "execution_error" or "not_boolean" or "no_reads" => result.LeseCheck.Status,
            _ => "error",
        }, result.Left.Binding?.Status, result.Right.Binding?.Status); // Validated by SavedEvidenceClient.Matches.
}

internal sealed record DesktopLeseReason(string Row, string Reason, string? Side);
// History is only the observation displayed in ComparisonSummary, not an old decision.
internal sealed record DesktopLeseHistory(string Assessment, SavedTimeline Timeline);
internal sealed record DesktopLeseProtocol(
    string Mode, bool Report, bool Tcp, bool Status, string? Completed, string? Secondary,
    string? Timeouts, string? Retransmissions, bool Valid, string? Feedback, ProtocolReadback? Result);
internal sealed record DesktopLeseReview(
    string? DisabledReason, string Owner, bool Busy, bool Draining, bool FileA, bool FileB, bool RuleSelected,
    bool VerifyRecords, bool RecordA, bool RecordB, bool RevisionAValid, bool RevisionBValid,
    bool ValidSince, long? SinceMs, DesktopLeseAnswer? Current, bool FullReceipt, TimelineWork? Work,
    long? BeforeCutoffA, long? BeforeCutoffB, bool CanExplain, DesktopLeseReason[]? Explanation,
    bool HasPrevious, DesktopLeseHistory? Previous, bool CanContinue, bool CanTakeOver, bool CanRelease,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Checkpoint = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] DesktopLeseProtocol? Protocol = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] DesktopLeseSources? Sources = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] DesktopLeseProgress? Progress = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] DesktopLesePlanner? Planner = null);

internal sealed partial class SavedEvidenceWindow
{
    private DesktopLeseAnswer? currentAnswer;
    private DesktopLeseHistory? previousAnswer;
    private bool FullReceipt => reviewTask is { IsCompletedSuccessfully: true, Result: not null }
        && reviewResult.IsVisible && reviewKey == "harness_verified";

    private string? LeseDisabledReason => !SavedMode ? "connected" :
        restartBlocked ? restartStatus == "restart_changed" ? "conflict" : "unavailable" :
        attached ? "remembered" :
        offered != null || prepared != null || generating ? "planner" :
        !form.IsEnabled && !LeseBusy ? "unavailable" : null;

    // This window's last observation, not a promise that another window has
    // not saved since. Only expose the state, never the storage revision.
    private string? LeseCheckpoint => !SavedMode || reviewStore == null ? null :
        forgetting ? "forgetting" :
        restartBusy ? savedVersion.HasProgress ? "restoring" : "checking" :
        restartStatus switch
        {
            "restart_save_note" => "empty",
            "restart_available" => "available",
            "restart_loaded" => "restored",
            "restart_draft" => "draft",
            "restart_incomplete" => "incomplete",
            "restart_writing" => "saving",
            "restart_saved" => "saved",
            "restart_forgotten" => "forgotten",
            "restart_invalid" => "invalid",
            "restart_session" => "requires_session",
            "restart_changed" => "conflict",
            _ => "unavailable",
        };

    internal DesktopLeseReview LeseReadback(LeseOffer? offer = null)
    {
        var owner = reviewOwner switch
        {
            ReviewOwner.Ready => "ready",
            ReviewOwner.Returning => "returning",
            _ => lesePause ? "paused" : "human",
        };
        var saved = SavedMode && !ProtocolActive;
        var bound = saved && verifyRecords.IsChecked == true;
        var valid = TryCutoff(out var cutoff);
        var allowed = MayActViaLese(release: false);
        var state = saved ? checks : null;
        var explain = state != null && LeseControl(why);
        var history = saved && previousAnswer != null && LeseControl(previous);
        return new(LeseDisabledReason, owner, LeseBusy, ReviewDraining,
            saved && left.Path != null, saved && right.Path != null,
            saved && rulePath != null, bound, bound && left.RecordPath != null, bound && right.RecordPath != null,
            bound && left.HasRevision, bound && right.HasRevision, saved && valid, saved && valid ? cutoff : null,
            saved ? currentAnswer : null, saved && FullReceipt, state?.Work,
            state?.BeforeCutoffMs.A, state?.BeforeCutoffMs.B, allowed && explain,
            explain && why.IsExpanded ? state!.Decisions.Select(d => new DesktopLeseReason(
                d.Row, JsonNamingPolicy.SnakeCaseLower.ConvertName(d.Reason.ToString()), d.Side)).ToArray() : null,
            history, history && previous.IsExpanded ? previousAnswer : null,
            allowed && LeseControl(resume), allowed && LeseControl(takeOver),
            MayActViaLese(release: true) && LeseControl(handBack), saved ? LeseCheckpoint : null,
            ProtocolActive && SavedMode ? ProtocolState() : null,
            offer?.Visible, saved ? LeseProgress(offer) : null, saved ? LesePlannerState(offer?.Channel) : null);
    }

    private DesktopLeseProtocol ProtocolState()
    {
        // A user may type arbitrary text in an invalid field. Return only
        // canonical counts and selection presence, not that text or a path.
        static string? Count(Avalonia.Controls.TextBox field) =>
            field.IsEffectivelyVisible && !string.IsNullOrEmpty(field.Text) && ValidCount(field.Text)
                ? field.Text : null;
        return new(protocol, report.Path != null, tcp.Path != null, status.Path != null,
            Count(protocolCompleted), Count(protocolSecondary), Count(protocolTimeouts),
            Count(protocolRetransmissions), ProtocolArguments() != null,
            protocolStatus == "" ? null : protocolStatus, protocolAnswer);
    }
}
