using Avalonia.Controls;

internal sealed record DesktopLeseVisit(string RequestId, string Action, string Status);
internal sealed record DesktopLeseProgress(bool RestartOpen, bool CanSave, bool CanRestore, bool CanForget,
    bool CanCancel, bool CanCancelRun, bool CanClearPrevious, DesktopLeseVisit? Visit);

internal sealed partial class SavedEvidenceWindow
{
    // A channel may cancel its own outstanding read, never an operator's task or
    // another read which happens to have the same inputs. The reader owns disposal.
    private sealed class DeferredRead(object channel, CancellationTokenSource slot, DesktopLeseVisit receipt)
    {
        internal readonly object Channel = channel;
        internal CancellationTokenSource? Slot = slot;
        internal DesktopLeseVisit Receipt = receipt;
    }

    private DeferredRead? deferredRead;

    internal bool TrackLeseRead(object channel, string id, string action, Task<string> result, Func<bool> current)
    {
        var slot = action switch
        {
            "review-compare" => pendingComparison,
            "review-run" => pendingReview,
            _ => null,
        };
        if (slot == null) return false;
        var read = new DeferredRead(channel, slot, new(id, action, "pending"));
        deferredRead = read;
        _ = FinishLeseReadAsync(read, result, current);
        return true;
    }

    private async Task FinishLeseReadAsync(DeferredRead read, Task<string> result, Func<bool> current)
    {
        string outcome;
        try
        {
            outcome = await result;
            if (outcome is "applied" or "failed" && !current()) outcome = "superseded";
        }
        catch (Exception) { outcome = "unknown"; } // Never replay an unconfirmed dispatch.
        if (deferredRead != read || lifetime.IsCancellationRequested) return;
        read.Slot = null;
        read.Receipt = read.Receipt with { Status = outcome };
        LeseRevision++;
    }

    private bool CanCancelLeseRead(LeseOffer? offer, bool run)
    {
        if (offer == null || !SavedMode || ProtocolActive || reviewOwner != ReviewOwner.Ready || attached
            || restartBlocked || closingForReview || !LeseControl(run ? cancelReview : cancelComparison)) return false;
        if (run && LeseOwnsPlan && lesePlan?.Channel == offer.Channel && !LeseBusy
            && (offered != null || prepared != null)) return true;
        var slot = run ? pendingReview : pendingComparison;
        return slot is { IsCancellationRequested: false }
            && deferredRead is { Receipt.Status: "pending" } read
            && read.Channel == offer.Channel && ReferenceEquals(read.Slot, slot);
    }

    private string CancelLeseRead(LeseOffer? offer, bool run)
    {
        if (!CanCancelLeseRead(offer, run)) return "disabled";
        var slot = run ? pendingReview : pendingComparison;
        (run ? cancelReview : cancelComparison).RaiseEvent(new LeseClick());
        // Applied means cancellation was requested. Busy/draining independently
        // report when the worker has really returned.
        return (slot == null ? offered == null && prepared == null : slot.IsCancellationRequested)
            ? "applied" : "failed";
    }

    private bool LeseRestartReady => SavedMode && !ProtocolActive && reviewStore != null
        && reviewOwner == ReviewOwner.Ready && !LeseBusy && !restartBlocked
        && offered == null && prepared == null && LeseControl(restart);

    private DesktopLeseProgress LeseProgress(LeseOffer? offer)
    {
        bool Available(Button button) => LeseRestartReady && restart.IsExpanded && LeseControl(button);
        return new(restart.IsExpanded, Available(remember), Available(restore), Available(forget),
            CanCancelLeseRead(offer, false), CanCancelLeseRead(offer, true),
            MayActViaLese(false) && previous.IsExpanded && LeseControl(clearPrevious),
            deferredRead is { } read && read.Channel == offer?.Channel ? read.Receipt : null);
    }

    private async Task<string> RequestCheckpointAsync(string action, Button button, string text)
    {
        bool Ready() => LeseRestartReady && restart.IsExpanded && LeseControl(button);
        if (!Ready()) return "disabled";
        var label = $"{Text("restart_title")}\n\n{Text(text)}\n{restartNote.Text}";
        if (await ConfirmReviewLeseAsync(action, label) is { } refused) return refused;
        if (!Ready()) return "superseded";
        var click = new LeseClick();
        button.RaiseEvent(click);
        if (click.Completion is not { } task) return "disabled";
        await task;
        if (lifetime.IsCancellationRequested || restartTask != task || !IsVisible) return "superseded";
        if (restartBlocked) return "failed";
        return action switch
        {
            "review-save" when attached && LeseCheckpoint == "saved" => "applied",
            // A successful restore can switch to connected selectors. Their
            // checkpoint projection stays private; use the committed UI state.
            "review-restore" when attached && restartStatus == "restart_loaded" => "applied",
            "review-forget" when !attached && LeseCheckpoint == "forgotten" => "applied",
            _ when LeseCheckpoint is "invalid" or "requires_session" => "failed",
            _ => "superseded",
        };
    }
}
