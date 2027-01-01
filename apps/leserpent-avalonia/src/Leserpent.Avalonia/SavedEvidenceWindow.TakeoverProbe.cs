using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    private void ClickTakeOver()
    {
        if (!takeOver.IsEffectivelyEnabled || !takeOver.IsEffectivelyVisible
            || AutomationProperties.GetName(takeOver) != Text("take_over"))
            throw new InvalidDataException("Takeover unavailable");
        takeOver.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!inControl || !controlStatus.IsEffectivelyVisible || takeOver.IsVisible
            || !handBack.IsEffectivelyVisible || controlStatus.Text != AutomationProperties.GetName(controlStatus)
            || !since.IsEffectivelyEnabled || resume.IsEnabled || review.IsEnabled || compareVerify.IsEnabled
            || prepare.IsEnabled || generate.IsEnabled || approve.IsEnabled || fresh.IsEnabled)
            throw new InvalidDataException("Old review controls survived takeover");
    }

    private Task StartHandBack()
    {
        if (!handBack.IsEffectivelyEnabled || !handBack.IsEffectivelyVisible || !inControl
            || AutomationProperties.GetName(handBack) != Text("hand_back")
            || AutomationProperties.GetHelpText(handBack) != Text("hand_back_note"))
            throw new InvalidDataException("Hand-back unavailable");
        handBack.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return handBackTask ?? throw new InvalidDataException("Hand-back did not start");
    }

    private async Task ProbeTakeoverLayoutAsync(string language)
    {
        var scale = DesktopReadingWindowProbe.TextScaler(controlBar);
        foreach (var percent in DesktopReadabilityProbe.TextScales)
        {
            scale(percent);
            CheckButton(takeOver, percent);
            DesktopReadabilityProbe.CheckText(switchHint, language);
        }
        scale(100);
        ClickTakeOver();
        // The two owners use the same docking area but not the same promise.
        lesePause = true;
        RefreshTakeover();
        await Dispatcher.Yield(DispatcherPriority.Background);
        foreach (var percent in DesktopReadabilityProbe.TextScales)
        {
            scale(percent);
            if (controlStatus.Text != Text("script_pause")
                || AutomationProperties.GetName(controlStatus) != controlStatus.Text
                || controlNotes.Extent.Width > controlNotes.Viewport.Width + 1)
                throw new InvalidDataException($"Unclear automation pause: {language} {percent}%");
            DesktopReadabilityProbe.CheckText(controlStatus, language);
            CheckButton(handBack, percent);
            CheckButton(endTakeover, percent);
        }
        scale(100);
        ReleaseLesePause();
        if (controlStatus.Text != Text("in_control"))
            throw new InvalidDataException("Manual control still describes a script pause");
        RestartMessage("restart_loaded");
        if (!restartNote.Text!.Contains(Text("hand_back")) || restartNote.Text != AutomationProperties.GetName(restartNote))
            throw new InvalidDataException("Restored selection points to a hidden action");
        modelMayHaveRun = true; // Longest status, layout only.
        RefreshTakeover();
        await Dispatcher.Yield(DispatcherPriority.Background);
        var viewport = controlBar.GetVisualDescendants().OfType<ScrollViewer>().Single();
        scale = DesktopReadingWindowProbe.TextScaler(controlBar);
        foreach (var percent in DesktopReadabilityProbe.TextScales)
        {
            scale(percent);
            CheckButton(handBack, percent);
            CheckButton(endTakeover, percent);
            DesktopReadabilityProbe.CheckText(controlStatus, language);
            DesktopReadabilityProbe.CheckText(handBackNote, language);
            if (handBack.Bounds.Intersects(endTakeover.Bounds) || viewport.Viewport.Height <= 0
                || viewport.Extent.Width > viewport.Viewport.Width + 1 || controlBar.Bounds.Y < 100)
                throw new InvalidDataException($"Unusable takeover panel: {language} {percent}%");
            if (viewport.ScrollBarMaximum.Y > 0 && !viewport.IsTabStop)
                throw new InvalidDataException($"Keyboard cannot reach the hand-back note: {language} {percent}%");
            viewport.ScrollToEnd();
            UpdateLayout();
            if (viewport.Offset.Y + viewport.Viewport.Height < viewport.Extent.Height - 1)
                throw new InvalidDataException($"Unreachable hand-back note: {language} {percent}%");
        }

        void CheckButton(Button button, int percent)
        {
            var caption = (TextBlock)button.Content!;
            if (!button.IsEffectivelyVisible || !button.IsEffectivelyEnabled
                || caption.TranslatePoint(default, this) is not { } point || point.X < 0 || point.Y < 0
                || point.X + caption.Bounds.Width > ClientSize.Width + 1
                || point.Y + caption.Bounds.Height > ClientSize.Height + 1)
                throw new InvalidDataException($"Unreachable {caption.Text} at {language} {percent}%");
            DesktopReadabilityProbe.CheckText(caption, $"{language} {percent}%");
        }
    }

    private async Task ProbeTakeoverAtReceiptAsync()
    {
        var whole = visitTimeline;
        var row = visitRow;
        var before = localWork.Text;
        var view = displayed;
        var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        async Task<ReadOnlyMemory<byte>> Hold(Task<ReadOnlyMemory<byte>> read)
        {
            var receipt = await read;
            arrived.SetResult();
            await release.Task;
            return receipt;
        }
        visitRow = (request, token) => Hold(row(request, token));
        visitTimeline = (request, token) => Hold(whole(request, token));
        try
        {
            Task active = resume.IsEnabled ? StartContinuation() : StartReview();
            try
            {
                if (await Task.WhenAny(active, arrived.Task) != arrived.Task)
                    throw new InvalidDataException("Expected a held receipt");
                ClickTakeOver();
                handBack.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                compareVerify.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (handBack.IsEnabled || pendingReview is not { IsCancellationRequested: true }
                    || controlStatus.Text != Text("takeover_drain") || busy || active.IsCompleted)
                    throw new InvalidDataException("Hand-back reused a busy slot");
            }
            finally
            {
                release.SetResult();
                await active;
            }
            CheckNoReview();
            if (!inControl || !handBack.IsEnabled || controlStatus.Text != Text("in_control")
                || !ReferenceEquals(view, displayed) || before != localWork.Text)
                throw new InvalidDataException("An old receipt changed the current review");
        }
        finally
        {
            visitRow = row;
            visitTimeline = whole;
        }
    }

    private async Task ProbeHandBackAsync()
    {
        const string span = "timeline.recorded", gapA = "timeline.gap_a", gapB = "timeline.gap_b";
        var cutoff = since.Text;
        var revision = right.Revision.Text;
        var execute = visitRow;
        var targets = new List<string>();
        var earlyReleases = new List<string>();
        InvalidateComparison(inputChanged: false);
        ClearPrevious();
        // A completed read can still be in flight when the operator steps in.
        // There is no older display or checkpoint to continue from here.
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<SavedComparison>? response = null;
        var pending = CompareAsync(async (args, token) =>
        {
            response = SavedEvidenceClient.CompareAsync(args, token);
            await release.Task;
            return await response;
        });
        SavedComparison original;
        try
        {
            original = await (response ?? throw new InvalidDataException("Missing first read"));
            ClickTakeOver();
            if (pending.IsCompleted || priorChecks != null || handBack.IsEnabled || compare.IsEnabled
                || pendingComparison is not { IsCancellationRequested: true }
                || pickers.Any(picker => !picker.IsEnabled))
                throw new InvalidDataException("First read was not retired before hand-back");
            right.Revision.Text = "0";
        }
        finally { release.SetResult(); }
        if (await pending != null || !inControl || displayed != null || !handBack.IsEnabled)
            throw new InvalidDataException("First read survived takeover");
        await AwaitReviewActivationAsync();
        handBack.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!inControl || displayed != null || summary.Text != Text("revision_required"))
            throw new InvalidDataException("Incomplete inputs lost manual control");
        if (!right.Revision.IsFocused || !right.RevisionHint.IsVisible)
            throw new InvalidDataException("Could not find the invalid revision on hand-back");
        CheckInBody(right.Revision);
        CheckInBody(right.RevisionHint);
        right.Revision.Text = revision;
        if (original.Right.Capture?.Facts?.LastMs is not { } last)
            throw new InvalidDataException("Missing second interval");
        var afterB = (last + 1).ToString(CultureInfo.InvariantCulture);
        async Task<ReadOnlyMemory<byte>> Visit(TimelineExecution request, CancellationToken token)
        {
            targets.Add(request.Target);
            return await execute(request, token);
        }
        visitRow = Visit;
        try
        {
            // Cancel the fresh read before it can present a result or start
            // a row. Its slot is still occupied, but its authority is gone.
            var cancelled = StartHandBack();
            cancelComparison.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            try
            {
                CheckRetiredHandBack("returning");
                if (pendingComparison is not { IsCancellationRequested: true }
                    || summary.Text != Text("cancelled") || !since.IsEffectivelyEnabled)
                    throw new InvalidDataException("Cancelled hand-back kept the input form locked");
            }
            finally { await cancelled; }
            if (!inControl || !handBack.IsEnabled || targets.Count != 0 || displayed != null)
                throw new InvalidDataException("Cancelled hand-back started a check or lost control");

            var formViewport = form.FindAncestorOfType<ScrollViewer>()!;
            // The preceding error focused its field. Exercise keyboard hand-back
            // from the dock rather than leaving the edit caret in a hidden field.
            if (!handBack.Focus(Avalonia.Input.NavigationMethod.Tab))
                throw new InvalidDataException("Could not reach Hand back after correcting the revision");
            formViewport.ScrollToEnd();
            UpdateLayout();
            await Dispatcher.Yield(DispatcherPriority.Background);
            UpdateLayout();
            if (!IsActive || !handBack.IsFocused || formViewport.ScrollBarMaximum.Y <= 0
                || formViewport.Offset.Y < formViewport.ScrollBarMaximum.Y - 1)
                throw new InvalidDataException("Hand-back must start in the dock at the bottom of the form");
            var first = StartHandBack();
            if (!controlStatus.IsEffectivelyVisible || controlStatus.Text != Text("busy") || !takeOver.IsEnabled)
                throw new InvalidDataException("Hand-back did not expose the new read");
            await first;
            await CheckInView(progress);
            ExpectChecks([], [span], [], [], []);
            if (inControl || !targets.SequenceEqual([span]))
                throw new InvalidDataException("First hand-back needed a previous display");

            ClickTakeOver();
            since.Text = afterB;
            await InterruptLastAsync(ClickTakeOver, "human");
            ExpectChecks([span], [gapA], [gapB], ["A", "B"], []);
            await InterruptLastAsync(ClickTakeOver, "human", lateFailure: true);
            ExpectChecks([span, gapA], [], [gapB], ["A", "B"], []);
            await StartHandBack();
            ExpectChecks([span, gapA], [gapB], [], ["A", "B"], []);
            if (!targets.SequenceEqual([span, gapA, gapB, gapB, gapB])
                || LeseReadback() is not { Owner: "ready", Busy: false, FullReceipt: false, Work.Pending.Length: 0 })
                throw new InvalidDataException("Repeated hand-back replayed a confirmed row or lost the final review");
            if (earlyReleases.Count != 0)
                throw new InvalidDataException("Hand-back released before its task completed: " + string.Join("; ", earlyReleases));

            // One manual comparison is not permission to start a review.
            ClickTakeOver();
            since.Text = cutoff;
            var inspection = CompareAsync();
            if (handBack.IsEnabled || controlStatus.Text != Text("in_control") || pickers.Any(p => p.IsEnabled))
                throw new InvalidDataException("Manual comparison mistaken for a retired read");
            await inspection;
            ExpectChecks([span], [], [], ["A", "B"], [gapA, gapB]);
            if (!inControl || !handBack.IsEnabled || targets.Count != 5)
                throw new InvalidDataException("Manual inspection silently handed back the review");
            since.Text = afterB;
            await InterruptLastAsync(ClearPrevious, "returning");
            ExpectChecks([], [gapA], [span, gapB], [], []);
            var stopped = localWork.Text;
            endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (inControl || !resume.IsEnabled || targets.Count != 7 || localWork.Text != stopped)
                throw new InvalidDataException("Ending manual control ran unrequested work");

            ClickTakeOver();
            visitRow = (request, _) =>
            {
                targets.Add(request.Target);
                return Task.FromResult(ReadOnlyMemory<byte>.Empty);
            };
            await AwaitReviewActivationAsync();
            formViewport.ScrollToHome();
            UpdateLayout();
            await StartHandBack();
            await CheckInView(reviewResult);
            ExpectChecks([gapA], [], [span, gapB], ["A", "B"], []);
            if (!inControl || !handBack.IsEnabled || reviewResult.Text != Text("resume_unverified")
                || targets.Count != 8 || targets[^1] != span)
                throw new InvalidDataException("Unverified hand-back did not stop at the first missing receipt");
            visitRow = async (request, token) =>
            {
                var reply = await Visit(request, token);
                if (request.Target == gapB)
                {
                    left.Alias.Focus();
                    left.Alias.SelectAll();
                    reviewBody.ScrollToHome();
                    UpdateLayout();
                    CheckInBody(left.Alias);
                }
                return reply;
            };
            await StartHandBack();
            ExpectChecks([gapA], [span, gapB], [], ["A", "B"], []);
            if (inControl || !targets.Skip(8).SequenceEqual([span, gapB]))
                throw new InvalidDataException("Fresh hand-back skipped an unconfirmed row");
            await Dispatcher.Yield(DispatcherPriority.Background);
            CheckInBody(left.Alias);
            if (!left.Alias.IsFocused || left.Alias.SelectedText != left.Alias.Text)
                throw new InvalidDataException("Hand-back stole the selection from an active field");
        }
        finally
        {
            visitRow = execute;
            since.Text = cutoff;
        }
        Console.WriteLine("Saved takeover: first_read=true invalid_edit=true retaken=true prefix_kept=true " +
            "manual_inspection=true scope_retired=true ended_without_running=true unverified_stopped=true");
        Console.WriteLine("Saved retake: late_success_and_failure=true early_release=false");

        async Task CheckInView(TextBlock result)
        {
            await Dispatcher.Yield(DispatcherPriority.Background);
            UpdateLayout();
            CheckInBody(result, "Hand-back feedback");
            if (result.TranslatePoint(default, this) is not { } at || at.Y < -1
                || at.Y + result.Bounds.Height > controlBar.Bounds.Y + 1)
                throw new InvalidDataException("Hand-back feedback overlapped the dock");
        }

        async Task InterruptLastAsync(Action intervene, string owner, bool lateFailure = false)
        {
            var held = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var resumeReply = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            visitRow = async (request, token) =>
            {
                if (request.Target != gapB) return await Visit(request, token);
                if (lateFailure)
                {
                    targets.Add(request.Target);
                    held.SetResult();
                    await resumeReply.Task;
                    throw new InvalidDataException("Late row failure after retake");
                }
                var bytes = await Visit(request, token);
                held.SetResult();
                await resumeReply.Task;
                return bytes;
            };
            var transfer = StartHandBack();
            bool earlyEnabled = false, earlyIdle = false;
            // The inner row slot can drain before the outer click accepts another hand-back.
            // Observe synchronously: awaiting transfer alone misses this interval.
            void ObserveDrain(object? sender, AvaloniaPropertyChangedEventArgs change)
            {
                if (transfer.IsCompleted || (change.Property != Button.IsEnabledProperty
                    && change.Property != TextBlock.TextProperty)) return;
                earlyEnabled |= handBack.IsEnabled;
                earlyIdle |= !LeseReadback().Busy;
            }

            try
            {
                if (await Task.WhenAny(held.Task, transfer) != held.Task)
                    throw new InvalidDataException("Expected a second outstanding gap");
                if (!controlStatus.IsEffectivelyVisible || controlStatus.Text != DesktopHubCatalogs.Resolve(locale, "lese.busy"))
                    throw new InvalidDataException("Hidden hand-back review");
                if (lateFailure) ExpectChecks([span, gapA], [], [gapB], ["A", "B"], []);
                else ExpectChecks([span], [gapA], [gapB], ["A", "B"], []);
                intervene();
                handBack.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (pendingReview is not { IsCancellationRequested: true } || transfer.IsCompleted
                    || handBackTask != transfer)
                    throw new InvalidDataException("Late gap still owns the review");
                CheckRetiredHandBack(owner);
                if (owner == "human")
                {
                    handBack.PropertyChanged += ObserveDrain;
                    controlStatus.PropertyChanged += ObserveDrain;
                }
            }
            finally
            {
                try
                {
                    resumeReply.SetResult();
                    await transfer;
                }
                finally
                {
                    handBack.PropertyChanged -= ObserveDrain;
                    controlStatus.PropertyChanged -= ObserveDrain;
                    visitRow = Visit;
                }
            }
            if (earlyEnabled || earlyIdle)
                earlyReleases.Add($"lateFailure={lateFailure} earlyEnabled={earlyEnabled} earlyIdle={earlyIdle}");
            CheckNoReview();
            if (!inControl || !handBack.IsEnabled || pendingReview != null
                || LeseReadback() is not { Owner: "human", Busy: false, CanRelease: false, FullReceipt: false })
                throw new InvalidDataException("Transfer overrode the intervention");
        }

        void CheckRetiredHandBack(string owner)
        {
            var state = LeseReadback();
            if (controlStatus.Text != Text("takeover_drain")
                || AutomationProperties.GetName(controlStatus) != controlStatus.Text
                || state.Owner != owner || !state.Busy || !state.Draining || state.CanRelease || state.CanTakeOver
                || handBack.IsEnabled || endTakeover.IsEnabled)
                throw new InvalidDataException("Retired hand-back still presented as active while draining");
        }
    }
}
