using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    private Task<SavedComparison?> StartCombined()
    {
        if (!compareVerify.IsEffectivelyEnabled || !compareVerify.IsEffectivelyVisible
            || compareVerify.Bounds.Width <= 0 || compareVerify.Bounds.Width > form.Bounds.Width
            || AutomationProperties.GetName(compareVerify) != Text("compare_verify")
            || AutomationProperties.GetHelpText(compareVerify) != Text("compare_verify_note"))
            throw new InvalidDataException("Combined action is missing or outside the form");
        compareVerify.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return combinedTask ?? throw new InvalidDataException("Combined action was not dispatched");
    }

    private Task<HarnessReport?> CompletedReview() =>
        reviewTask is { IsCompleted: true } task ? task
            : throw new InvalidDataException("Combined action did not finish its own review");

    private void CheckPrevious(string expected)
    {
        if (!previous.IsVisible || previous.IsExpanded || previousText.Text != expected
            || AutomationProperties.GetName(previousText) != $"{Text("previous")}: {expected}"
            || expected.Contains(Text("rule_passed")) || expected.Contains(Text("harness_verified"))
            || expected.Contains(Text("rule_rejected")) || expected.Contains("fn main(")
            || expected.Contains("timeline.") || expected.Contains("request_id")
            || expected.Split(Text("time_recorded")).Length != 2
            || expected.Split(Text("time_estimate")).Length != 2
            || expected.Split(Text("time_boundary")).Length != 2)
            throw new InvalidDataException("History changed, retained approval or lost its label");
    }

    private void CheckPreviousCleared()
    {
        if (previous.IsVisible || previous.IsExpanded || !string.IsNullOrEmpty(previousText.Text)
            || !string.IsNullOrEmpty(AutomationProperties.GetName(previousText)))
            throw new InvalidDataException("History survived dismissal");
    }

    internal async Task ProbeCloseDuringReadAsync()
    {
        var closing = StartCombined();
        if (pendingComparison == null || !previous.IsVisible)
            throw new InvalidDataException("Expected a pending read and a previous observation");
        Close();
        if (await closing != null || !lifetime.IsCancellationRequested || busy || pendingComparison != null
            || renderedComparison != null || displayed != null || summary.Text != "" || timeline.IsVisible)
            throw new InvalidDataException("A completed read outlived the window");
        CheckPreviousCleared();
        CheckNoReview();
    }

    private async Task ProbeHandoffAsync(SavedComparison original, string second)
    {
        CheckPreviousCleared();
        await ProbeComparisonLayoutsAsync(original);
        var before = ComparisonSummary(Observe(renderedComparison
            ?? throw new InvalidDataException("Missing completed observation")));
        var keep = (left.Path, left.Alias.Text, right.Alias.Text, rulePath);
        var cutoff = since.Text;
        int calls = 0;
        var provider = propose;
        propose = (_, _) => throw new InvalidOperationException($"Unexpected proposal {++calls}");
        try
        {
            planner.IsExpanded = true;
            var card = await ProbeCardAsync("timeline.recorded");
            var source = TimelinePlannerProbe.Source("timeline.recorded");
            draft.Text = TimelinePlannerProbe.Proposal(card, source);
            if (await ClickPlan(checkDraft) != null || prepared == null || preview.Text != source)
                throw new InvalidDataException("Expected a pending local preview");
            // Cancel through the real combined action, with no edit or follow-up review.
            var pending = StartCombined();
            compareVerify.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (!ReferenceEquals(combinedTask, pending) || !cancelComparison.IsEffectivelyVisible
                || !cancelComparison.IsEffectivelyEnabled || compare.IsEnabled || compareVerify.IsEnabled)
                throw new InvalidDataException("Combined click reentered the read");
            cancelComparison.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (await pending != null || summary.Text != Text("cancelled") || right.Path != second
                || cancelComparison.IsVisible || !compareVerify.IsEnabled || changed.IsVisible)
                throw new InvalidDataException("Cancelled comparison changed the selection or restarted");
            CheckNoReview();
            planner.IsExpanded = false;
            CheckPrevious(before);
            if (before.Contains(card.RequestId) || before.Split(Text("counts")).Length != 3)
                throw new InvalidDataException("History included the visit or lost a side");
            await RetireRead(fail: false);
            if (!before.Contains(Text(original.Assessment)) || !before.Contains(Text("time_recorded"))
                || !before.Contains(Text("counts")) || !before.Contains(Text("time_boundary"))
                || before.Contains(Path.GetFileName(second)) || before.Contains(Path.GetFileName(rulePath!))
                || before.Contains(left.Alias.Text!) || before.Contains(right.Alias.Text!))
                throw new InvalidDataException("History lacks context or disclosed an input");
            previous.IsExpanded = true;
            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
            if (!previousText.IsEffectivelyVisible || previousText.Bounds.Width <= 0
                || previousText.Bounds.Width > form.Bounds.Width || clearPrevious.Bounds.Width <= 0)
                throw new InvalidDataException("Narrow window lost the previous observation");
            previous.IsExpanded = false;

            await RetireRead(fail: true);

            SelectFile(right, null);
            previous.IsExpanded = true;
            await AwaitReviewActivationAsync();
            var missing = await StartCombined();
            CheckInBody(reviewResult, "Combined check");
            if (previous.IsExpanded)
                throw new InvalidDataException("An expanded history still precedes the fresh result");
            if (missing is not { Assessment: "gaps", Right.Status: "missing" }
                || missing.Left != original.Left || ruleResult.Text != Text("rule_rejected")
                || summary.Text != Text("gaps") || changed.IsVisible)
                throw new InvalidDataException("Verified read erased a gap or a rule rejection");
            CheckVerified(await CompletedReview());
            ExpectChecks([], ["timeline.gap_b"], [], ["A"], ["timeline.recorded"]);
            if (missing.Timeline.Reported != "unavailable"
                || !progress.Text!.Contains(Text("review_removed") + ": " + Text("time_recorded")))
                throw new InvalidDataException("An unavailable interval must be distinguished from a hidden label");
            CheckPrevious(before);
            SelectFile(right, second);
            var gap = previousText.Text ?? "";
            if (!gap.Contains(Text("gaps")) || !gap.Contains(Text("time_no_capture"))
                || gap.Contains(Text(original.Assessment)) || gap.Split(Text("counts")).Length != 2)
                throw new InvalidDataException("Did not retain just the latest gap");
            CheckNoReview();
            var restored = await StartCombined();
            if (restored != original || ReferenceEquals(restored.Timeline, original.Timeline)
                || !ReferenceEquals(restored.Timeline, displayed) || changed.IsVisible || calls != 0
                || keep != (left.Path, left.Alias.Text, right.Alias.Text, rulePath)
                || ruleResult.Text != Text("rule_passed"))
                throw new InvalidDataException("Fresh comparison reused or changed unrelated input");
            CheckPrevious(gap);
            CheckVerified(await CompletedReview());
            previous.IsExpanded = true;
            clearPrevious.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            CheckPreviousCleared();
            CheckTimeline(restored.Timeline);
            CheckVerified(await CompletedReview());
            await ProbePickerChangeAsync(restored, second);
            await ProbeSupersededCombinedAsync(restored);
            if (!FullReceipt || await CompareAsync((_, _) => throw new TimeoutException()) != null
                || summary.Text != Text("timed_out") || timeline.IsVisible || results.IsVisible
                || LeseReadback() is not { Current: null, FullReceipt: false, HasPrevious: true, Busy: false })
                throw new InvalidDataException("A timed-out comparison retained a receipt or looked like an input error");
            if (await CompareAsync() != restored || FullReceipt)
                throw new InvalidDataException("A fresh comparison inherited a receipt after a timeout");
            Console.WriteLine("Saved comparison timeout: stale_receipt=false history_only=true fresh_read=true");
            if (calls != 0) throw new InvalidDataException("Handoff requested a proposal");
        }
        finally
        {
            propose = provider;
        }

        async Task RetireRead(bool fail)
        {
            // Hold delivery after the real helper answered. Do not honor cancellation
            // in this last hop: the window must reject both a late success and a fault.
            Task<SavedComparison>? response = null;
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var pending = CompareAsync(async (args, token) =>
            {
                var read = response = SavedEvidenceClient.CompareAsync(args, token);
                await release.Task;
                if (fail) throw new InvalidDataException("Late comparison failure");
                return await read;
            });
            try
            {
                if (response == null || await response != original)
                    throw new InvalidDataException("Did not hold a completed read");
                if (fail)
                {
                    since.Text = "1";
                    since.Text = cutoff;
                }
                else
                {
                    var clear = right.Offline.GetVisualDescendants().OfType<Button>().Single(button =>
                        AutomationProperties.GetAutomationId(button) == "evidence-clear-B");
                    if (!clear.IsEffectivelyEnabled || !clear.IsEffectivelyVisible)
                        throw new InvalidDataException("Cannot edit B during a read");
                    clear.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    if (right.Path != null || pendingComparison is not { IsCancellationRequested: true })
                        throw new InvalidDataException("Clearing B did not retire the read");
                }
                if (pendingComparison is not { IsCancellationRequested: true } || !busy || pending.IsCompleted
                    || cancelComparison.IsVisible || compare.IsEnabled || compareVerify.IsEnabled
                    || pickers.Any(button => button.IsEnabled) || await CompareAsync() != null)
                    throw new InvalidDataException("Retired read released the slot early");
            }
            finally
            {
                release.SetResult();
            }
            if (await pending != null) throw new InvalidDataException("Accepted a retired read");
            if (!fail) SelectFile(right, second);
            if (summary.Text != "" || timeline.IsVisible || displayed != null || !changed.IsVisible
                || ruleResult.IsVisible || right.Path != second || busy || !compareVerify.IsEffectivelyEnabled
                || !compare.IsEnabled || pickers.Any(button => !button.IsEnabled))
                throw new InvalidDataException("The retired selection returned");
            CheckPrevious(before);
            CheckNoReview();
        }
    }

    private async Task ProbePickerChangeAsync(SavedComparison original, string second)
    {
        // Stand in for a delayed native dialog, not for selection or cancellation handling.
        void PickB(string path) => SelectFile(right, path);
        await PickAsync(() => Task.FromResult<string?>(null), PickB);
        if (!ReferenceEquals(displayed, original.Timeline) || right.Path != second)
            throw new InvalidDataException("Dismissing the picker changed the selection");
        CheckVerified(await CompletedReview());
        foreach (bool fault in new[] { false, true })
        {
            var choice = new TaskCompletionSource<string?>(TaskCreationOptions.RunContinuationsAsynchronously);
            var pending = PickAsync(() => choice.Task, PickB);
            SelectFile(right, null);
            if (!busy || compare.IsEnabled || compareVerify.IsEnabled
                || LeseReadback() is not { Busy: true, Draining: true })
                throw new InvalidDataException("An outstanding picker released its slot early");
            if (fault) choice.SetException(new IOException("Superseded picker"));
            else choice.SetResult(second);
            await pending;
            if (right.Path != null || !changed.IsVisible || summary.Text != "" || busy || displayed != null
                || LeseReadback() is not { Busy: false, Draining: false })
                throw new InvalidDataException("A superseded picker overwrote the later choice");
            CheckNoReview();
            await PickAsync(() => Task.FromResult<string?>(second), PickB);
            if (right.Path != second) throw new InvalidDataException("Picker did not recover");
        }
        if (await CompareAsync() != original) throw new InvalidDataException("Lost inputs after picker change");
    }

    private async Task ProbeSupersededCombinedAsync(SavedComparison original)
    {
        var completed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var execute = visitTimeline;
        var visits = 0;
        visitTimeline = async (request, token) =>
        {
            ++visits;
            var response = await execute(request, token);
            TimelineHarness.Verify(request, response.Span, original.Timeline);
            completed.SetResult();
            await release.Task;
            return response;
        };
        Task<SavedComparison?> combined;
        SavedComparison current;
        try
        {
            combined = StartCombined();
            if (await Task.WhenAny(completed.Task, combined) != completed.Task
                || !compare.IsEffectivelyEnabled || compareVerify.IsEnabled || !cancelReview.IsVisible)
                throw new InvalidDataException("Expected the combined action to be reviewing");
            var old = displayed;
            current = await CompareAsync() ?? throw new InvalidDataException("Cannot replace the comparison");
            compareVerify.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (current != original || ReferenceEquals(old, current.Timeline)
                || pendingReview is not { IsCancellationRequested: true } || reviewTask != null
                || combined != combinedTask || combined.IsCompleted || review.IsEnabled
                || compareVerify.IsEnabled || reviewResult.IsVisible)
                throw new InvalidDataException("A retired combined visit yielded its slot early");
            UpdateLayout();
            reviewBody.ScrollToEnd();
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (!DesktopReadingNavigation.OutsideViewport(reviewBody, summary))
                throw new InvalidDataException("Expected the reader to be below the summary");
        }
        finally
        {
            visitTimeline = execute;
            release.SetResult();
        }
        if (await combined != null || visits != 1 || !compareVerify.IsEnabled || !review.IsEnabled
            || !ReferenceEquals(displayed, current.Timeline) || ruleResult.Text != Text("rule_passed"))
            throw new InvalidDataException("An earlier readback changed the new comparison");
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (!DesktopReadingNavigation.OutsideViewport(reviewBody, summary))
            throw new InvalidDataException("A superseded visit scrolled the new comparison");
        CheckNoReview();
        CheckTimeline(current.Timeline);
        // A current reply can still be valid after the user has moved to
        // another part of the form. Verify the result without following it.
        visitTimeline = async (request, token) =>
        {
            var response = await execute(request, token);
            UpdateLayout();
            compare.Focus(NavigationMethod.Tab);
            DesktopReadingWindowProbe.Press(this, Key.F6);
            DesktopReadingWindowProbe.VerifyFocus(takeOver);
            reviewBody.ScrollToHome();
            UpdateLayout();
            return response;
        };
        try
        {
            if (await StartCombined() != original)
                throw new InvalidDataException("Could not continue after the previous visit drained");
        }
        finally { visitTimeline = execute; }
        await Dispatcher.Yield(DispatcherPriority.Background);
        CheckVerified(await CompletedReview());
        if (reviewBody.Offset.Y != 0 || !takeOver.IsFocused || !reviewResult.IsVisible)
            throw new InvalidDataException("A valid readback interrupted the operator's reading");
        Console.WriteLine("Saved review reading: superseded_silent=true verified_offscreen=true pane_retained=true");
    }

    private async Task ProbeMissingRecordAsync()
    {
        // Do not report a failed reader as if it returned an unbound comparison.
        var stage = "not_started";
        var result = await CompareAsync(async (args, token) =>
        {
            try
            {
                var read = await SavedEvidenceClient.CompareAsync(args, token);
                stage = "received";
                return read;
            }
            catch (Exception error)
            {
                stage = error is System.ComponentModel.Win32Exception os
                    ? $"os_{os.NativeErrorCode}" : error.GetType().Name;
                throw;
            }
        });
        if (result == null)
            throw new InvalidDataException($"Missing-record comparison did not finish: {stage}, feedback={summaryKey}");
        if (result is not { Assessment: "gaps", Right.Binding.Status: "missing_record" }
            || LeseReadback() is not { Current.BindingB: "missing_record", FullReceipt: false })
            throw new InvalidDataException("Missing record silently downgraded comparison");
        if (summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || right.Result.Children.OfType<TextBlock>().Single().Text != Text("missing_record"))
            throw new InvalidDataException("Missing-record result diverged from the visible comparison");
    }

    private async Task ProbeComparisonLayoutsAsync(SavedComparison example)
    {
        var samples = 0;
        foreach (var language in DesktopLocalization.OfficialLocales.Where(entry => entry.BuiltIn))
        {
            // Render a copy of the observation for layout only. No extra read or approval.
            var empty = new TimelineReviewStore(Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString("N")));
            var sample = new SavedEvidenceWindow(DesktopLocalization.ForVerification(language.Locale), [], empty)
            {
                Width = MinWidth, Height = MinHeight, ShowActivated = false, ShowInTaskbar = false,
            };
            try
            {
                sample.Show(this);
                await sample.restartTask;
                await sample.ProbeProtocolLayoutAsync(language.Locale);
                await sample.ProbeInputsAsync(language.Locale);
                sample.restart.IsExpanded = true;
                sample.ShowTimeline(example);
                var baseline = new TimelineChecks(example, sample.left.Selection, sample.right.Selection, null);
                baseline.ConfirmTimeline(); // Layout fixture, not a verifier receipt.
                sample.BindHarness(example.Timeline, baseline);
                sample.renderedComparison = example;
                sample.InvalidateComparison();
                sample.SetSummary("cancelled");
                sample.cancelComparison.IsVisible = true;
                sample.previous.IsExpanded = true;
                await Dispatcher.Yield(DispatcherPriority.Background);
                sample.UpdateLayout();
                var scale = DesktopReadingWindowProbe.TextScaler(sample.form);
                foreach (var percent in DesktopReadabilityProbe.TextScales)
                {
                    scale(percent);
                    sample.CheckComparisonLayout($"{language.Locale} {percent}%", sample.previousText,
                        "open", "compare_verify", "compare_verify_note", "changed", "cancelled",
                        "previous", "previous_note", "previous_clear", "resume", "resume_edit",
                        "restart_title", "restart_save_note", "restart_save");
                    samples++;
                }
                scale(100);
                sample.previous.IsExpanded = false;
                sample.changed.IsVisible = false;
                sample.SetSummary("gaps");
                var capture = example.Left.Capture ?? throw new InvalidDataException("Missing layout capture");
                var view = example with
                {
                    SinceMs = capture.Facts!.LastMs + 1,
                    Left = example.Left with { Capture = capture with { BeforeCutoff = true } },
                    Timeline = example.Timeline with { LeftGap = "before_cutoff", Aligned = "unavailable" },
                };
                sample.ShowTimeline(view);
                var active = new TimelineChecks(view, sample.left.Selection, sample.right.Selection, baseline.Anchor());
                sample.BindHarness(view.Timeline, active);
                if (sample.why.IsExpanded || !sample.why.IsVisible || !sample.cutoffExplanation.IsVisible
                    || sample.cutoffExplanation.Text != DesktopHubCatalogs.Format(sample.locale, "evidence.why_cutoff", "A", 1))
                    throw new InvalidDataException("Incorrect default explanation");
                sample.why.IsExpanded = true;
                sample.savedVersion = new("layout-only");
                sample.RestartMessage("restart_available");
                sample.planner.IsExpanded = true;
                await Dispatcher.Yield(DispatcherPriority.Background);
                sample.UpdateLayout();
                scale = DesktopReadingWindowProbe.TextScaler(sample.form);
                foreach (var percent in DesktopReadabilityProbe.TextScales)
                {
                    scale(percent);
                    sample.CheckComparisonLayout($"{language.Locale} pending {percent}%", sample.progress,
                        "resume", "resume_visible", "review_work", "planner_prepare",
                        "restart_available", "restart_load", "restart_forget");
                    sample.CheckComparisonLayout($"{language.Locale} reasons {percent}%", sample.whyText, "why_title");
                    sample.CheckComparisonLayout($"{language.Locale} cutoff {percent}%", sample.cutoffExplanation);
                }
                var originalReasons = sample.whyText.Text;
                active.Confirm("timeline.gap_a");
                sample.RestartMessage("restart_incomplete");
                sample.RefreshPlanner();
                if (!sample.why.IsExpanded || sample.whyText.Text != originalReasons)
                    throw new InvalidDataException("A receipt replaced the explanation under the reader");
                await Dispatcher.Yield(DispatcherPriority.Background);
                foreach (var percent in DesktopReadabilityProbe.TextScales)
                {
                    scale(percent);
                    sample.CheckComparisonLayout($"{language.Locale} checked {percent}%", sample.progress,
                        "planner_fresh", "restart_incomplete");
                }
                foreach (var key in new[] { "restart_changed", "restart_session", "restart_loaded", "restart_draft" })
                {
                    sample.RestartMessage(key);
                    foreach (var percent in DesktopReadabilityProbe.TextScales)
                    {
                        scale(percent);
                        sample.CheckComparisonLayout($"{language.Locale} {key} {percent}%", sample.restartNote, key);
                    }
                }
                await sample.ProbeTakeoverLayoutAsync(language.Locale);
            }
            finally
            {
                sample.Close();
            }
        }
        Console.WriteLine($"Saved handoff layout: samples={samples} width={MinWidth}");
        Console.WriteLine($"Protocol layout: per_mode={samples} width={MinWidth} dns=true smtp=true saved=true");
        Console.WriteLine($"Saved review inputs: samples={samples} width={MinWidth} labels=true errors=true");
        Console.WriteLine($"Saved review reasons: samples={samples} width={MinWidth} cutoff=true expanded=true retained=true");
        Console.WriteLine($"Saved restart layout: empty={samples} available={samples} incomplete={samples} width={MinWidth} messages=7");
        Console.WriteLine($"Saved continuation layout: edit={samples} pending={samples} checked={samples} width={MinWidth}");
        Console.WriteLine($"Saved takeover layout: ready={samples} manual={samples} width={MinWidth}");
        Console.WriteLine($"Saved automation pause: samples={samples} width={MinWidth} ownership_labels=true");
    }

    private void CheckComparisonLayout(string sample, TextBlock detail, params string[] keys)
    {
        var labels = form.GetVisualDescendants().OfType<TextBlock>()
            .Where(label => label.IsEffectivelyVisible && !string.IsNullOrEmpty(label.Text)).ToArray();
        foreach (var key in keys)
        {
            var expected = key == "restart_loaded"
                ? DesktopHubCatalogs.Format(locale, "evidence.restart_loaded", Text("resume")) : Text(key);
            var label = labels.LastOrDefault(row => row.Text == expected)
                ?? throw new InvalidDataException($"{sample}: missing {key}");
            Check(label);
        }
        Check(detail);

        void Check(TextBlock label)
        {
            if (label.TranslatePoint(default, form) is not { } origin || origin.X < -1
                || origin.X + label.Bounds.Width > form.Bounds.Width + 1)
                throw new InvalidDataException($"{sample}: comparison outside viewport");
            DesktopReadabilityProbe.CheckText(label, sample);
        }
    }
}
