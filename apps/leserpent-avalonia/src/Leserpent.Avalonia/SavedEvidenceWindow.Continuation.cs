using System.Text.Json;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    private readonly Button resume = new() { HorizontalAlignment = HorizontalAlignment.Left };
    private readonly TextBlock resumeNote = Label("", LeserpentTheme.Muted);
    private readonly TextBlock progress = Label("", LeserpentTheme.Body);
    private TimelineAnchor? priorChecks;
    private TimelineChecks? checks;
    private Task? resumeTask;
    private Func<TimelineExecution, CancellationToken, Task<ReadOnlyMemory<byte>>> visitRow =
        TimelinePlanner.ExecuteAsync;

    private void AddContinuation()
    {
        BindLabels(() =>
        {
            resume.Content = Text("resume");
            Identify(resume, "resume", Text("resume"));
            Identify(why, "why", Text("why_title"));
        });
        Identify(progress, "progress", "");
        Identify(cutoffExplanation, "cutoff-explanation", "");
        Identify(whyText, "why-detail", "");
        why.Header = LocalLabel(() => Text("why_title"), LeserpentTheme.Primary);
        why.Content = whyText;
        resume.Click += async (_, e) =>
        {
            if (!resume.IsVisible || !resume.IsEnabled || resumeTask is { IsCompleted: false }) return;
            var task = resumeTask = OnClick(e, ContinueAsync());
            try { await task; }
            finally { if (ReferenceEquals(resumeTask, task)) resumeTask = null; }
        };
        form.Children.Add(cutoffExplanation);
        form.Children.Add(progress);
        form.Children.Add(why);
        form.Children.Add(resume);
        form.Children.Add(resumeNote);
        RefreshContinuation();
    }

    private void RefreshContinuation()
    {
        LeseRevision++;
        var work = checks?.Work;
        localWork.Text = work == null ? "" : JsonSerializer.Serialize(work, TimelinePlanJson.Default.TimelineWork);
        var reselect = checks == null && priorChecks != null;
        var show = checks != null && (inControl || checks.ShowProgress);
        var message = show ? ProgressText(work!) : "";
        progress.Text = message;
        progress.IsVisible = message.Length > 0;
        AutomationProperties.SetName(progress, message);
        resume.IsVisible = reviewOwner == ReviewOwner.Ready && (reselect || (show && work!.Pending.Length > 0));
        resume.IsEnabled = resume.IsVisible && CanReview && offered == null && prepared == null;
        resumeNote.Text = Text(reselect ? "resume_edit" : "resume_visible");
        resumeNote.IsVisible = resume.IsVisible;
        AutomationProperties.SetHelpText(resume, resumeNote.Text);
    }

    private string RowTitle(string id) => Text(id switch
    {
        "timeline.recorded" => "time_recorded",
        "timeline.clock" => "time_offset",
        "timeline.gap_a" => "review_gap_a",
        "timeline.gap_b" => "review_gap_b",
        _ => throw new InvalidDataException("Unknown check target"),
    });

    private string ProgressText(TimelineWork state)
    {
        var lines = new List<string>();
        void Line(string key, string[] values)
        {
            if (values.Length != 0) lines.Add($"{Text(key)}: {string.Join(", ", values)}");
        }

        Line("review_same", state.UnchangedSources);
        Line("review_kept", state.StillSupported.Select(RowTitle).ToArray());
        Line("review_removed", state.NoLongerCheckable.Select(RowTitle).ToArray());
        Line("review_done", state.CheckedNow.Select(RowTitle).ToArray());
        Line("review_needed", state.Pending.Select(RowTitle).ToArray());
        if (state.Pending.Length == 0)
            lines.Add(Text("review_complete"));
        else if (state.StillSupported.Length > 0 || state.CheckedNow.Length > 0)
            lines.Add(Text("review_scope"));
        return string.Join("\n", lines);
    }

    private void ForgetPriorChecks()
    {
        // A reread for a continuation is tied to this anchor. An independent
        // row already in flight is not: CancelReview below retires it only if
        // removing inherited checks actually withdraws its scope.
        if (pendingComparison != null && (reviewOwner == ReviewOwner.Returning
            || resumeTask is { IsCompleted: false })) RetireLeseRead();
        else LeseChanged();
        priorChecks = null;
        // Forgetting history can widen the remaining set. Never extend a running grant.
        if (checks is { Kept.Length: > 0 } && (reviewOwner == ReviewOwner.Returning
            || resumeTask is { IsCompleted: false }
            || offered != null || prepared != null || plannerTask is { IsCompleted: false }))
            CancelReview();
        checks?.ForgetPrior();
        ShowExplanation();
        if (checks != null) SaveConfirmedProgress();
        else UpdateDraft();
        RefreshPlanner();
    }

    private async Task ContinueAsync()
    {
        if (!CanReview || offered != null || prepared != null) return;
        var request = new object();
        var epoch = reviewEpoch;
        if (displayed == null)
        {
            var checkpoint = priorChecks;
            if (checkpoint == null) return;
            var next = await CompareAsync(reveal: request);
            if (epoch != reviewEpoch || !ReferenceEquals(checkpoint, priorChecks)) return;
            if (next == null)
            {
                RevealReviewFeedback(request, complete: false);
                return;
            }
            if (!ReferenceEquals(next.Timeline, displayed)) return;
        }
        else revealRequest = request;
        if (checks is not { } current) return;
        await CheckRemainingAsync();
        if (epoch != reviewEpoch || !ReferenceEquals(current, checks)) return;
        var complete = current.Pending.Length == 0;
        if (complete || reviewResult.IsVisible) RevealReviewFeedback(request, complete);
    }

    private async Task CheckRemainingAsync()
    {
        if (busy || inControl || lifetime.IsCancellationRequested || !form.IsEnabled) return;
        if (displayed is not { } view || checks is not { } state
            || state.Pending is not { Length: > 0 } remaining || pendingReview != null) return;

        using var attempt = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingReview = attempt;
        reviewTask = null;
        cancelReview.IsVisible = true;
        ClearPlanner();
        SetReviewResult("lese.busy");
        bool Current() => !attempt.IsCancellationRequested && ReferenceEquals(view, displayed)
            && ReferenceEquals(state, checks);
        try
        {
            // This click covers only the pending rows of this one comparison.
            // Commit one receipt at a time. Stop on the first unknown result.
            foreach (var row in remaining)
            {
                // Give queued edits a chance to withdraw the grant before each dispatch,
                // including when a missing evaluator would fail synchronously.
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (!Current()) return;
                CheckTimeline(view);
                var plan = await TimelinePlanner.LocalReadAsync(view, row, attempt.Token);
                if (!Current()) return;
                CheckTimeline(view);
                var request = TimelinePlanner.Approve(plan, view, [row]);
                var bytes = await visitRow(request, attempt.Token);
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (!Current()) return;
                CheckTimeline(view);
                TimelinePlanner.Verify(plan, request, bytes.Span, view);
                state.Confirm(row);
                SaveConfirmedProgress();
                RefreshContinuation();
            }
            // These are individual checks, not a fresh whole-timeline receipt.
            SetReviewResult("");
        }
        catch (Exception error) when (error is InvalidDataException or JsonException)
        {
            if (Current()) SetReviewResult("resume_unverified");
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            if (Current()) SetReviewResult("rule_unavailable");
        }
        finally
        {
            pendingReview = null;
            cancelReview.IsVisible = false;
            RefreshPlanner();
        }
    }
}
