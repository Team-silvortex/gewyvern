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
        resume.Content = Text("resume");
        Identify(resume, "resume", Text("resume"));
        Identify(progress, "progress", "");
        resume.Click += async (_, _) =>
        {
            if (!resume.IsVisible || !resume.IsEnabled || resumeTask is { IsCompleted: false }) return;
            var task = resumeTask = ContinueAsync();
            try { await task; }
            finally { if (ReferenceEquals(resumeTask, task)) resumeTask = null; }
        };
        form.Children.Add(progress);
        form.Children.Add(resume);
        form.Children.Add(resumeNote);
        RefreshContinuation(!busy);
    }

    private void RefreshContinuation(bool idle)
    {
        var work = checks?.Work;
        localWork.Text = work == null ? "" : JsonSerializer.Serialize(work, TimelinePlanJson.Default.TimelineWork);
        var reselect = checks == null && priorChecks != null;
        var show = checks is { ShowProgress: true };
        var message = show ? ProgressText(work!) : "";
        progress.Text = message;
        progress.IsVisible = message.Length > 0;
        AutomationProperties.SetName(progress, message);
        resume.IsVisible = reselect || (show && work!.Pending.Length > 0);
        resume.IsEnabled = resume.IsVisible && idle && pendingReview == null
            && offered == null && prepared == null;
        resumeNote.Text = Text(reselect ? "resume_edit" : "resume_visible");
        resumeNote.IsVisible = resume.IsVisible;
        AutomationProperties.SetHelpText(resume, resumeNote.Text);
    }

    private string ProgressText(TimelineWork state)
    {
        string Row(string id) => Text(id switch
        {
            "timeline.recorded" => "time_recorded",
            "timeline.clock" => "time_offset",
            "timeline.gap_a" => "review_gap_a",
            "timeline.gap_b" => "review_gap_b",
            _ => throw new InvalidDataException("Unknown check target"),
        });
        var lines = new List<string>();
        void Line(string key, string[] values)
        {
            if (values.Length != 0) lines.Add($"{Text(key)}: {string.Join(", ", values)}");
        }

        Line("review_same", state.UnchangedSources);
        Line("review_kept", state.StillSupported.Select(Row).ToArray());
        Line("review_removed", state.NoLongerCheckable.Select(Row).ToArray());
        Line("review_done", state.CheckedNow.Select(Row).ToArray());
        Line("review_needed", state.Pending.Select(Row).ToArray());
        if (state.Pending.Length == 0)
            lines.Add(Text("review_complete"));
        else if (state.StillSupported.Length > 0 || state.CheckedNow.Length > 0)
            lines.Add(Text("review_scope"));
        return string.Join("\n", lines);
    }

    private void ForgetPriorChecks()
    {
        priorChecks = null;
        // Forgetting history can widen the remaining set. Never extend a running grant.
        if (checks is { Kept.Length: > 0 } && (resumeTask is { IsCompleted: false }
            || offered != null || prepared != null || plannerTask is { IsCompleted: false }))
            CancelReview();
        checks?.ForgetPrior();
        if (checks != null) SaveConfirmedProgress();
        else UpdateDraft();
        RefreshPlanner();
    }

    private async Task ContinueAsync()
    {
        if (busy || pendingReview != null || offered != null || prepared != null
            || lifetime.IsCancellationRequested) return;
        if (displayed == null)
        {
            var checkpoint = priorChecks;
            if (checkpoint == null || await CompareAsync() is not { } next
                || !ReferenceEquals(checkpoint, priorChecks) || !ReferenceEquals(next.Timeline, displayed))
                return;
        }
        if (displayed is not { } view || checks is not { } state
            || state.Pending is not { Length: > 0 } remaining || pendingReview != null) return;

        using var attempt = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingReview = attempt;
        reviewTask = null;
        review.IsEnabled = false;
        cancelReview.IsVisible = true;
        ClearPlanner();
        SetReviewResult(DesktopHubCatalogs.Resolve(locale, "lese.busy"));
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
                RefreshContinuation(false);
            }
            // These are individual checks, not a fresh whole-timeline receipt.
            SetReviewResult("");
        }
        catch (Exception error) when (error is InvalidDataException or JsonException)
        {
            if (Current()) SetReviewResult(Text("resume_unverified"));
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            if (Current()) SetReviewResult(Text("rule_unavailable"));
        }
        finally
        {
            pendingReview = null;
            cancelReview.IsVisible = false;
            review.IsEnabled = displayed != null;
            RefreshPlanner();
        }
    }
}
