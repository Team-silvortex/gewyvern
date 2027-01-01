using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;
using static TimelinePlannerProbe;

internal sealed partial class SavedEvidenceWindow
{
    private Task<HarnessReport?> ClickPlan(Button button)
    {
        if (!button.IsVisible || !button.IsEnabled || !planner.IsExpanded)
            throw new InvalidDataException("Expected planner action unavailable");
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return plannerTask ?? throw new InvalidDataException("Planner action did not start");
    }

    private async Task<TimelineCard> ProbeCardAsync(params string[] controls)
    {
        if (await ClickPlan(prepare.IsVisible ? prepare : fresh) != null || offered is not { } card
            || !card.Controls.SequenceEqual(controls) || prepared != null
            || !prompt.IsReadOnly || prompt.Text != DisplayPrompt(card)
            || approve.IsVisible || !cancelReview.IsVisible || !generate.IsVisible)
            throw new InvalidDataException("Discovery exposed a result or incorrect controls");
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (prompt.Bounds.Width <= 0 || prompt.Bounds.Width > harness.Bounds.Width
            || generate.Bounds.Width > harness.Bounds.Width || draft.Bounds.Width > harness.Bounds.Width
            || harness.Bounds.Width > form.Bounds.Width)
            throw new InvalidDataException("Planner card exceeds the narrow window");
        return card;
    }

    private async Task<(HarnessReport Report, string Target)> ProbePlannerAsync(params string[] controls)
    {
        var target = controls.Last();
        var view = displayed ?? throw new InvalidDataException("Timeline not displayed");
        var before = (summary.Text, ruleResult.Text);
        var provider = propose;
        var calls = 0;
        planner.IsExpanded = true;
        propose = (card, token) =>
        {
            calls++;
            return TimelinePlannerProbe.GenerateAsync(card, token);
        };
        try
        {
            var card = await ProbeCardAsync(controls);
            if (calls != 0 || await ClickPlan(generate) != null || calls != 1
                || offered != null || prepared is not { } plan || !ReferenceEquals(plan.View, view)
                || plan.Card != card || plan.Target != target || planResult.Text != target
                || preview.Text != Source(target) || !preview.IsReadOnly || !approve.IsVisible
                || !string.IsNullOrEmpty(draft.Text) || !string.IsNullOrEmpty(prompt.Text))
                throw new InvalidDataException("A proposal must stop at the exact preview");
            var report = await ClickPlan(approve);
            if (report is not { Status: "verified", Observations: 1, Effects: 2 }
                || planResult.Text != $"{target} · {Text("harness_verified")}" || !planResult.IsVisible
                || approve.IsVisible || prepared != null || cancelReview.IsVisible || calls != 1
                || await RunPlannerAsync(PlannerStep.Approve, (_, _) => throw new InvalidOperationException()) != null)
                throw new InvalidDataException("One approval must authorize one row visit only");
            if (target == "timeline.recorded")
            {
                await CheckTransportAsync(card);
                await ProbeCardAsync(target);
                prompt.Text = "changed";
                if (await ClickPlan(generate) != null || calls != 1 || offered != null || prepared != null
                    || planResult.Text != Text("planner_invalid"))
                    throw new InvalidDataException("Changed capability reached the provider");
                await CheckPlannerConsentAsync(card, target);
                await TimelineKeyWindow.ProbeAsync(this, locale);
                await CheckPlannerOwnershipAsync(view, target);
            }
            if (before != (summary.Text, ruleResult.Text))
                throw new InvalidDataException("Timeline planning changed the original assessment");
            CheckTimeline(view);
            return (report, plan.Target);
        }
        finally
        {
            propose = provider;
            planner.IsExpanded = false;
        }
    }

    private async Task CheckPlannerConsentAsync(TimelineCard previous, string target)
    {
        var source = Source(target);
        foreach (var wrong in new[] { Proposal(previous, source), "{}", "not JSON" })
        {
            var next = await ProbeCardAsync(target);
            draft.Text = wrong;
            if (next.RequestId == previous.RequestId || await ClickPlan(checkDraft) != null
                || planResult.Text != Text("planner_invalid") || approve.IsVisible || prepared != null)
                throw new InvalidDataException("An old or malformed draft was accepted");
        }
        foreach (var candidate in new[] { "", "fn main() = true", Source("timeline.clock") })
        {
            var card = await ProbeCardAsync(target);
            draft.Text = Proposal(card, candidate);
            await ClickPlan(checkDraft);
            if (prepared != null || approve.IsVisible || !string.IsNullOrEmpty(preview.Text)
                || planResult.Text != Text(candidate.Length == 0 ? "planner_abstained" : "planner_invalid"))
                throw new InvalidDataException("A declined or unavailable read was offered");
        }
        foreach (var changeSource in new[] { true, false })
        {
            var card = await ProbeCardAsync(target);
            draft.Text = Proposal(card, source);
            await ClickPlan(checkDraft);
            if (changeSource) preview.Text = "changed";
            else planResult.Text = "timeline.clock";
            var dispatches = 0;
            if (await RunPlannerAsync(PlannerStep.Approve, (_, _) =>
                {
                    dispatches++;
                    return Task.FromResult(ReadOnlyMemory<byte>.Empty);
                }) != null || dispatches != 0 || prepared != null || approve.IsVisible
                || planResult.Text != Text("harness_unverified"))
                throw new InvalidDataException("Changed preview reached the executor");
        }
        var offer = await ProbeCardAsync(target);
        draft.Text = Proposal(offer, source);
        if (await ClickPlan(checkDraft) != null || preview.Text != source
            || await ClickPlan(approve) is not { Status: "verified" })
            throw new InvalidDataException("Local alternative did not use the same visit");
        offer = await ProbeCardAsync(target);
        draft.Text = Proposal(offer, source);
        await ClickPlan(checkDraft);
        if (await RunPlannerAsync(PlannerStep.Approve, async (visit, token) =>
            {
                var bytes = await TimelinePlanner.ExecuteAsync(visit, token);
                var receipt = JsonSerializer.Deserialize(bytes.Span, TimelinePlanJson.Default.TimelineReceipt)!;
                return JsonSerializer.SerializeToUtf8Bytes(receipt with { Source = "different" },
                    TimelinePlanJson.Default.TimelineReceipt);
            }) != null || planResult.Text != Text("harness_unverified") || prepared != null)
            throw new InvalidDataException("Different source confirmed the read");
    }

    private async Task CheckPlannerOwnershipAsync(SavedTimeline view, string target)
    {
        var toDiscard = await ProbeCardAsync(target);
        draft.Text = Proposal(toDiscard, Source(target));
        await ClickPlan(checkDraft);
        planner.IsExpanded = false;
        CheckNoReview();
        planner.IsExpanded = true;
        await ProbeCardAsync(target);
        var hold = new TaskCompletionSource<string>(TaskCreationOptions.RunContinuationsAsynchronously);
        CancellationToken observed = default;
        propose = (_, token) => { observed = token; return hold.Task; };
        var valid = Proposal(offered!, Source(target));
        var pending = ClickPlan(generate);
        cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        try
        {
            if (!observed.IsCancellationRequested || pending.IsCompleted || review.IsEnabled
                || prepare.IsEnabled || fresh.IsEnabled
                || await RunPlannerAsync(PlannerStep.Prepare) != null || offered != null)
                throw new InvalidDataException("Cancellation released a busy provider");
        }
        finally { hold.SetResult(valid); }
        if (await pending != null || !review.IsEnabled || !(prepare.IsVisible ? prepare : fresh).IsEnabled)
            throw new InvalidDataException("Cancelled proposal accepted");
        CheckNoReview();
        // A valid answer arrived after cancellation. Discard the answer, not
        // the fact that the provider may already have received the request.
        ClickTakeOver();
        if (controlStatus.Text != Text("in_control") + "\n" + Text("takeover_model"))
            throw new InvalidDataException("Taking over after a cancelled proposal lost the billing warning");
        endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

        propose = (_, _) => throw new MissingPlannerKeyException();
        await ProbeCardAsync(target);
        if (await ClickPlan(generate) != null || planResult.Text != Text("planner_key"))
            throw new InvalidDataException("Missing key obscured the local option");
        ClickTakeOver();
        if (controlStatus.Text != Text("in_control"))
            throw new InvalidDataException("A missing key inherited the previous request warning");
        endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        propose = (_, _) => throw new HttpRequestException("private provider message");
        await ProbeCardAsync(target);
        if (await ClickPlan(generate) != null || planResult.Text != Text("planner_failed"))
            throw new InvalidDataException("Provider error must not be displayed verbatim");
        ClickTakeOver();
        if (controlStatus.Text != Text("in_control") + "\n" + Text("takeover_model"))
            throw new InvalidDataException("Taking over after a failed request lost the billing warning");
        endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

        var card = await ProbeCardAsync(target);
        draft.Text = Proposal(card, Source(target));
        await ClickPlan(checkDraft);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<ReadOnlyMemory<byte>>? read = null;
        pending = RunPlannerAsync(PlannerStep.Approve, async (visit, token) =>
        {
            var result = read = TimelinePlanner.ExecuteAsync(visit, token);
            await release.Task;
            return await result;
        });
        try
        {
            await (read ?? throw new InvalidDataException("Missing approved visit"));
            BindHarness(view with { });
            if (pending.IsCompleted || review.IsEnabled || prepare.IsEnabled || fresh.IsEnabled || planResult.IsVisible)
                throw new InvalidDataException("Same-value replacement kept a pending approval");
        }
        finally { release.SetResult(); }
        if (await pending != null) throw new InvalidDataException("Replacement confirmed a stale approval");
        CheckNoReview();
    }
}
