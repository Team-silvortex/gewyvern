using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    // Bind the task to the *event*, not the last task stored on the window.
    // A handler can finish synchronously, or be replaced while the reader drains.
    private sealed class LeseClick() : RoutedEventArgs(Button.ClickEvent)
    {
        internal Task? Completion { get; set; }
    }

    private static T OnClick<T>(RoutedEventArgs e, T task) where T : Task
    {
        if (e is LeseClick click) click.Completion = task;
        return task;
    }

    internal long LeseRevision { get; private set; }
    private long retiredReads;
    private bool lesePause;
    private bool SavedMode => live.IsChecked == false;
    private bool LeseBusy => busy || pendingReview != null || HandBackPending || restartBusy || writing || forgetting
        || closingForReview || reviewOwner == ReviewOwner.Returning;

    internal async Task<bool> AwaitLeseOpeningAsync()
    {
        if (initialInspection is not { IsCompleted: false } opening) return true;
        var revision = LeseRevision;
        try
        {
            var change = await opening.WaitAsync(TimeSpan.FromSeconds(5), lifetime.Token);
            return change == (revision, LeseRevision);
        }
        catch (OperationCanceledException) when (lifetime.IsCancellationRequested) { return false; }
        catch (TimeoutException) { return false; }
    }

    private void ObserveLeseReview()
    {
        foreach (var toggle in new[] { why, previous, planner, restart })
            toggle.PropertyChanged += (_, e) =>
            {
                if (e.Property == Expander.IsExpandedProperty) LeseChanged();
            };
        AddHandler(KeyDownEvent, (_, _) => ReleaseLesePause(), RoutingStrategies.Tunnel, handledEventsToo: true);
        AddHandler(PointerPressedEvent, (_, _) => ReleaseLesePause(), RoutingStrategies.Tunnel, handledEventsToo: true);
    }

    // A local pause is resumable by Lese only until the person intervenes.
    // Getting a fresh offer is not authority to end a human takeover.
    private void ReleaseLesePause()
    {
        if (!lesePause) return;
        lesePause = false;
        LeseRevision++;
        RefreshTakeover();
    }

    private void LeseChanged()
    {
        ReleaseLesePause();
        LeseRevision++;
    }

    private void RetireLeseRead()
    {
        retiredReads++;
        LeseChanged();
    }

    private bool LeseControl(Control target) => target.IsEffectivelyEnabled && target.IsEffectivelyVisible
        && TopLevel.GetTopLevel(target) == this;

    // A busy slot belongs to the person, even after cancellation until it drains.
    // Offer the same operations that the current owner can actually dispatch.
    private bool MayActViaLese(bool release) => LeseDisabledReason == null && !LeseBusy
        && (release ? inControl && lesePause : !inControl);

    internal async Task<string> ApplyLeseAsync(string action, string value, string? side)
    {
        Dispatcher.UIThread.VerifyAccess();
        if (lifetime.IsCancellationRequested || !IsVisible || !IsEffectivelyEnabled) return "stale";
        var release = action is "review-hand-back" or "review-end-takeover";
        if (!MayActViaLese(release)) return "disabled";
        switch (action)
        {
            case "review-verify-records":
            case "review-alias":
            case "review-revision":
            case "review-pick-record":
            case "review-clear-record":
            case "review-pick-file":
            case "review-clear-file":
            case "review-since":
            case "review-pick-rule":
            case "review-clear-rule":
                return await ApplyLeseConditionAsync(action, value, side);
            case var _ when value != "" || side != null:
                return "invalid_argument";
            case "review-compare":
                return await ReadViaClickAsync(compare);
            case "review-compare-verify":
                return await ReadViaClickAsync(compareVerify);
            case "review-run":
                return await ReadViaClickAsync(review);
            case "review-continue":
                return await ReadViaClickAsync(resume);
            case "review-why":
                return ToggleReview(why);
            case "review-previous":
                return ToggleReview(previous);
            case "review-take-over":
                if (!LeseControl(takeOver)) return "disabled";
                takeOver.RaiseEvent(new LeseClick());
                if (!inControl) return "failed";
                lesePause = true;
                RefreshTakeover();
                return "applied";
            case "review-hand-back":
                return await ReadViaClickAsync(handBack);
            case "review-end-takeover":
                if (!LeseControl(endTakeover)) return "disabled";
                endTakeover.RaiseEvent(new LeseClick());
                return reviewOwner == ReviewOwner.Ready ? "applied" : "failed";
            default:
                return "invalid";
        }
    }

    private string ToggleReview(Expander expander)
    {
        if (!LeseControl(expander)) return "disabled";
        var target = !expander.IsExpanded;
        expander.IsExpanded = target;
        if (target)
        {
            UpdateLayout();
            expander.BringIntoView();
        }
        return expander.IsExpanded == target ? "applied" : "superseded";
    }

    private async Task<string> ReadViaClickAsync(Button button)
    {
        if (!LeseControl(button)) return "disabled";
        var retired = retiredReads;
        var click = new LeseClick();
        button.RaiseEvent(click);
        if (click.Completion is not { } task) return "disabled";
        await task;
        if (retired != retiredReads || lifetime.IsCancellationRequested || !IsVisible) return "superseded";
        if (task is Task<SavedComparison?> comparison)
        {
            if (comparison.Result == null) return "failed";
            if (!ReferenceEquals(displayed, comparison.Result.Timeline)) return "superseded";
        }
        if (task is Task<HarnessReport?> visit)
        {
            if (!ReferenceEquals(visit, reviewTask)) return "superseded";
            if (visit.Result == null) return "failed";
        }
        if (currentAnswer == null || displayed == null || checks == null) return "failed";
        if (button == compareVerify || button == review)
            return FullReceipt ? "applied" : "failed";
        if (button == compare) return "applied";
        // Continuing or handing back confirms individual rows, not a fresh whole visit.
        return reviewOwner == ReviewOwner.Ready && checks.Pending.Length == 0 ? "applied" : "failed";
    }
}
