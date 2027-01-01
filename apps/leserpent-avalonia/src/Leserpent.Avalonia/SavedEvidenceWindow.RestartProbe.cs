using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    // Only available to the fixed, redirected pair probes. Never fall back
    // to the user's profile when a fixture directory was not supplied.
    internal static TimelineReviewStore? ProbeReviewStore(Action<TimelineReviewStore.Boundary>? probe = null)
    {
        if (!Console.IsInputRedirected
            || Environment.GetEnvironmentVariable("LESERPENT_VERIFY_REVIEW_DIR") is not { Length: > 0 } path)
            return null;
        var name = Path.GetFileName(path);
        if (name.Length != 10 || !name.StartsWith("lv", StringComparison.Ordinal)
            || !name[2..].All(char.IsAsciiHexDigitLower)
            || path != Path.Combine(Path.GetTempPath(), name)
            || !Directory.Exists(path) || new DirectoryInfo(path).LinkTarget != null)
            throw new InvalidDataException("Expected a private temporary review fixture");
        return new TimelineReviewStore(path, probe);
    }

    internal async Task CloseProbePairAsync()
    {
        // The owning Hub must not force application shutdown halfway through
        // the dialog's normal close (which can include a final local write).
        var closed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        Closed += (_, _) => closed.TrySetResult();
        Close();
        await closed.Task.WaitAsync(TimeSpan.FromSeconds(10));
    }

    private async Task ProbeBoundRestartAsync()
    {
        if (checks == null || rulePath == null)
            throw new InvalidDataException("Expected bound review fixtures");
        var selection = SnapshotReview(checks.Anchor().Basis);
        long? editedCutoff = null;
        var profile = Directory.CreateTempSubdirectory("leserpent-review-");
        var store = new TimelineReviewStore(profile.FullName);
        async Task Open(Func<SavedEvidenceWindow, Task> run, TimelineReviewStore? overrideStore = null)
        {
            var sample = new SavedEvidenceWindow(DesktopLocalization.ForVerification(), [], overrideStore ?? store)
                { ShowInTaskbar = false, ShowActivated = false };
            try
            {
                sample.Show(this);
                await sample.restartTask;
                await run(sample);
            }
            finally { await sample.CloseProbePairAsync(); }
        }
        try
        {
            await ProbeSharedReviewAsync(Path.Combine(profile.FullName, "shared"), selection);
            await Open(async sample =>
            {
                if (!sample.RestoreSelections(selection)
                    || await sample.StartCombined() is not { LeseCheck.Status: "passed",
                        Left.Capture.Facts.LastMs: { } last })
                    throw new InvalidDataException("Initial bound check failed");
                sample.CheckVerified(await sample.CompletedReview());
                sample.ProbeReviewLanguage();
                if (await sample.ProbeCheckpointAsync('s') != "saved"
                    || sample.LeseReadback().DisabledReason != "remembered")
                    throw new InvalidDataException("Bound check was not saved");
                editedCutoff = last + 1;
                sample.since.Text = Utc(editedCutoff.Value);
            });
            await Open(async sample =>
            {
                sample.UpdateLayout();
                sample.CheckInBody(sample.restore);
                if (await sample.ProbeCheckpointAsync('l') != "loaded"
                    || sample.ReadCutoff() != editedCutoff
                    || sample.verifyRecords.IsChecked != true || sample.left.Revision.Text != "7"
                    || sample.right.Revision.Text != "11" || sample.left.RecordPath != selection.A.Record
                    || sample.right.RecordPath != selection.B.Record || sample.rulePath != selection.Rule
                    || sample.ruleResult.IsVisible)
                    throw new InvalidDataException("Binding or rule was not restored as an input");
                await sample.ProbeCheckpointAsync('n');
                sample.ExpectChecks(["timeline.recorded"], ["timeline.gap_a"], [], ["A", "B"], []);
                if (sample.ruleResult.Text != sample.Text("rule_rejected"))
                    throw new InvalidDataException("Previous rule result was reused");
                sample.right.Revision.Text = "12";
                await sample.CompareAsync();
                sample.ExpectChecks(["timeline.gap_a"], [], ["timeline.gap_b"], ["A"], ["timeline.recorded"]);
                sample.planner.IsExpanded = true;
                var offered = await sample.ProbeCardAsync("timeline.gap_b");
                sample.draft.Text = TimelinePlannerProbe.Proposal(offered, TimelinePlannerProbe.Source("timeline.gap_b"));
                if (await sample.ClickPlan(sample.checkDraft) != null || sample.prepared?.Target != "timeline.gap_b"
                    || !sample.approve.IsVisible)
                    throw new InvalidDataException("Expected an unapproved proposal before close");
                sample.ProbePreviewLanguage();

                // Stage a pending close snapshot without depending on a slow disk.
                // Another writer replaces the real slot before the close handler runs.
                await sample.restartTask;
                var version = sample.savedVersion;
                var snapshot = store.Load(version);
                var newer = store.Save(version, snapshot);
                sample.editedInputs = snapshot;
                sample.Close();
                await sample.restartTask;
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (!sample.IsVisible || !sample.inControl || !sample.form.IsEnabled || sample.approve.IsEnabled
                    || sample.right.Revision.Text != "12" || sample.restartStatus != "restart_changed"
                    || sample.LeseReadback().DisabledReason != "conflict"
                    || !sample.handBack.IsEnabled || store.Inspect() != newer)
                    throw new InvalidDataException("Failed close restored a preview or lost the operator's inputs");
                sample.CheckNoReview();
                Console.WriteLine("Saved takeover close: pending_preview_discarded=true conflict_retained=true");
            });
            await Open(async sample =>
            {
                if (await sample.ProbeCheckpointAsync('l') != "loaded" || sample.right.Revision.Text != "12")
                    throw new InvalidDataException("Missing revised selection");
                await sample.ProbeCheckpointAsync('n');
                sample.ExpectChecks(["timeline.gap_a"], ["timeline.gap_b"], [], ["A"], []);
                if (sample.right.Result.Children.OfType<TextBlock>().Single().Text != sample.Text("revision_mismatch")
                    || await sample.ProbeCheckpointAsync('f') != "forgotten" || store.Inspect().HasProgress)
                    throw new InvalidDataException("Revised binding was not checked and cleared");
            });
            Console.WriteLine("Saved bound restart: windows=3 records=true rule_reread=true revision_changed=true forgotten=true proposal_discarded=true");

            await Open(async sample =>
            {
                if (!sample.RestoreSelections(selection) || editedCutoff == null)
                    throw new InvalidDataException("Missing initial input fixture");
                sample.ClearPrevious();
                var first = sample.CompareAsync();
                sample.ClickTakeOver();
                sample.since.Text = Utc(editedCutoff.Value);
                if (await first != null || await sample.CompareFromFormAsync(false) == null)
                    throw new InvalidDataException("Cannot inspect after interrupting the first read");
                sample.ExpectChecks([], [], ["timeline.recorded", "timeline.gap_a"], [], []);
                sample.endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (!sample.resume.IsEffectivelyVisible || !sample.resume.IsEffectivelyEnabled || sample.inControl)
                    throw new InvalidDataException("Ending the first manual inspection hid the outstanding checks");
                sample.ExpectChecks([], [], ["timeline.recorded", "timeline.gap_a"], [], []);
                if (await sample.ProbeCheckpointAsync('s') != "saved")
                    throw new InvalidDataException("Could not save the first manual inspection");
                sample.since.Text = "";
                sample.previous.IsExpanded = true;
                sample.clearPrevious.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                if (sample.editedInputs?.Progress.Rows.Length != 0)
                    throw new InvalidDataException("Cleared checklist remained in the draft");
            });
            await Open(async sample =>
            {
                if (await sample.ProbeCheckpointAsync('l') != "loaded")
                    throw new InvalidDataException("Cannot reopen the selections without history");
                await sample.ProbeCheckpointAsync('n');
                sample.ExpectChecks([], ["timeline.recorded"], [], [], []);
                if (sample.checks?.Decisions.Length != 0)
                    throw new InvalidDataException("Missing history was presented as a new row");
            });
            Console.WriteLine("Saved manual inspection: first_read=true resume_visible=true cleared_history_not_new=true");
            var version = store.Save(store.Inspect(), selection);
            var staging = Path.Combine(profile.FullName, "timeline-review-v1", "pending");
            await Open(async sample =>
            {
                if (await sample.ProbeCheckpointAsync('l') != "loaded" || editedCutoff == null)
                    throw new InvalidDataException("Cannot stage an edited review before close");
                sample.Width = sample.MinWidth;
                sample.Height = sample.MinHeight;
                sample.restart.IsExpanded = false;
                sample.since.Text = Utc(editedCutoff.Value);
                await Dispatcher.Yield(DispatcherPriority.Background);
                sample.UpdateLayout();
                sample.since.BringIntoView();
                await Dispatcher.Yield(DispatcherPriority.Background);
                // The last checkpoint remains readable, but the next write cannot be staged.
                Directory.CreateDirectory(staging);
                sample.Close();
                await sample.restartTask;
                await Dispatcher.Yield(DispatcherPriority.Background);
                sample.UpdateLayout();
                if (!sample.IsVisible || !sample.form.IsEnabled || !sample.compare.IsEnabled
                    || sample.ReadCutoff() != editedCutoff || !sample.restart.IsExpanded
                    || sample.restartStatus != "restart_unavailable" || sample.attached
                    || sample.LeseReadback().DisabledReason != "unavailable" || store.Inspect() != version)
                    throw new InvalidDataException("Failed close lost the draft or advertised an unsaved checkpoint");
                sample.CheckInBody(sample.restartNote, "Failed save");
            });
            Directory.Delete(staging);
            await Open(async sample =>
            {
                if (await sample.ProbeCheckpointAsync('l') != "loaded"
                    || sample.ReadCutoff() != selection.Cutoff || sample.displayed != null
                    || sample.checks != null || sample.ruleResult.IsVisible)
                    throw new InvalidDataException("Reopening reused the failed edit or restored a stale answer");
                var reread = sample.StartContinuation();
                var reading = sample.pendingComparison != null && !sample.resume.IsEnabled
                    && sample.restartNote.Text == sample.Text("busy") && sample.summary.Text == sample.restartNote.Text;
                sample.cancelComparison.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                await reread;
                if (!reading || !sample.resume.IsEnabled || sample.displayed != null
                    || sample.restartNote.Text != DesktopHubCatalogs.Format(sample.locale, "evidence.restart_loaded",
                        sample.Text("resume")) || store.Inspect() != version)
                    throw new InvalidDataException("Restored review offered Continue during a read or lost it after cancellation");
                sample.ClickTakeOver();
                var transfer = sample.StartHandBack();
                sample.cancelComparison.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                try
                {
                    sample.locale.SetPreference("zh-CN");
                    if (sample.controlStatus.Text != sample.Text("takeover_drain")
                        || sample.restartNote.Text != sample.controlStatus.Text
                        || sample.restartNote.Text != AutomationProperties.GetName(sample.restartNote)
                        || sample.LeseReadback() is not { Owner: "returning", Busy: true, Current: null })
                        throw new InvalidDataException("Restored review still advertised a cancelled hand-back as reading");
                }
                finally { await transfer; }
                if (!sample.inControl || !sample.handBack.IsEnabled || sample.displayed != null
                    || sample.restartNote.Text != DesktopHubCatalogs.Format(sample.locale, "evidence.restart_loaded",
                        sample.Text("hand_back")) || store.Inspect() != version)
                    throw new InvalidDataException("Cancelling restored work lost the hand-back prompt or changed the checkpoint");
            });
            Console.WriteLine("Saved review write failure: draft_retained=true failure_visible=true previous_checkpoint_restored=true");
            Console.WriteLine("Saved restored cancellation: continue_prompt=true hand_back_prompt=true unchanged_checkpoint=true");
            var file = Path.Combine(profile.FullName, "not-a-directory");
            File.Create(file).Dispose();
            await Open(sample =>
            {
                if (sample.restartStatus != "restart_unavailable"
                    || sample.LeseReadback().DisabledReason != "unavailable")
                    throw new InvalidDataException("Unavailable storage looked like remembered work");
                return Task.CompletedTask;
            }, new TimelineReviewStore(file));
            Console.WriteLine("Saved Lese storage: remembered=true conflict=true unavailable=true");
        }
        finally { profile.Delete(recursive: true); }
    }

    private void ProbeReviewLanguage()
    {
        var original = LeseReadback();
        var receipt = reviewTask;
        var view = displayed;
        if (!original.FullReceipt || original.Current == null || view == null)
            throw new InvalidDataException("Expected a verified review before changing language");
        foreach (var language in DesktopLocalization.OfficialLocales
            .Where(item => item.BuiltIn && item.Locale != "en")
            .Select(item => item.Locale).Append("ar").Append("en"))
        {
            var revision = LeseRevision;
            locale.SetPreference(language);
            var next = LeseReadback();
            if (!next.FullReceipt || !ReferenceEquals(receipt, reviewTask)
                || !ReferenceEquals(view, displayed) || !ReferenceEquals(original.Current, next.Current))
                throw new InvalidDataException("Changing language withdrew or replaced a verified review");
            if (LeseRevision == revision || Title != Text("open") || FlowDirection != locale.FlowDirection
                || form.Children[0] is not TextBlock heading || heading.Text != Title
                || summary.Text != Text(original.Current.Assessment) || ruleResult.Text != Text("rule_passed")
                || reviewResult.Text != Text("harness_verified") || reviewResult.Text != AutomationProperties.GetName(reviewResult)
                || AutomationProperties.GetName(takeOver) != Text("take_over")
                || AutomationProperties.GetName(remember) != Text("restart_save")
                || AutomationProperties.GetName(prepare) != Text("planner_prepare")
                || left.Result.Children.OfType<TextBlock>().First().Text?.Contains(Text("consistent")) != true)
                throw new InvalidDataException("Open review kept stale labels or a stale action offer");
            CheckTimeline(view);
        }
        Console.WriteLine("Saved review language: open_window=true same_receipt=true current_labels=true");
    }

    private void ProbePreviewLanguage()
    {
        var plan = prepared;
        var content = preview.Text;
        var current = checks;
        var basis = priorChecks;
        var before = previousText.Text;
        var input = (left.Alias.Text, right.Alias.Text, right.Revision.Text, since.Text);
        previous.IsExpanded = why.IsExpanded = true;
        locale.SetPreference("zh-CN");
        if (!previous.IsExpanded || !why.IsExpanded || !planner.IsExpanded || !approve.IsEnabled
            || !ReferenceEquals(plan, prepared) || preview.Text != content || planResult.Text != plan?.Target
            || !ReferenceEquals(current, checks) || !ReferenceEquals(basis, priorChecks)
            || input != (left.Alias.Text, right.Alias.Text, right.Revision.Text, since.Text)
            || previousText.Text == before || previousText.Text?.Contains(Text("time_recorded")) != true
            || whyText.Text?.Contains(Text("review_gap_b")) != true
            || LeseReadback() is not { FullReceipt: false, Work.Pending: ["timeline.gap_b"] })
            throw new InvalidDataException("Language switch changed the review or lost its localized explanation");
        locale.SetPreference("en");
        if (previousText.Text != before) throw new InvalidDataException("Review history did not round trip");
        Console.WriteLine("Saved preview language: approval_pending=true explanation=true history=true inputs_preserved=true");
    }

    private async Task<string> ProbeCheckpointAsync(int trigger)
    {
        void CheckBlocked(string reason)
        {
            if (!restartBlocked || attached || remember.IsVisible || restore.IsVisible || forget.IsVisible
                || SavedMode && (LeseReadback() is not { Busy: false, CanContinue: false,
                    CanTakeOver: false, CanRelease: false } state || state.DisabledReason != reason
                    || state.Checkpoint != reason))
                throw new InvalidDataException("Window and Lese disagreed on a blocked checkpoint");
        }

        await restartTask;
        restart.IsExpanded = true;
        await Dispatcher.Yield(DispatcherPriority.Background);
        void Click(Button button)
        {
            if (!button.IsEffectivelyEnabled || !button.IsEffectivelyVisible)
                throw new InvalidDataException($"Cannot click {AutomationProperties.GetAutomationId(button)}");
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }

        if (trigger is 'd' or 'e' or 'x')
        {
            if (!attached) throw new InvalidDataException("No progress to edit");
            if (trigger == 'e') SelectFile(right, right.Path);
            else since.Text = trigger == 'x' ? "253402300800000" : "1797163200136";
            var valid = trigger != 'x';
            if (displayed != null || checks != null || (editedInputs != null) != valid
                || restartStatus != (valid ? "restart_draft" : "restart_incomplete")
                || SavedMode && LeseReadback().Checkpoint != (valid ? "draft" : "incomplete"))
                throw new InvalidDataException("Edit was confused with a completed review");
            return valid ? "edited" : "incomplete";
        }
        if (trigger is 'j' or 'J')
        {
            Close();
            await restartTask;
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (lifetime.IsCancellationRequested || !IsVisible || !form.IsEnabled || !restart.IsExpanded
                || restartStatus != (trigger == 'j' ? "restart_changed" : "restart_unavailable")
                || !compare.IsEnabled || since.Text != "1797163200136")
                throw new InvalidDataException("Closing on a conflict lost the edited selection");
            CheckBlocked(trigger == 'j' ? "conflict" : "unavailable");
            return "retained";
        }
        if (trigger == 'h')
        {
            // Leave an issued but uncommitted second receipt in the old
            // process. The driver can terminate it after the first commit.
            if (!attached || checks?.Done is not ["timeline.recorded"])
                throw new InvalidDataException("Expected one saved interval");
            since.Text = "1797163200152";
            var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var run = visitRow;
            visitRow = async (request, token) =>
            {
                var bytes = await run(request, token);
                if (request.Target == "timeline.gap_b")
                {
                    arrived.SetResult();
                    await Task.Delay(Timeout.InfiniteTimeSpan, token);
                }
                return bytes;
            };
            var pending = StartContinuation();
            if (await Task.WhenAny(pending, arrived.Task) != arrived.Task)
                throw new InvalidDataException("Second visit not issued");
            await restartTask;
            ExpectChecks(["timeline.recorded"], ["timeline.gap_a"], ["timeline.gap_b"], ["A", "B"], []);
            if (!attached || writing || restartNote.Text != Text("restart_saved"))
                throw new InvalidDataException("Earlier row was not saved");
            return "held";
        }
        if (trigger == 'n')
        {
            if (!attached || displayed != null || priorChecks == null)
                throw new InvalidDataException("Expected restored inputs without results");
            await StartContinuation();
            await restartTask;
            if (displayed == null || checks == null || !attached || reviewResult.IsVisible
                || checks.Pending.Length != 0 || string.IsNullOrEmpty(localWork.Text))
                throw new InvalidDataException("Restored comparison did not finish");
            CheckTimeline(displayed);
            return localWork.Text;
        }
        if (trigger == 's') Click(remember);
        if (trigger == 'l') Click(restore);
        if (trigger == 'f') Click(forget);
        await restartTask;
        if (AutomationProperties.GetName(restartNote) != restartNote.Text || writing || restartBusy)
            throw new InvalidDataException("Unconfirmed checkpoint action");
        if (restartNote.Text == Text("restart_changed"))
        {
            CheckBlocked("conflict");
            return "changed";
        }
        if (restartNote.Text == Text("restart_unavailable"))
        {
            CheckBlocked("unavailable");
            return "unavailable";
        }
        if (restartNote.Text == Text("restart_invalid")) return "invalid";
        if (trigger == 'l' && restartNote.Text == Text("restart_session")) return "session";
        if (trigger == 'l')
        {
            CheckNoReview();
            CheckPreviousCleared();
            if (!attached || displayed != null || checks != null || priorChecks == null
                || SavedMode && LeseReadback() is not { DisabledReason: "remembered", Checkpoint: "restored", Current: null,
                    Busy: false, Work: null, FullReceipt: false, CanContinue: false, CanRelease: false }
                || !string.IsNullOrEmpty(summary.Text) || !string.IsNullOrEmpty(localWork.Text)
                || timeline.IsVisible || progress.IsVisible || !resume.IsEnabled || inControl || handBack.IsVisible
                || restartNote.Text != DesktopHubCatalogs.Format(locale, "evidence.restart_loaded", Text("resume")))
                throw new InvalidDataException("Restore supplied an unverified result");
            return "loaded";
        }
        if (trigger == 'f' && !attached && !savedVersion.HasProgress) return "forgotten";
        if (trigger == 's' && attached && savedVersion.HasProgress) return "saved";
        return attached ? "attached" : savedVersion.HasProgress ? "available" : "empty";
    }
}
