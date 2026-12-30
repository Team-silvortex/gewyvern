using System.Globalization;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;
using static TimelinePlannerProbe;

internal sealed partial class SavedEvidenceWindow
{
    private async Task ProbePlannerTakeoverAsync()
    {
        const string spans = "timeline.recorded", gapA = "timeline.gap_a", gapB = "timeline.gap_b";
        if (live.IsChecked == true || verifyRecords.IsChecked != true || rulePath == null || attached)
            throw new InvalidDataException("Expected offline bound fixtures without a saved review");

        var cutoff = since.Text;
        var expanded = planner.IsExpanded;
        var provider = propose;
        var executor = visitRow;
        var calls = 0;
        var ids = new HashSet<string>();
        var visits = new List<TimelineExecution>();
        var hold = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        TimelineCard? blocked = null;
        CancellationToken modelToken = default;
        propose = (request, token) =>
        {
            // An unexpected request must fail the count assertion, not deadlock hand-back.
            if (++calls != 1 || request != blocked) return Task.FromResult(Proposal(request, ""));
            modelToken = token;
            return hold.Task;
        };
        visitRow = (request, token) =>
        {
            visits.Add(request);
            return executor(request, token);
        };
        try
        {
            // The preceding probe may already have confirmed every row.
            InvalidateComparison(inputChanged: false);
            ClearPrevious();
            var original = await CompareAsync();
            if (original is not { LeseCheck.Status: "passed", Left.Capture.Facts.LastMs: { } a,
                    Right.Capture.Facts.LastMs: { } b } || a >= b || checks?.Pending is not [spans])
                throw new InvalidDataException("Expected two ordered saved spans and a pending interval");

            // No edit: takeover itself must retire an otherwise valid preview.
            await PreviewAsync(spans);
            TakeControl();
            await ReturnAsync(original.Timeline, 0, [], [spans]);

            var oneGap = (a + 1).ToString(CultureInfo.InvariantCulture);
            var bothGaps = (b + 1).ToString(CultureInfo.InvariantCulture);
            since.Text = oneGap;
            if (await CompareAsync() is not { Timeline: { } first } || checks is not { } interrupted)
                throw new InvalidDataException("Missing comparison before generation");
            ExpectChecks([spans], [], [gapA], ["A", "B"], []);
            blocked = await CardAsync(gapA);
            var late = Proposal(blocked, Source(gapA));
            var generation = ClickPlan(generate);
            HarnessReport? generated;
            try
            {
                TakeControl(generation, generating: true);
                if (calls != 1 || !modelToken.IsCancellationRequested)
                    throw new InvalidDataException("Takeover did not cancel the in-memory request");
                since.Text = bothGaps;
                handBack.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (!inControl || handBack.IsEnabled || handBackTask is { IsCompleted: false }
                    || busy || displayed != null || checks != null || generation.IsCompleted)
                    throw new InvalidDataException("Hand-back started before the provider drained");
            }
            finally
            {
                // Deliver a valid proposal despite cancellation, not a cancelled task.
                hold.SetResult(late);
                generated = await generation;
            }
            if (generated != null || since.Text != bothGaps || displayed != null || interrupted.Pending is not [gapA])
                throw new InvalidDataException("The late proposal changed the edit or credited a row");
            await ReturnAsync(first, 1, [spans], [gapA, gapB]);
            if (displayed is not { LeftGap: "before_cutoff", RightGap: "before_cutoff" }
                || summary.Text != Text("gaps") || ruleResult.Text != Text("rule_rejected"))
                throw new InvalidDataException("Hand-back did not reassess both sources at the edited cutoff");

            // Restore the exact old scope. The old proposal still belongs to a different card.
            since.Text = oneGap;
            if (await CompareAsync() is not { Timeline: { } restored } || checks is not { } approving)
                throw new InvalidDataException("Missing comparison before approval");
            ExpectChecks([spans], [], [gapA], ["A", "B"], [gapB]);
            await CardAsync(gapA);
            draft.Text = late;
            if (await ClickPlan(checkDraft) != null || prepared != null || approve.IsVisible
                || planResult.Text != Text("planner_invalid"))
                throw new InvalidDataException("A retired draft was replayed on a new card");

            await PreviewAsync(gapA);
            // Approve consumes the preview synchronously, then yields before committing on the UI thread.
            var approval = ClickPlan(approve);
            HarnessReport? approved;
            try { TakeControl(approval); }
            finally { approved = await approval; }
            if (approved != null || approving.Pending is not [gapA])
                throw new InvalidDataException("A retired approval confirmed the interrupted row");
            await ReturnAsync(restored, 1, [spans], [gapA]);
        }
        finally
        {
            propose = provider;
            visitRow = executor;
            planner.IsExpanded = expanded;
            since.Text = cutoff;
        }
        if (await CompareAsync() is not { LeseCheck.Status: "passed" } || inControl || !review.IsEnabled)
            throw new InvalidDataException("Planner takeover left the window unavailable");
        Console.WriteLine("Saved planner takeover: late_discarded=true preview_discarded=true " +
            "approval_retired=true replay_rejected=true remaining_only=true provider=memory calls=1");

        async Task<TimelineCard> CardAsync(string target)
        {
            planner.IsExpanded = true;
            var card = await ProbeCardAsync(target);
            if (!ids.Add(card.RequestId)) throw new InvalidDataException("Planner reused a request");
            return card;
        }

        async Task PreviewAsync(string target)
        {
            var card = await CardAsync(target);
            draft.Text = Proposal(card, Source(target));
            if (await ClickPlan(checkDraft) != null || prepared is not { } plan || plan.Card != card
                || plan.Target != target || !approve.IsVisible || !approve.IsEnabled || preview.Text != Source(target))
                throw new InvalidDataException("Expected a proposal awaiting approval");
        }

        void TakeControl(Task<HarnessReport?>? pending = null, bool generating = false)
        {
            var token = pendingReview?.Token ?? default;
            if (pending != null && (pending.IsCompleted || !token.CanBeCanceled || token.IsCancellationRequested))
                throw new InvalidDataException("Expected an active planner request before takeover");
            ClickTakeOver();
            if (!inControl || !controlStatus.IsEffectivelyVisible || !since.IsEffectivelyEnabled || since.IsReadOnly
                || (controlStatus.Text?.Contains(Text("takeover_model")) == true) != generating
                || offered != null || prepared != null || approve.IsVisible || generate.IsVisible
                || !string.IsNullOrEmpty(preview.Text) || !string.IsNullOrEmpty(draft.Text))
                throw new InvalidDataException("Takeover retained a proposal or misreported the active work");
            if (pending != null && (!token.IsCancellationRequested
                || !pending.IsCompleted && (handBack.IsEnabled || pendingReview == null)))
                throw new InvalidDataException("Takeover did not cancel and drain the occupied review slot");
            approve.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }

        async Task ReturnAsync(SavedTimeline before, int expectedCalls, string[] kept, string[] remaining)
        {
            await Dispatcher.Yield(DispatcherPriority.Background);
            CheckNoReview();
            if (!inControl || calls != expectedCalls || visits.Count != 0)
                throw new InvalidDataException("Work resumed without an explicit hand-back");

            // Observe even a read that finishes before the click handler yields.
            var reads = 0;
            void ObserveRead(object? sender, AvaloniaPropertyChangedEventArgs change)
            {
                if (change.Property == TextBlock.TextProperty && pendingComparison != null
                    && summary.Text == Text("busy")) reads++;
            }
            summary.PropertyChanged += ObserveRead;
            try { await StartHandBack(); }
            finally { summary.PropertyChanged -= ObserveRead; }
            CheckNoReview();
            if (reads != 1 || inControl || busy || calls != expectedCalls || displayed is not { } current
                || ReferenceEquals(before, current) || !visits.Select(v => v.Target).SequenceEqual(remaining)
                || visits.Any(v => !ids.Add(v.RequestId) || !ids.Add(v.VisitId)
                    || v.Value != TimelineHarness.Value(current)))
                throw new InvalidDataException("Hand-back did not use fresh local visits for only the remainder");
            CheckTimeline(current);
            ExpectChecks(kept, remaining, [], ["A", "B"], []);
            visits.Clear();
        }
    }
}
