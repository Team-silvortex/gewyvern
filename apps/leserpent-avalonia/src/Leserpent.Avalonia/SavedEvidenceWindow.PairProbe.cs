using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Interactivity;

internal sealed partial class SavedEvidenceWindow
{
    // Keep both selections and their authenticated clients alive across an external
    // disconnect/restart. The optional review reads only the existing display.
    internal async Task ProbePairAsync(string primary, string peer, string runtime)
    {
        if (primary == peer || !Console.IsInputRedirected || live.IsChecked != true)
            throw new InvalidDataException("Expected two distinct live fixtures and a test pipe");
        Select(left, primary);
        Select(right, peer);
        using var input = Console.OpenStandardInput();
        Console.WriteLine("pair:ready");
        for (int i = 0; i < 16; ++i)
        {
            int trigger = await Task.Run(input.ReadByte).WaitAsync(TimeSpan.FromSeconds(60), lifetime.Token);
            if (trigger == -1 || trigger == 'q') return;
            if (trigger is not ('r' or 'v' or 'p')) throw new InvalidDataException("Invalid pair probe trigger");
            var result = await CompareAsync();
            if (result is null || summary.Text != Text(result.Assessment))
                throw new InvalidDataException("Comparison summary did not render");
            await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
                () => { }, Avalonia.Threading.DispatcherPriority.Background);
            CheckNoReview();
            CheckTimeline(result.Timeline);
            if (result.Timeline.Reported != "unavailable") CheckTrackLayout();
            Check(left, result.Left);
            Check(right, result.Right);
            var report = JsonSerializer.SerializeToNode(result, SavedEvidenceJson.Default.SavedComparison)!.AsObject();
            if (trigger == 'v')
            {
                var visit = await ProbeHarnessAsync();
                report["lese_harness"] = JsonSerializer.SerializeToNode(visit, HarnessJson.Default.HarnessReport);
            }
            else if (trigger == 'p')
            {
                // Fixed loopback fixtures only. The pipe cannot submit code, choose a provider or request billing.
                var visit = result.Timeline.ClockBMinusAMs != null
                    ? await ProbePlannerAsync("timeline.recorded", "timeline.clock")
                    : await ProbePlannerAsync("timeline.gap_b");
                report["planner_probe"] = JsonSerializer.SerializeToNode(visit.Report, HarnessJson.Default.HarnessReport);
                report["planner_probe"]!["target"] = visit.Target;
            }
            Console.WriteLine("pair:" + report.ToJsonString());
        }

        void Select(Side side, string id)
        {
            side.Daemons.SelectedItem = side.Daemons.Items.OfType<HubCaptureGroup>()
                .Single(group => group.DaemonId == id);
            side.Choices.SelectedItem = side.Choices.Items.OfType<HubCaptureChoice>()
                .Single(choice => choice.Group.DaemonId == id && choice.RuntimeId == runtime);
        }

        void Check(Side side, SavedSource value)
        {
            var rows = side.Result.Children.OfType<TextBlock>().Select(row => row.Text ?? "").ToArray();
            if (value.Session != "observed")
            {
                if (value.Session is null || rows.Length != 1
                    || rows[0] != Text(value.Session == "busy" ? "live_busy" : value.Session))
                    throw new InvalidDataException("Unavailable source retained stale observations");
                return;
            }
            if (value.Capture is not { } capture || value.Binding is not { Generation: { } generation } binding
                || rows.FirstOrDefault() != $"{value.Authority} / {runtime}@{binding.ExpectedRevision}"
                || !rows.Contains(Text(value.Status))
                || !rows.Any(row => row.EndsWith(generation, StringComparison.Ordinal))
                || !rows.Any(row => row.StartsWith($"run_id   {capture.RunId}\nUDP   {capture.UdpPort} ", StringComparison.Ordinal))
                || !rows.Any(row => row.Contains($"retained   {capture.Retained}\n", StringComparison.Ordinal)))
                throw new InvalidDataException("Displayed source is not the selected live publication");
        }
    }

    private void CheckNoReview()
    {
        if (reviewTask != null || pendingReview != null || cancelReview.IsVisible
            || plannerTask != null || offered != null || prepared != null || planResult.IsVisible
            || !string.IsNullOrEmpty(prompt.Text) || !string.IsNullOrEmpty(preview.Text)
            || !string.IsNullOrEmpty(draft.Text) || !string.IsNullOrEmpty(planResult.Text)
            || !string.IsNullOrEmpty(Avalonia.Automation.AutomationProperties.GetName(planResult))
            || reviewResult.IsVisible || !string.IsNullOrEmpty(reviewResult.Text)
            || !string.IsNullOrEmpty(Avalonia.Automation.AutomationProperties.GetName(reviewResult)))
            throw new InvalidDataException("A new comparison retained a previous visit");
    }

    private Task<HarnessReport?> StartReview()
    {
        if (!review.IsEnabled || !harness.IsVisible || review.Bounds.Width <= 0
            || review.Bounds.Width > harness.Bounds.Width || harness.Bounds.Width > form.Bounds.Width)
            throw new InvalidDataException("Timeline card unavailable or outside the panel");
        review.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return reviewTask ?? throw new InvalidDataException("Timeline action was not dispatched");
    }

    private async Task<HarnessReport> ProbeHarnessAsync()
    {
        var before = summary.Text;
        var rule = ruleResult.Text;
        var result = await StartReview();
        if (result is not { Status: "verified", Observations: 1, Effects: 2 }
            || reviewResult.Text != Text("harness_verified") || !reviewResult.IsVisible
            || cancelReview.IsVisible || !review.IsEnabled || summary.Text != before || ruleResult.Text != rule)
            throw new InvalidDataException("Readback did not confirm just the current timeline");
        return result;
    }

    private async Task ProbeReviewOwnershipAsync(SavedTimeline original)
    {
        var pending = StartReview();
        if (!cancelReview.IsVisible || review.IsEnabled
            || await ReviewTimelineAsync((_, _) => throw new InvalidOperationException()) != null)
            throw new InvalidDataException("A review needs one exclusive approval");
        cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (await pending != null || reviewResult.IsVisible || !review.IsEnabled)
            throw new InvalidDataException("Cancelled readback accepted");

        // Hold a real, successful receipt past a same-value replacement.
        // Cancellation revokes commit, not ownership of the still-busy slot.
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<ReadOnlyMemory<byte>>? read = null;
        pending = ReviewTimelineAsync(async (request, token) =>
        {
            var result = read = TimelineHarness.RunAsync(request, token);
            await release.Task;
            return await result;
        });
        ReadOnlyMemory<byte> previous;
        try
        {
            previous = await (read ?? throw new InvalidDataException("Missing readback"));
            BindHarness(original with { });
            if (pending.IsCompleted || review.IsEnabled || reviewResult.IsVisible
                || await ReviewTimelineAsync((_, _) => throw new InvalidOperationException()) != null)
                throw new InvalidDataException("An undrained visit yielded the control too soon");
        }
        finally
        {
            release.SetResult();
        }
        if (await pending != null || !review.IsEnabled)
            throw new InvalidDataException("The old visit confirmed a replacement");
        CheckNoReview();

        var row = timeline.Children.OfType<TextBlock>().First();
        var before = row.Text;
        pending = StartReview();
        row.Text = "";
        if (await pending != null || reviewResult.Text != Text("harness_unverified"))
            throw new InvalidDataException("Changed control accepted");
        row.Text = before;
        if (await ReviewTimelineAsync((_, _) => Task.FromResult(previous)) != null
            || reviewResult.Text != Text("harness_unverified"))
            throw new InvalidDataException("A previous receipt confirmed a new visit");
        if (await ReviewTimelineAsync((_, _) => throw new FileNotFoundException()) != null
            || reviewResult.Text != Text("rule_unavailable") || summary.Text != Text("overlapping_facts")
            || !timeline.IsVisible)
            throw new InvalidDataException("A missing evaluator hid the original comparison");
        await ProbeHarnessAsync();
    }

    private void CheckTrackLayout()
    {
        var tracks = timeline.Children.OfType<Grid>().Single();
        var axes = tracks.Children.OfType<Grid>().ToArray();
        if (tracks.Bounds.Width > form.Bounds.Width || axes.Length != 2
            || axes[0].Bounds.Width <= 4 || axes[0].Bounds.X != axes[1].Bounds.X
            || axes[0].Bounds.Width != axes[1].Bounds.Width
            || axes[0].Bounds.Bottom > axes[1].Bounds.Top)
            throw new InvalidDataException("Timeline tracks must share one scale without overlapping");

        foreach (var axis in axes)
        {
            var ticks = axis.Children.OfType<Border>().Skip(1).ToArray();
            if (ticks.Length != 2 || ticks[0].Bounds.Width <= 0 || ticks[1].Bounds.Width <= 0
                || ticks[0].Bounds.X < 0 || ticks[0].Bounds.Right > ticks[1].Bounds.Left
                || ticks[1].Bounds.Right > axis.Bounds.Width + 1)
                throw new InvalidDataException("Timeline marker outside the recorded axis");
        }
    }
}
