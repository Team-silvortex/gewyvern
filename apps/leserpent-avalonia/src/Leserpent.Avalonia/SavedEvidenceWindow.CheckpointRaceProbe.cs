using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Boundary = TimelineReviewStore.Boundary;

internal sealed partial class SavedEvidenceWindow
{
    // A single worker for a disposable profile. Signal only after the real
    // operation reaches the requested boundary, never by sleeping on the UI.
    private sealed class CheckpointPause(Boundary point) : IDisposable
    {
        private readonly TaskCompletionSource reached = new(TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource release = new(TaskCreationOptions.RunContinuationsAsynchronously);

        internal void Observe(Boundary current)
        {
            if (current != point || !reached.TrySetResult()) return;
            if (!release.Task.Wait(TimeSpan.FromSeconds(40)))
                throw new TimeoutException($"Checkpoint fixture not released at {point}");
        }

        internal async Task Arrive(Task worker)
        {
            if (await Task.WhenAny(worker, reached.Task).WaitAsync(TimeSpan.FromSeconds(20)) != reached.Task)
                throw new InvalidDataException($"Checkpoint worker exited before {point}");
        }

        public void Dispose() => release.TrySetResult();
    }

    private async Task ProbeReviewQuitAsync(bool conflict)
    {
        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || !attached || editedInputs?.Cutoff != 1797163200136)
            throw new InvalidDataException("Expected an edited review in the disposable Hub");
        desktop.ShutdownMode = ShutdownMode.OnExplicitShutdown;
        var requests = 0;
        void Observe(object? sender, ShutdownRequestedEventArgs e)
        {
            // Keep the disposable Hub alive only long enough for the
            // verification guard to assert the resumed application quit.
            requests++;
            e.Cancel = true;
        }
        async Task Attempt(long expected, bool interrupt = false, SavedEvidenceWindow? peer = null)
        {
            using var pause = new CheckpointPause(Boundary.Saving);
            reviewStore = ProbeReviewStore(pause.Observe) ?? throw new InvalidDataException("Missing fixture profile");
            var quit = DesktopApplicationLifecycle.TryQuitAsync(desktop);
            if (quit.IsCompleted || !closingForReview || form.IsEnabled || !IsVisible)
                throw new InvalidDataException("Quit bypassed the local save");
            await pause.Arrive(restartTask);
            if (await DesktopApplicationLifecycle.TryQuitAsync(desktop) || requests != 0)
                throw new InvalidDataException("A repeated quit bypassed the pending checkpoint");
            if (interrupt)
            {
                var transient = new Window { ShowInTaskbar = false, ShowActivated = false };
                transient.Show(this);
                transient.Close();
            }
            if (peer != null) await peer.restartTask;
            pause.Dispose();
            if (await quit || requests != (interrupt || peer != null ? 0 : 1)
                || !IsVisible || !form.IsEnabled || closingForReview
                || reviewStore.Load(reviewStore.Inspect()).Cutoff != expected)
                throw new InvalidDataException($"Quit lost after save: requests={requests} visible={IsVisible}");
        }
        desktop.ShutdownRequested += Observe;
        try
        {
            if (!conflict)
            {
                since.Text = "1797163200137";
                await Attempt(1797163200137, interrupt: true);
                since.Text = "1797163200136";
                await Attempt(1797163200136);
                return;
            }
            var peer = new SavedEvidenceWindow(DesktopLocalization.ForVerification(), [], reviewStore)
                { ShowInTaskbar = false, ShowActivated = false };
            peer.Show(this);
            try
            {
                if (await peer.ProbeCheckpointAsync('l') != "loaded")
                    throw new InvalidDataException("Missing second quit participant");
                peer.since.Text = "1797163200152";
                await Attempt(1797163200152, peer: peer);
                if (!peer.IsVisible || !peer.form.IsEnabled
                    || peer.LeseReadback() is not { Checkpoint: "saved", Busy: false, SinceMs: 1797163200152 }
                    || LeseReadback() is not { Checkpoint: "conflict", Busy: false, SinceMs: 1797163200136 })
                    throw new InvalidDataException("Conflicting quit lost an input or left a sibling disabled");
            }
            finally { await peer.CloseProbePairAsync(); }
        }
        finally { desktop.ShutdownRequested -= Observe; }
    }

    private async Task ProbeInterruptedCheckpointAsync(int trigger)
    {
        if (!attached || displayed != null || !SavedMode || priorChecks == null || !restartTask.IsCompletedSuccessfully)
            throw new InvalidDataException("Expected a newly restored fixture");
        var point = trigger switch
        {
            'k' => Boundary.Staged, 'm' => Boundary.Published,
            'F' => Boundary.Removing, 'D' => Boundary.Removed,
            _ => throw new InvalidDataException("Unknown checkpoint boundary"),
        };
        using var pause = new CheckpointPause(point);
        reviewStore = ProbeReviewStore(pause.Observe) ?? throw new InvalidDataException("Missing fixture profile");
        if (point is Boundary.Removing or Boundary.Removed)
        {
            if (!forget.IsEffectivelyEnabled || !forget.IsEffectivelyVisible)
                throw new InvalidDataException("Forget is unavailable");
            forget.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            await pause.Arrive(restartTask);
            if (!forgetting || form.IsEnabled || restartNote.Text != Text("restart_forget") + "\u2026"
                || LeseReadback() is not { Checkpoint: "forgetting", Current: null })
                throw new InvalidDataException("In-flight deletion was reported as complete");
        }
        else
        {
            since.Text = "1797163200152";
            if (await CompareAsync() is not { } result) throw new InvalidDataException("Missing comparison");
            await pause.Arrive(restartTask);
            CheckTimeline(result.Timeline);
            ExpectChecks(["timeline.recorded"], [], ["timeline.gap_a", "timeline.gap_b"], ["A", "B"], []);
            if (!writing || restartNote.Text != Text("restart_writing")
                || LeseReadback() is not { Checkpoint: "saving", SinceMs: 1797163200152 } answer
                || answer.Current != DesktopLeseAnswer.From(result))
                throw new InvalidDataException("In-flight replacement was reported as complete");
        }
        var view = LeseReadback();
        if (forget.IsEffectivelyEnabled || restartNote.Text != AutomationProperties.GetName(restartNote)
            || remember.IsEffectivelyEnabled || restore.IsEffectivelyEnabled
            || view is not { Busy: true, DisabledReason: "remembered",
                FullReceipt: false, CanContinue: false, CanTakeOver: false, CanRelease: false }
            || await ApplyLeseAsync("review-continue", "", null) != "disabled")
            throw new InvalidDataException("Unexpected controls during a local write");
        // Only the parent can stop this disposable child. The writer still
        // holds the lock and cannot advance past this point on its own.
        Console.WriteLine("pair:" + point.ToString().ToLowerInvariant());
        await restartTask;
    }

    internal static async Task ProbeDesktopCheckpointsAsync(HubWindow hub, string examples,
        DesktopStep step, Func<Task> observe, Func<DesktopLeseReceipt> last)
    {
        static void Require(bool valid, string detail)
        {
            if (!valid) throw new InvalidDataException($"Desktop checkpoint: {detail}");
        }
        var current = hub.LeseReview ?? throw new InvalidDataException("Missing review");
        var store = current.reviewStore ?? throw new InvalidDataException("Missing temporary profile");
        current.LeseTestPicker = side => Task.FromResult<string?>(Path.GetFullPath(Path.Combine(examples,
            side == "A" ? "dns-saved-a.json" : "dns-saved-b.json")));
        await step("review.pick_file(side: \"A\")", "review-pick-file");
        await step("review.pick_file(side: \"B\")", "review-pick-file");
        await step("review.compare_verify()", "review-compare-verify");
        Require(last().Review is { Checkpoint: "empty", FullReceipt: true }, "first comparison");
        Require(await current.ProbeCheckpointAsync('s') == "saved", "save");
        await step("review.take_over()", "", "stale");
        Require(last().Review is { Checkpoint: "saved", FullReceipt: true, Busy: false,
            DisabledReason: "remembered", CanTakeOver: false }, "remembered work");
        await step("review.since(value: \"0\")", "review-since", "disabled");
        var peer = new SavedEvidenceWindow(DesktopLocalization.ForVerification(), [], store)
            { ShowInTaskbar = false, ShowActivated = false };
        peer.Show(current);
        try
        {
            await observe();
            Require(last() is { Window: "blocked", Review: null }, "second window exposed a review");
            Require(await peer.ProbeCheckpointAsync('l') == "loaded", "peer restore");
            peer.since.Text = "1797163200135";
            Require(await peer.CompareAsync() != null, "peer comparison");
            await peer.restartTask;
            Require(peer.restartStatus == "restart_saved", "peer save");
            Require(peer.protocolMode.IsEffectivelyEnabled, "protocol selector still busy after autosave");
        }
        finally { await peer.CloseProbePairAsync(); }
        var published = store.Inspect();
        current.since.Text = "1797163200152";
        await step("review.run()", "", "stale");
        Require(last().Review is { Checkpoint: "draft", Current: null, FullReceipt: false, SinceMs: 1797163200152 },
            "unsaved edit");
        current.Close();
        await current.restartTask;
        await Dispatcher.Yield(DispatcherPriority.Background);
        await observe();
        Require(last().Review is { Checkpoint: "conflict", DisabledReason: "conflict", Current: null,
                FullReceipt: false, Busy: false, SinceMs: 1797163200152, CanContinue: false }
            && current.form.IsEnabled && current.restartNote.Text == current.Text("restart_changed")
            && store.Inspect() == published, "close conflict");
        await step("review.continue()", "review-continue", "disabled");
        await current.CloseProbePairAsync();
        await observe();
        await step("hub.open_review()", "hub-open-review");
        var next = hub.LeseReview ?? throw new InvalidDataException("Missing reopened review");
        Require(last().Review is { Checkpoint: "available", Current: null, FileA: false, FileB: false }
            && next.savedVersion == published, "reopened wrong checkpoint");
        Require(await next.ProbeCheckpointAsync('l') == "loaded", "restore");
        await step("review.compare()", "", "stale");
        Require(last().Review is { Checkpoint: "restored", SinceMs: 1797163200135, Current: null, Work: null,
            FullReceipt: false, DisabledReason: "remembered" }, "restored an old answer");
        await next.ProbeCheckpointAsync('n');
        await observe();
        Require(last().Review is { Checkpoint: "saved", Current.Timeline.OverlapMs: 19, FullReceipt: false,
            Work.Pending: [] }, "revalidated result");
        Require(await next.ProbeCheckpointAsync('f') == "forgotten", "forget");
        await step("review.run()", "", "stale");
        Require(last().Review is { Checkpoint: "forgotten", DisabledReason: null } && !store.Inspect().HasProgress,
            "forgotten checkpoint");
        await step("review.compare_verify()", "review-compare-verify");
        Require(last().Review?.FullReceipt == true && !store.Inspect().HasProgress, "unexpected reattachment");
        // Enabling record checks without either revision is a local form
        // error. No human or second window has taken over the script pause.
        await step("review.verify_records(mode: \"on\")", "review-verify-records");
        await step("review.take_over()", "review-take-over");
        await step("review.hand_back()", "review-hand-back", "failed");
        Require(last().Review is { Checkpoint: "forgotten", Owner: "paused", CanRelease: true, Busy: false,
                Current: null, FullReceipt: false, RevisionAValid: false }
            && next.summary.Text == next.Text("revision_required") && next.controlStatus.Text == next.Text("script_pause")
            && !store.Inspect().HasProgress, $"failed local hand-back acquired owner {last().Review?.Owner}");
        await step("review.end_takeover()", "review-end-takeover");
        await step("review.take_over()", "review-take-over");
        await step("review.hand_back()", "review-hand-back", "failed");
        next.left.Revision.Text = "7";
        await observe();
        Require(last().Review is { Owner: "human", CanRelease: false, RevisionAValid: true }
            && next.controlStatus.Text == next.Text("in_control"), "edited pause was still script-owned");
        await step("review.end_takeover()", "review-end-takeover", "disabled");
        await next.CloseProbePairAsync();
        await observe();
        Console.WriteLine("Desktop checkpoints: blocked_peer=true draft=true conflict=true reopened=true fresh_only=true invalid_pause_retained=true edited_pause_protected=true");
    }

    private async Task ProbeSharedReviewAsync(string directory, TimelineReview selection)
    {
        var store = new TimelineReviewStore(directory);
        var issues = new List<string>();
        SavedEvidenceWindow Open(TimelineReviewStore profile)
        {
            HubCaptureGroup offline = new("fixture", "Fixture", [],
                (_, _, _) => throw new InvalidOperationException("The mode switch must not read anything"));
            var window = new SavedEvidenceWindow(DesktopLocalization.ForVerification(), [offline], profile)
                { ShowInTaskbar = false, ShowActivated = false };
            window.Show(this);
            return window;
        }
        var writer = Open(store);
        async Task Race(Boundary at, Func<SavedEvidenceWindow, CheckpointPause, Task> exercise)
        {
            using var pause = new CheckpointPause(at);
            var peer = Open(new TimelineReviewStore(directory, pause.Observe));
            try
            {
                await peer.restartTask;
                peer.restart.IsExpanded = true;
                await Dispatcher.Yield(DispatcherPriority.Background);
                await exercise(peer, pause);
            }
            finally
            {
                pause.Dispose();
                await peer.restartTask;
                if (peer.IsVisible) await peer.CloseProbePairAsync();
            }
        }
        async Task SaveNewer()
        {
            var before = store.Inspect();
            if (await writer.CompareAsync() == null) throw new InvalidDataException("Writer failed to compare");
            await writer.restartTask;
            if (!writer.attached || store.Inspect() == before || store.Inspect() != writer.savedVersion)
                throw new InvalidDataException("Second window did not advance progress");
        }
        try
        {
            await writer.restartTask;
            foreach (var close in new[] { false, true })
            {
                using var pause = new CheckpointPause(Boundary.Inspecting);
                var peer = Open(new TimelineReviewStore(directory, pause.Observe));
                try
                {
                    await pause.Arrive(peer.restartTask);
                    var opening = peer.AwaitLeseOpeningAsync();
                    if (close) peer.Close();
                    else
                    {
                        peer.since.Text = "1";
                        peer.since.Text = "";
                        pause.Dispose();
                    }
                    if (await opening) issues.Add("an intervening edit or close confirmed the old opening");
                }
                finally
                {
                    pause.Dispose();
                    await peer.restartTask;
                    if (peer.IsVisible) await peer.CloseProbePairAsync();
                }
            }
            if (!writer.RestoreSelections(selection) || await writer.StartCombined() == null)
                throw new InvalidDataException("Missing writer fixture");
            await Race(Boundary.Saving, async (peer, pause) =>
            {
                if (!peer.RestoreSelections(selection) || await peer.StartCombined() == null || !peer.FullReceipt
                    || await writer.ProbeCheckpointAsync('s') != "saved")
                    throw new InvalidDataException("Missing completed checks before close");
                var answer = peer.LeseReadback().Current;
                var receipt = peer.reviewTask;
                peer.remember.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                await pause.Arrive(peer.restartTask);
                if (peer.protocolMode.IsEffectivelyEnabled) issues.Add("protocol selector enabled during save");
                peer.Close();
                pause.Dispose();
                await peer.restartTask;
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (!peer.IsVisible || peer.restartStatus != "restart_changed" || !peer.form.IsEnabled
                    || !ReferenceEquals(receipt, peer.reviewTask) || !ReferenceEquals(answer, peer.LeseReadback().Current)
                    || peer.reviewResult.Text != peer.Text("harness_verified")
                    || peer.LeseReadback() is not { FullReceipt: true, DisabledReason: "conflict", Busy: false })
                    issues.Add("failed close discarded an unchanged verified result");
            });

            foreach (var (closeFirst, editAgain) in new[] { (true, true), (false, true), (true, false), (false, false) })
                await Race(Boundary.Saving, async (peer, pause) =>
                {
                    if (await peer.ProbeCheckpointAsync('l') != "loaded")
                        throw new InvalidDataException("Missing restored window for concurrent edit");
                    if (!editAgain) peer.since.Text = "1797163200136";
                    if (await peer.CompareAsync() == null) throw new InvalidDataException("Missing active write");
                    await pause.Arrive(peer.restartTask);
                    if (editAgain) peer.since.Text = "1797163200136";
                    if (editAgain != (peer.editedInputs != null)) throw new InvalidDataException("Unexpected draft");
                    await SaveNewer();
                    if (closeFirst) peer.Close();
                    pause.Dispose();
                    await peer.restartTask;
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    if (!closeFirst) peer.Close();
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    if (!peer.IsVisible || !peer.form.IsEnabled || !peer.restart.IsExpanded
                        || peer.restartStatus != "restart_changed" || store.Inspect() != writer.savedVersion
                        || (peer.LeseReadback().Current == null) != editAgain
                        || peer.LeseReadback() is not { SinceMs: 1797163200136, FullReceipt: false,
                            Busy: false, DisabledReason: "conflict", CanContinue: false })
                        issues.Add($"lost edit on conflict (closeFirst={closeFirst}, newerDraft={editAgain})");
                });

            foreach (var failedBeforeClose in new[] { false, true })
                await Race(Boundary.Saving, async (peer, pause) =>
                {
                    if (await peer.ProbeCheckpointAsync('l') != "loaded")
                        throw new InvalidDataException("Missing draft for protocol close");
                    peer.since.Text = "1797163200136";
                    await SaveNewer();
                    if (failedBeforeClose)
                    {
                        if (await peer.CompareAsync() == null) throw new InvalidDataException("Missing autosave");
                        await pause.Arrive(peer.restartTask);
                        pause.Dispose();
                        await peer.restartTask;
                    }
                    if (!peer.NeedsCheckpointBeforeClose || !peer.protocolMode.IsEffectivelyEnabled)
                        throw new InvalidDataException("Protocol selector unavailable with unsaved inputs");
                    peer.protocolMode.SelectedIndex = Array.IndexOf(ProtocolModes, "http");
                    peer.SetReport(peer.report, "sample.json");
                    peer.protocolCompleted.Text = "4";
                    var receipt = new ProtocolReadback(1, "recomputed", new(1, "protocol_review", "http",
                        "observed", "observed", new(4, 4), null, new("connections", 1, 0, false, true)));
                    if (await peer.DiagnoseAsync((_, _) => Task.FromResult(receipt)) != "applied")
                        throw new InvalidDataException("Missing synthetic protocol receipt");
                    peer.reviewBody.MaxHeight = 240;
                    peer.UpdateLayout();
                    peer.reviewBody.ScrollToEnd();
                    peer.UpdateLayout();
                    var closing = peer.PrepareCheckpointCloseAsync();
                    if (!failedBeforeClose)
                    {
                        await pause.Arrive(peer.restartTask);
                        pause.Dispose();
                    }
                    if (await closing || peer.NeedsCheckpointBeforeClose || !peer.form.IsEnabled
                        || peer.since.Text != "1797163200136" || store.Inspect() != writer.savedVersion
                        || peer.report.Path != "sample.json" || !peer.protocolResult.IsEffectivelyVisible
                        || peer.LeseReadback() is not { Busy: false, DisabledReason: "conflict", Checkpoint: null,
                            Protocol: { Mode: "http", Completed: "4", Feedback: "observed", Result: var result } }
                        || !ReferenceEquals(result, receipt))
                        issues.Add($"protocol conflict lost inputs or receipt (failedBeforeClose={failedBeforeClose})");
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    peer.CheckInBody(peer.protocolRestartNote, "Protocol close conflict");
                    if (peer.protocolRestartNote.Text != $"{peer.Text("open")}\n{peer.Text("restart_changed")}"
                        || AutomationProperties.GetName(peer.protocolRestartNote) != peer.protocolRestartNote.Text)
                        issues.Add("missing protocol close reason");
                });

            foreach (var forgetProgress in new[] { false, true })
                await Race(Boundary.Decoded, async (peer, pause) =>
                {
                    peer.since.Text = "1797163200152";
                    peer.restore.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    await pause.Arrive(peer.restartTask);
                    if (peer.form.IsEnabled || peer.restartNote.Text != peer.Text("restart_load") + "\u2026"
                        || peer.LeseReadback() is not { Busy: true, DisabledReason: null, Checkpoint: "restoring",
                        CanContinue: false, CanTakeOver: false } || await peer.ApplyLeseAsync("review-compare", "", null) != "disabled")
                        issues.Add("normal restore reported unavailable or actionable");
                    if (!forgetProgress) await SaveNewer();
                    else if (await writer.ProbeCheckpointAsync('f') != "forgotten")
                        throw new InvalidDataException("Newer deletion failed");
                    pause.Dispose();
                    await peer.restartTask;
                    if (peer.attached || peer.left.Path != null || peer.priorChecks != null
                        || !peer.form.IsEnabled || peer.restartStatus != "restart_changed"
                        || peer.restartNote.Text != AutomationProperties.GetName(peer.restartNote)
                        || peer.LeseReadback() is not { SinceMs: 1797163200152, Current: null, FullReceipt: false,
                            Busy: false, DisabledReason: "conflict", CanContinue: false })
                        issues.Add(forgetProgress ? "forgotten record restored" : "superseded record restored");
                });
            if (store.Inspect().HasProgress) issues.Add("peer recreated the forgotten slot");
            using (var empty = new CheckpointPause(Boundary.Empty))
            using (var removing = new CheckpointPause(Boundary.Removing))
            {
                var mixed = Path.Combine(directory, "interleaved");
                var observing = new TimelineReviewStore(mixed, empty.Observe);
                var retiring = new TimelineReviewStore(mixed, removing.Observe);
                var reading = Task.Run(observing.Inspect);
                await empty.Arrive(reading);
                var added = retiring.Save(retiring.Inspect(), selection);
                var deletion = Task.Run(() => retiring.Forget(added));
                await removing.Arrive(deletion);
                empty.Dispose();
                TimelineReviewStore.Version? observed;
                try { observed = await reading; }
                catch (TimelineReviewStore.Changed) { observed = null; }
                removing.Dispose();
                var cleared = await deletion;
                if (observed == cleared) issues.Add("empty observation borrowed a future deletion");
            }
            if (await writer.ProbeCheckpointAsync('s') != "saved")
                throw new InvalidDataException("Cannot create a fresh checkpoint after forgetting");
            await Race(Boundary.Staged, async (peer, pause) =>
            {
                if (await peer.ProbeCheckpointAsync('l') != "loaded")
                    throw new InvalidDataException("Missing shared checkpoint before close");
                peer.since.Text = "1797163200136";
                if (await peer.CompareAsync() == null) throw new InvalidDataException("Missing first autosave");
                await pause.Arrive(peer.restartTask);
                writer.since.Text = "1797163200152";
                writer.Close();
                await writer.restartTask;
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (!writer.IsVisible || !writer.form.IsEnabled || store.Inspect() != writer.savedVersion
                    || writer.LeseReadback() is not { Busy: false, Checkpoint: "unavailable", SinceMs: 1797163200152 })
                    throw new InvalidDataException("Another window in this process bypassed the writer lock");
                peer.since.Text = "1797163200137";
                if (await peer.CompareAsync() == null || peer.queuedSave?.Cutoff != 1797163200137)
                    throw new InvalidDataException("Missing queued comparison");
                peer.since.Text = "1797163200138";
                if (peer.LeseReadback() is not { Busy: true, Checkpoint: "draft", SinceMs: 1797163200138 })
                    throw new InvalidDataException("Held writer masked a newer draft");
                var closing = peer.CloseProbePairAsync();
                if (closing.IsCompleted || peer.form.IsEnabled || peer.queuedSave?.Cutoff != 1797163200138)
                    throw new InvalidDataException("Close did not keep the last draft");
                pause.Dispose();
                await closing;
                if (store.Load(store.Inspect()).Cutoff != 1797163200138 || peer.writing || peer.queuedSave != null)
                    issues.Add("last valid draft was lost after queued writes");
            });
            await Race(Boundary.Staged, async (peer, pause) =>
            {
                if (await peer.ProbeCheckpointAsync('l') != "loaded" || !peer.live.IsEffectivelyEnabled)
                    throw new InvalidDataException("Missing mode switch fixture");
                peer.since.Text = "1797163200140";
                if (await peer.CompareAsync() == null) throw new InvalidDataException("Missing first comparison");
                await pause.Arrive(peer.restartTask);
                peer.since.Text = "1797163200141";
                if (await peer.CompareAsync() == null || peer.queuedSave?.Cutoff != 1797163200141)
                    throw new InvalidDataException("Missing queued comparison before detachment");
                peer.since.Text = "1797163200142";
                peer.live.IsChecked = true;
                if (peer.LeseReadback() is not { DisabledReason: "connected", Checkpoint: null, Current: null })
                    throw new InvalidDataException("File review exposed in the other mode");
                peer.live.IsChecked = false;
                pause.Dispose();
                await peer.restartTask;
                if (!peer.protocolMode.IsEffectivelyEnabled) issues.Add("selector stayed busy after detached save");
                if (peer.attached || peer.editedInputs != null || store.Load(store.Inspect()).Cutoff != 1797163200140
                    || peer.LeseReadback() is not { Checkpoint: "available", SinceMs: 1797163200142, Busy: false })
                    issues.Add("a queued write survived detachment");
            });
            if (issues.Count > 0) throw new InvalidDataException(string.Join("; ", issues));
            Console.WriteLine("Shared review: receipt_retained=true edit_close_orders=2 stale_restore_rejected=2 " +
                "busy_not_failure=true queued_close=true interleaved_open=2 protocol_close_conflicts=2 selector_restored=true");
        }
        finally { await writer.CloseProbePairAsync(); }
    }
}
