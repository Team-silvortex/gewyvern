using System.Globalization;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    private Task StartContinuation()
    {
        if (!resume.IsEffectivelyEnabled || !resume.IsEffectivelyVisible
            || !resumeNote.IsVisible || resumeTask is { IsCompleted: false }
            || resumeNote.Text != Text(displayed == null ? "resume_edit" : "resume_visible")
            || AutomationProperties.GetHelpText(resume) != resumeNote.Text)
            throw new InvalidDataException($"Cannot continue checks: enabled={resume.IsEffectivelyEnabled} " +
                $"visible={resume.IsEffectivelyVisible} note={resumeNote.IsVisible} task={resumeTask?.Status} " +
                $"view={displayed != null} slot={pendingReview != null} prior={priorChecks != null} " +
                $"waiting={checks?.Pending.Length} selection={changed.IsVisible}");
        resume.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return resumeTask ?? throw new InvalidDataException("Continue did not dispatch");
    }

    private void ExpectChecks(string[] kept, string[] done, string[] pending, string[] same, string[] removed)
    {
        if (checks == null || !checks.Kept.SequenceEqual(kept) || !checks.Done.SequenceEqual(done)
            || !checks.Pending.SequenceEqual(pending) || !checks.Unchanged.SequenceEqual(same)
            || !checks.Removed.SequenceEqual(removed) || !progress.IsVisible
            || progress.Text != ProgressText(checks.Work) || AutomationProperties.GetName(progress) != progress.Text
            || !localWork.IsReadOnly || localWork.Text != System.Text.Json.JsonSerializer.Serialize(
                new TimelineWork(1, same, kept, done, pending, removed), TimelinePlanJson.Default.TimelineWork)
            || progress.Text!.Contains("timeline.") || progress.Text.Contains("request_id")
            || progress.Text.Contains(Text("harness_verified"))
            || progress.Text.Contains(Text("review_kept")) != (kept.Length > 0)
            || progress.Text.Contains(Text("review_needed")) != (pending.Length > 0)
            || progress.Text.Contains(Text("review_done")) != (done.Length > 0))
            throw new InvalidDataException($"Wrong row progress: {progress.Text}");
    }

    private async Task ProbeContinuationAsync(string export, string rule)
    {
        const string spans = "timeline.recorded", gapA = "timeline.gap_a", gapB = "timeline.gap_b";
        var cutoff = since.Text;
        var provider = propose;
        var executor = visitRow;
        var calls = 0;
        var visits = new List<string>();
        var ids = new HashSet<string>();
        propose = (card, token) =>
        {
            if (++calls != 1 || !card.Controls.SequenceEqual([gapA]))
                throw new InvalidOperationException("An extra row reached the planner");
            return TimelinePlannerProbe.GenerateAsync(card, token);
        };
        async Task<ReadOnlyMemory<byte>> Visit(TimelineExecution request, CancellationToken token)
        {
            if (!ids.Add(request.VisitId) || !ids.Add(request.RequestId))
                throw new InvalidOperationException("Row continuation reused an ID");
            visits.Add(request.Target);
            return await executor(request, token);
        }
        visitRow = Visit;
        try
        {
            var before = await StartCombined() ?? throw new InvalidDataException("Initial comparison failed");
            CheckVerified(await CompletedReview());
            if (before.Left.Capture?.Facts?.LastMs is not { } a || before.Right.Capture?.Facts?.LastMs is not { } b
                || a >= b || before.LeseCheck?.Status != "passed")
                throw new InvalidDataException("Expected ordered bound example spans");

            since.Text = (a + 1).ToString(CultureInfo.InvariantCulture);
            if (displayed != null || progress.IsVisible || !resume.IsEnabled || reviewResult.IsVisible
                || !string.IsNullOrEmpty(localWork.Text))
                throw new InvalidDataException("Edit claimed a result before reading");
            var next = await CompareAsync();
            if (next is not { Assessment: "gaps", LeseCheck.Status: "rejected", Timeline.LeftGap: "before_cutoff",
                    Timeline.RightGap: null, Timeline.Aligned: "unavailable" }
                || next.Timeline.OverlapMs != before.Timeline.OverlapMs || reviewResult.IsVisible)
                throw new InvalidDataException("Changing the cutoff did not recompute eligibility");
            ExpectChecks([spans], [], [gapA], ["A", "B"], []);

            // Still visible does not mean still offered. Even valid syntax must not widen the card.
            planner.IsExpanded = true;
            var reduced = await ProbeCardAsync(gapA);
            draft.Text = TimelinePlannerProbe.Proposal(reduced, TimelinePlannerProbe.Source(spans));
            if (await ClickPlan(checkDraft) != null || prepared != null || planResult.Text != Text("planner_invalid"))
                throw new InvalidDataException("An out-of-scope row reached preview");
            await ProbeCardAsync(gapA);
            if (await ClickPlan(generate) != null || prepared?.Target != gapA || calls != 1
                || await ClickPlan(approve) is not { Observations: 1, Effects: 2, Status: "verified" })
                throw new InvalidDataException("The remaining row did not finish");
            ExpectChecks([spans], [gapA], [], ["A", "B"], []);
            if (resume.IsVisible || prepare.IsVisible || !fresh.IsVisible || offered != null
                || await RunPlannerAsync(PlannerStep.Prepare) != null || offered != null)
                throw new InvalidDataException("Empty remainder silently widened the scope");
            planner.IsExpanded = false;

            SelectRule(null);
            await StartContinuation();
            ExpectChecks([spans, gapA], [], [], ["A", "B"], []);
            if (ruleResult.IsVisible || reviewResult.IsVisible || visits.Count != 0)
                throw new InvalidDataException("Removing a rule reused a receipt or repeated the timeline");
            SelectRule(rule);
            since.Text = a.ToString(CultureInfo.InvariantCulture);
            await StartContinuation();
            ExpectChecks([spans], [], [], ["A", "B"], [gapA]);
            if (ruleResult.Text != Text("rule_passed") || reviewResult.IsVisible || visits.Count != 0)
                throw new InvalidDataException("Rule did not run independently");
            since.Text = (a + 1).ToString(CultureInfo.InvariantCulture);
            await StartContinuation();
            ExpectChecks([spans], [gapA], [], ["A", "B"], []);
            if (!visits.SequenceEqual([gapA]) || ruleResult.Text != Text("rule_rejected"))
                throw new InvalidDataException("Continue did not isolate the new gap");

            SelectFile(right, export);
            await StartContinuation();
            ExpectChecks([gapA], [spans], [], ["A"], []);
            if (!visits.SequenceEqual([gapA, spans]))
                throw new InvalidDataException("Re-selecting B retained a two-source conclusion");

            since.Text = (b + 1).ToString(CultureInfo.InvariantCulture);
            await ProbePartialContinuationAsync(Visit);
            if (!visits.SequenceEqual([gapA, spans, gapA, gapB, gapB]) || calls != 1)
                throw new InvalidDataException("Resume retried the completed row or asked a model");
            ExpectChecks([spans], [gapA, gapB], [], ["A", "B"], []);
            if (reviewResult.IsVisible || summary.Text != Text("gaps") || ruleResult.Text != Text("rule_rejected"))
                throw new InvalidDataException("Row checks promoted the comparison or created a full receipt");
            clearPrevious.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            ExpectChecks([], [gapA, gapB], [spans], [], []);
            await StartContinuation();
            ExpectChecks([], [spans, gapA, gapB], [], [], []);
            if (visits.Count != 6 || visits[^1] != spans || calls != 1)
                throw new InvalidDataException("History dismissal lost current progress");
            CheckVerified(await StartReview());
            await ProbeContinuationOwnershipAsync(export, a, Visit);
            if (calls != 1) throw new InvalidDataException("A replacement requested a model");
            Console.WriteLine("Saved continuation: cutoff_kept=recorded pending=gap_a scoped=true retired=true " +
                "reselect=true partial=true rejected_receipt=true remaining_only=true rule_independent=true " +
                "whole_separate=true provider=memory");
        }
        finally
        {
            propose = provider;
            visitRow = executor;
            planner.IsExpanded = false;
            since.Text = cutoff;
        }
    }

    private async Task ProbePartialContinuationAsync(
        Func<TimelineExecution, CancellationToken, Task<ReadOnlyMemory<byte>>> execute)
    {
        var second = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        ReadOnlyMemory<byte> stale = default;
        visitRow = async (request, token) =>
        {
            var reply = await execute(request, token);
            if (request.Target == "timeline.gap_b")
            {
                stale = reply;
                second.SetResult();
                await release.Task;
            }
            return reply;
        };
        var pending = StartContinuation();
        try
        {
            if (await Task.WhenAny(pending, second.Task) != second.Task)
                throw new InvalidDataException("Second row not dispatched");
            ExpectChecks(["timeline.recorded"], ["timeline.gap_a"], ["timeline.gap_b"], ["A", "B"], []);
            cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            resume.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (pendingReview is not { IsCancellationRequested: true } || pending.IsCompleted
                || pending != resumeTask || resume.IsEnabled || review.IsEnabled || prepare.IsEnabled)
                throw new InvalidDataException("Cancelled visit yielded its slot too early");
        }
        finally
        {
            release.SetResult();
        }
        await pending;
        ExpectChecks(["timeline.recorded"], ["timeline.gap_a"], ["timeline.gap_b"], ["A", "B"], []);
        if (reviewResult.IsVisible || !resume.IsEnabled)
            throw new InvalidDataException("Late reply affected a new attempt");
        visitRow = (_, _) => Task.FromResult(stale);
        await StartContinuation();
        if (reviewResult.Text != Text("resume_unverified") || !resume.IsEnabled)
            throw new InvalidDataException("Old receipt accepted for the same row");
        ExpectChecks(["timeline.recorded"], ["timeline.gap_a"], ["timeline.gap_b"], ["A", "B"], []);
        visitRow = execute;
        await StartContinuation();
    }

    private async Task ProbeContinuationOwnershipAsync(string export, long lastA,
        Func<TimelineExecution, CancellationToken, Task<ReadOnlyMemory<byte>>> execute)
    {
        const string spans = "timeline.recorded", gap = "timeline.gap_a";
        since.Text = (lastA + 1).ToString(CultureInfo.InvariantCulture);
        await CompareAsync();
        ExpectChecks([spans], [], [gap], ["A", "B"], ["timeline.gap_b"]);
        planner.IsExpanded = true;
        await ProbeCardAsync(gap);
        ForgetHistory();
        if (offered != null || prepared != null || prompt.IsVisible || !prepare.IsEnabled)
            throw new InvalidDataException("A scoped offer survived a change of scope");
        planner.IsExpanded = false;
        ExpectChecks([], [], [spans, gap], [], []);
        CheckVerified(await StartReview());

        // Hold a genuine receipt. The replacement looks exactly like the old comparison.
        SelectFile(right, export);
        await CompareAsync();
        ExpectChecks([gap], [], [spans], ["A"], []);
        await HoldReceipt(async () =>
        {
            var old = displayed;
            SelectFile(right, export);
            if (await CompareAsync() is not { } replacement || replacement.Timeline != old
                || ReferenceEquals(replacement.Timeline, old) || pendingReview is not { IsCancellationRequested: true }
                || resume.IsEnabled)
                throw new InvalidDataException("The replacement inherited a running visit");
        });
        ExpectChecks([gap], [], [spans], ["A"], []);
        if (!resume.IsEnabled || reviewResult.IsVisible)
            throw new InvalidDataException("A replaced visit changed the new result");

        // Without inherited checks, clearing history has no effect on the active grant.
        since.Text = lastA.ToString(CultureInfo.InvariantCulture);
        await CompareAsync();
        await CompareAsync();
        ExpectChecks([], [], [spans], ["A", "B"], []);
        await HoldReceipt(() =>
        {
            ForgetHistory();
            if (pendingReview is not { IsCancellationRequested: false } || !cancelReview.IsVisible
                || resume.IsEnabled || !resume.IsVisible)
                throw new InvalidDataException("Clearing history interrupted an independent check");
            ExpectChecks([], [], [spans], [], []);
            return Task.CompletedTask;
        });
        ExpectChecks([], [spans], [], [], []);
        if (reviewResult.IsVisible || resume.IsVisible)
            throw new InvalidDataException("Independent receipt did not finish normally");
        Console.WriteLine("Saved continuation ownership: cleared_offer=true replaced_visit_retired=true " +
            "independent_visit_preserved=true");

        void ForgetHistory()
        {
            if (!previous.IsVisible) throw new InvalidDataException("No observation to clear");
            previous.IsExpanded = true;
            clearPrevious.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            CheckPreviousCleared();
        }

        async Task HoldReceipt(Func<Task> edit)
        {
            var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            visitRow = async (request, token) =>
            {
                if (request.Target != spans) throw new InvalidDataException("Unexpected target");
                var receipt = await execute(request, token);
                arrived.SetResult();
                await release.Task;
                return receipt;
            };
            var task = StartContinuation();
            try
            {
                if (await Task.WhenAny(task, arrived.Task) != arrived.Task)
                    throw new InvalidDataException("Expected a readback");
                await edit();
            }
            finally
            {
                release.SetResult();
                await task;
                visitRow = execute;
            }
        }
    }
}
