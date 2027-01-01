using System.Text.Json;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    // Keep both selections and their authenticated clients alive across an external
    // disconnect/restart. The optional review reads only the existing display.
    internal Task ProbePairAsync(string primary, string peer, string runtime)
    {
        if (primary == peer || !Console.IsInputRedirected || live.IsChecked != true)
            throw new InvalidDataException("Expected two distinct live fixtures and a test pipe");
        Select(left, primary);
        Select(right, peer);
        return ProbePairReadsAsync(runtime);

        void Select(Side side, string id)
        {
            side.Daemons.SelectedItem = side.Daemons.Items.OfType<HubCaptureGroup>()
                .Single(group => group.DaemonId == id);
            side.Choices.SelectedItem = side.Choices.Items.OfType<HubCaptureChoice>()
                .Single(choice => choice.Group.DaemonId == id && choice.RuntimeId == runtime);
        }
    }

    // Select once. On each read the files may have changed, but the window
    // and the two selectors must remain the same.
    internal Task ProbeSavedPairAsync(string first, string second)
    {
        if (!Console.IsInputRedirected || first == second)
            throw new InvalidDataException("Expected two saved fixtures and a test pipe");
        live.IsChecked = false;
        SelectFile(left, first);
        SelectFile(right, second);
        return ProbePairReadsAsync(null);
    }

    private async Task ProbePairReadsAsync(string? runtime)
    {
        using var input = Console.OpenStandardInput();
        await restartTask;
        Console.WriteLine("pair:ready");
        for (int i = 0; i < 16; ++i)
        {
            int trigger = await Task.Run(input.ReadByte).WaitAsync(TimeSpan.FromSeconds(60), lifetime.Token);
            if (trigger == -1 || trigger == 'q') return;
            if (runtime == null && reviewStore != null && trigger is 'Q' or 'C')
            {
                await ProbeReviewQuitAsync(trigger == 'C');
                Console.WriteLine(trigger == 'C' ? "pair:vetoed" : "pair:quit");
                return;
            }
            if (runtime == null && reviewStore != null && trigger is 'k' or 'm' or 'F' or 'D')
            {
                await ProbeInterruptedCheckpointAsync(trigger);
                throw new InvalidDataException("Expected the test driver to stop the writer");
            }
            if (trigger == 'y')
            {
                Console.WriteLine("pair:" + await ProbeReasonsAsync());
                continue;
            }
            if (reviewStore != null && trigger is 'i' or 's' or 'l' or 'f' or 'h' or 'n' or 'd' or 'e' or 'x' or 'j' or 'J')
            {
                Console.WriteLine("pair:" + await ProbeCheckpointAsync(trigger));
                continue;
            }
            if (trigger == 't')
            {
                await ProbeTakeoverAtReceiptAsync();
                Console.WriteLine("pair:taken");
                continue;
            }
            if (trigger == 'g' && inControl && runtime == null)
            {
                since.Text = "1797163200136";
                if (displayed != null || checks != null || !handBack.IsEnabled)
                    throw new InvalidDataException("Edit did not retire the current answer");
                Console.WriteLine("pair:edited");
                continue;
            }
            if (trigger is 'w' or 'c' or 'b')
            {
                if (trigger == 'b')
                {
                    await StartHandBack();
                    if (inControl || checks is not { Pending.Length: 0 })
                        throw new InvalidDataException("Hand-back did not finish the current checklist");
                }
                if (displayed is not { } current || checks == null)
                    throw new InvalidDataException("Expected an existing comparison");
                if (trigger == 'c') await StartContinuation();
                CheckTimeline(current);
                if (!ReferenceEquals(current, displayed) || !localWork.IsReadOnly
                    || localWork.Text != JsonSerializer.Serialize(checks.Work, TimelinePlanJson.Default.TimelineWork))
                    throw new InvalidDataException("Local checklist does not match the display");
                Console.WriteLine("pair:" + localWork.Text);
                continue;
            }
            if (trigger is not ('r' or 'v') && trigger != (runtime is null ? 'u' : 'p'))
                throw new InvalidDataException("Invalid pair probe trigger");
            var priorView = displayed;
            var last = renderedComparison == null ? null : ComparisonSummary(Observe(renderedComparison));
            var result = await (trigger is 'v' or 'u' ? StartCombined() : CompareAsync());
            if (trigger == 'u')
            {
                // The combined operation must fail without an evaluator. The
                // comparison is a separate, fresh observation, not a receipt.
                if (result != null || renderedComparison is not { } current || ReferenceEquals(priorView, displayed)
                    || !ReferenceEquals(current.Timeline, displayed) || FullReceipt
                    || LeseReadback().Current != DesktopLeseAnswer.From(current))
                    throw new InvalidDataException("Unavailable verification lost or falsely confirmed the new comparison");
                result = current;
            }
            if (result is null || !ReferenceEquals(result, renderedComparison) || summary.Text != Text(result.Assessment))
                throw new InvalidDataException("Comparison summary did not render");
            await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
                () => { }, Avalonia.Threading.DispatcherPriority.Background);
            if (last != null) CheckPrevious(last);
            if (trigger is 'r' or 'p') CheckNoReview();
            CheckTimeline(result.Timeline);
            if (result.Timeline.Reported != "unavailable") CheckTrackLayout();
            Check(left, result.Left);
            Check(right, result.Right);
            var report = JsonSerializer.SerializeToNode(result, SavedEvidenceJson.Default.SavedComparison)!.AsObject();
            if (trigger == 'v')
            {
                var visit = CheckVerified(await CompletedReview());
                report["lese_harness"] = JsonSerializer.SerializeToNode(visit, HarnessJson.Default.HarnessReport);
            }
            else if (trigger == 'u')
            {
                // Real button, no evaluator installed beside either local helper.
                // A failed review must not hide or replace the comparison.
                if (await CompletedReview() != null || reviewResult.Text != Text("rule_unavailable")
                    || !reviewResult.IsVisible || cancelReview.IsVisible || !review.IsEnabled
                    || Avalonia.Automation.AutomationProperties.GetName(reviewResult) != reviewResult.Text
                    || ruleResult.IsVisible || summary.Text != Text(result.Assessment) || !timeline.IsVisible)
                    throw new InvalidDataException("Unavailable evaluator changed the comparison");
                CheckTimeline(result.Timeline);
                Check(left, result.Left);
                Check(right, result.Right);
            }
            else if (trigger == 'p')
            {
                // Fixed loopback fixtures only. The pipe cannot submit code, choose a provider or request billing.
                var visit = result.Timeline.ClockBMinusAMs == null
                    ? await ProbePlannerAsync("timeline.gap_b")
                    : checks is { Kept: ["timeline.recorded"] }
                        ? await ProbePlannerAsync("timeline.clock")
                        : await ProbePlannerAsync("timeline.recorded", "timeline.clock");
                if (result.Timeline.ClockBMinusAMs != null && fresh.IsVisible)
                {
                    // A deliberate independent review still starts with the entire current surface.
                    planner.IsExpanded = true;
                    await ProbeCardAsync("timeline.recorded", "timeline.clock");
                    planner.IsExpanded = false;
                }
                report["planner_probe"] = JsonSerializer.SerializeToNode(visit.Report, HarnessJson.Default.HarnessReport);
                report["planner_probe"]!["target"] = visit.Target;
            }
            Console.WriteLine("pair:" + report.ToJsonString());
        }

        void Check(Side side, SavedSource value)
        {
            var rows = side.Result.Children.OfType<TextBlock>().Select(row => row.Text ?? "").ToArray();
            if (runtime is null)
            {
                if (value.Session != null || value.Binding != null || rows.FirstOrDefault() != Text(value.Status)
                    || side.Selector(false) != $"{value.Authority}/{value.Runtime}")
                    throw new InvalidDataException("Saved comparison changed sources");
                if (value.Capture is not { } saved)
                {
                    if (rows.Length != 1) throw new InvalidDataException("Old capture remained visible");
                    return;
                }
                var counters = rows.Single(row => row.StartsWith("matched ", StringComparison.Ordinal))
                    .Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
                if (rows.Count(row => row.StartsWith("run_id   ", StringComparison.Ordinal)) != 1
                    || !rows.Contains($"run_id   {saved.RunId}\nUDP   {saved.UdpPort}     {Text("scope")}   {saved.ScopeSha256[..12]}")
                    || rows.Contains(Text("unknown_span")) != (saved.Facts is not { FirstMs: not null, LastMs: not null })
                    || !counters.SequenceEqual(new[] {
                        "matched", $"{saved.Kernel.Matched}", "received", $"{saved.Received}",
                        "retained", $"{saved.Retained}", "ring_dropped", $"{saved.Kernel.RingDropped}",
                        "userspace_dropped", $"{saved.UserspaceDropped}", "decode_rejected", $"{saved.DecodeRejected}",
                        "unsupported", $"{saved.Kernel.Unsupported}", "malformed", $"{saved.Kernel.Malformed}",
                        "no_cookie", $"{saved.Kernel.NoCookie}", "final_accounted", $"{saved.FinalAccounted}",
                        "incomplete", $"{saved.Incomplete}",
                    }))
                    throw new InvalidDataException("Displayed counters differ from the saved run");
                return;
            }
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
        if (summary.Text != before || ruleResult.Text != rule)
            throw new InvalidDataException("Readback changed the rule or comparison");
        return CheckVerified(result);
    }

    private HarnessReport CheckVerified(HarnessReport? result)
    {
        if (result is not { Status: "verified", Observations: 1, Effects: 2 }
            || reviewResult.Text != Text("harness_verified") || !reviewResult.IsVisible
            || AutomationProperties.GetName(reviewResult) != reviewResult.Text
            || cancelReview.IsVisible || !review.IsEnabled)
            throw new InvalidDataException("Readback did not confirm just the current timeline");
        return result;
    }

    private async Task ProbeReviewOwnershipAsync(SavedComparison original)
    {
        var pending = StartReview();
        if (!cancelReview.IsVisible || review.IsEnabled
            || await ReviewTimelineAsync((_, _) => throw new InvalidOperationException()) != null)
            throw new InvalidDataException("A review needs one exclusive approval");
        cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (await pending != null || reviewResult.IsVisible || !review.IsEnabled)
            throw new InvalidDataException("Cancelled readback accepted");

        await ProbeLateReadAsync(original, restoreBeforeRelease: false);
        var previous = await ProbeLateReadAsync(original, restoreBeforeRelease: true);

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

    private async Task<ReadOnlyMemory<byte>> ProbeLateReadAsync(SavedComparison original, bool restoreBeforeRelease)
    {
        var path = right.Path ?? throw new InvalidDataException("Missing B fixture");
        var keep = (left.Path, left.Alias.Text, right.Alias.Text, rulePath);
        var clear = right.Offline.GetVisualDescendants().OfType<Button>().Single(button =>
            AutomationProperties.GetAutomationId(button) == "evidence-clear-B");
        // Hold delivery, not the evaluator. Confirm the old receipt before changing B.
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<ReadOnlyMemory<byte>>? read = null;
        HarnessRequest? visit = null;
        var pending = ReviewTimelineAsync(async (request, token) =>
        {
            visit = request;
            var response = read = TimelineHarness.RunAsync(request, token);
            await release.Task;
            return await response;
        });
        ReadOnlyMemory<byte> previous;
        SavedComparison expected;
        try
        {
            previous = await (read ?? throw new InvalidDataException("Missing readback"));
            TimelineHarness.Verify(visit ?? throw new InvalidDataException("Missing visit"),
                previous.Span, original.Timeline);
            if (!clear.IsEffectivelyEnabled || !clear.IsEffectivelyVisible)
                throw new InvalidDataException("Cannot change B during review");
            clear.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (right.Path != null || displayed != null || summary.Text != "" || timeline.IsVisible
                || reviewResult.IsVisible || ruleResult.IsVisible || harness.IsVisible)
                throw new InvalidDataException("Clearing B retained the previous comparison");
            var gap = await CompareAsync();
            if (gap is not { Assessment: "gaps", Right.Status: "missing", Timeline.RightGap: "no_capture" }
                || gap.Left != original.Left || ruleResult.Text != Text("rule_rejected"))
                throw new InvalidDataException("Removing B lost A or hid the gap");
            CheckTimeline(gap.Timeline);
            expected = restoreBeforeRelease ? await RestoreAsync() : gap;
            // Cancellation revokes commit, not ownership of the still-busy slot.
            compareVerify.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (pending.IsCompleted || review.IsEnabled || reviewResult.IsVisible
                || compareVerify.IsEnabled || combinedTask != null || busy
                || await ReviewTimelineAsync((_, _) => throw new InvalidOperationException()) != null)
                throw new InvalidDataException("An undrained visit yielded the control too soon");
        }
        finally
        {
            release.SetResult();
        }
        if (await pending != null || !review.IsEnabled || !compareVerify.IsEnabled
            || !ReferenceEquals(displayed, expected.Timeline)
            || keep != (left.Path, left.Alias.Text, right.Alias.Text, rulePath)
            || summary.Text != Text(expected.Assessment))
            throw new InvalidDataException("The old visit confirmed a replacement");
        CheckNoReview();
        CheckTimeline(expected.Timeline);
        await ProbeHarnessAsync();
        if (!restoreBeforeRelease) await RestoreAsync();
        return previous;

        async Task<SavedComparison> RestoreAsync()
        {
            SelectFile(right, path);
            var current = await CompareAsync();
            if (current != original || ReferenceEquals(current.Timeline, original.Timeline)
                || ruleResult.Text != Text("rule_passed"))
                throw new InvalidDataException("Reselecting B did not restore a fresh comparison");
            return current;
        }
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
