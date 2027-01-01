using System.Globalization;
using System.Security.Cryptography;
using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;

internal sealed partial class SavedEvidenceWindow
{
    private readonly Expander restart = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly TextBlock restartNote = Label("", LeserpentTheme.Muted);
    private readonly TextBlock protocolRestartNote = Label("", LeserpentTheme.ErrorText);
    private readonly Button remember = new(), restore = new(), forget = new();
    private TimelineReviewStore? reviewStore;
    private TimelineReviewStore.Version savedVersion;
    private bool attached;
    private bool restartBusy;
    private bool restartBlocked;
    private bool writing;
    private bool forgetting;
    private bool closingForReview;
    private bool unsavedEdits;
    private string restartStatus = "restart_save_note";
    private Task restartTask = Task.CompletedTask;
    private Task<(long Before, long After)>? initialInspection;
    private TimelineReview? queuedSave;
    private TimelineReview? editedInputs;

    private void AddRestart(TimelineReviewStore store)
    {
        reviewStore = store;
        restart.Header = LocalLabel(() => Text("restart_title"), LeserpentTheme.Primary);
        BindLabels(() => Identify(restart, "restart", Text("restart_title")));
        Identify(restartNote, "restart-status", "");
        // Switching back to the comparison would discard the protocol inputs and receipt.
        Identify(protocolRestartNote, "protocol-restart-status", "");
        protocolRestartNote.IsVisible = false;
        protocolPanel.Children.Add(protocolRestartNote);
        void Action(Button button, string name, Action click)
        {
            button.Content = LocalLabel(() => Text($"restart_{name}"), LeserpentTheme.Primary);
            button.Margin = new Thickness(0, 0, 8, 4);
            BindLabels(() => Identify(button, $"restart-{name}", Text($"restart_{name}")));
            button.Click += (_, e) =>
            {
                if (!button.IsVisible || !button.IsEnabled || lifetime.IsCancellationRequested) return;
                click();
                OnClick(e, restartTask);
            };
        }
        Action(remember, "save", () =>
        {
            attached = true;
            SaveConfirmedProgress();
        });
        Action(restore, "load", () => restartTask = RestoreSlotAsync());
        Action(forget, "forget", () => restartTask = ForgetSlotAsync());
        restart.Content = new StackPanel
        {
            Spacing = 8,
            Children = { restartNote, new WrapPanel { Children = { remember, restore, forget } } },
        };
        form.Children.Add(restart);
        restart.IsVisible = false;
        Opened += (_, _) => restartTask = initialInspection = InspectSlotAsync();
        Closing += async (_, args) =>
        {
            if (args.Cancel || !NeedsCheckpointBeforeClose) return;
            args.Cancel = true;
            if (await PrepareCheckpointCloseAsync()) Close();
        };
    }

    internal bool NeedsCheckpointBeforeClose => !lifetime.IsCancellationRequested
        && (closingForReview || writing || forgetting || editedInputs != null || restartBlocked && unsavedEdits);

    // A window close and a whole-app quit share the same decision. Wait for
    // local writes, never for an unconfirmed read, proposal or verification.
    internal async Task<bool> PrepareCheckpointCloseAsync()
    {
        if (closingForReview || lifetime.IsCancellationRequested) return false;
        if (restartBlocked && unsavedEdits)
        {
            // The write failed before Close arrived. Warn once without retrying.
            unsavedEdits = false;
            RevealRestartFailure();
            return false;
        }
        closingForReview = true;
        form.IsEnabled = false;
        if (reviewOwner == ReviewOwner.Returning || pendingComparison != null
            || pendingReview != null || offered != null || prepared != null)
            reviewOwner = ReviewOwner.Operator;
        RetireVisit(keepCompletedReceipt: true);
        if (attached && !forgetting && editedInputs != null) QueueSave(editedInputs);
        await Task.Yield(); // Never re-enter Close from inside its own notification.
        await restartTask;
        closingForReview = false;
        if (lifetime.IsCancellationRequested) return false;
        // A sibling or another shutdown listener may still veto the quit.
        form.IsEnabled = true;
        RefreshPlanner();
        if (restartBlocked) RevealRestartFailure();
        return !restartBlocked;
    }

    private void RevealRestartFailure()
    {
        restart.IsExpanded = true;
        UpdateLayout();
        (ProtocolActive ? protocolRestartNote : restartNote).BringIntoView();
    }

    private void RefreshRestart()
    {
        if (reviewStore == null) return;
        LeseRevision++;
        restartNote.Text = restartBusy && savedVersion.HasProgress
            ? Text(forgetting ? "restart_forget" : "restart_load") + "\u2026"
            : restartStatus switch
        {
            "restart_loaded" when pendingComparison is { IsCancellationRequested: false } => Text("busy"),
            "restart_loaded" when ReviewDraining => Text("takeover_drain"),
            "restart_loaded" => DesktopHubCatalogs.Format(locale, "evidence.restart_loaded",
                Text(inControl ? "hand_back" : "resume")),
            "restart_forgotten" => $"{Text(restartStatus)}\n{Text("restart_save_note")}",
            _ => Text(restartStatus),
        };
        AutomationProperties.SetName(restartNote, restartNote.Text);
        protocolRestartNote.IsVisible = ProtocolActive && restartBlocked;
        AutomationProperties.SetLiveSetting(protocolRestartNote, protocolRestartNote.IsVisible
            ? AutomationLiveSetting.Polite : AutomationLiveSetting.Off);
        protocolRestartNote.Text = protocolRestartNote.IsVisible ? $"{Text("open")}\n{restartNote.Text}" : "";
        AutomationProperties.SetName(protocolRestartNote, protocolRestartNote.Text);
        var free = !busy && pendingReview == null && !restartBusy && !writing
            && !restartBlocked && !lifetime.IsCancellationRequested && offered == null && prepared == null;
        remember.IsVisible = !savedVersion.HasProgress && !restartBlocked && !attached;
        remember.IsEnabled = free && checks != null;
        restore.IsVisible = savedVersion.HasProgress && !attached && !restartBlocked
            && restartStatus != "restart_invalid";
        restore.IsEnabled = free && restartStatus != "restart_session";
        forget.IsVisible = savedVersion.HasProgress && !restartBlocked;
        forget.IsEnabled = free;
    }

    private void RestartMessage(string key)
    {
        restartStatus = key;
        restart.IsVisible = true;
        if (key is "restart_changed" or "restart_unavailable" or "restart_invalid" or "restart_session"
            or "restart_incomplete")
            restart.IsExpanded = true;
        RefreshRestart();
    }

    private void DetachReview()
    {
        if (!attached) return;
        attached = false;
        unsavedEdits = false;
        // The active write still owns the slot. No queued snapshot should
        // start after the person has detached from this review.
        editedInputs = queuedSave = null;
        RestartMessage(writing ? "restart_writing" :
            savedVersion.HasProgress ? "restart_available" : "restart_save_note");
    }

    private void StopSaving(Exception error)
    {
        unsavedEdits = !closingForReview && (unsavedEdits || queuedSave != null);
        queuedSave = null;
        editedInputs = null;
        attached = false;
        restartBlocked = true;
        RestartMessage(error is TimelineReviewStore.Changed ? "restart_changed" : "restart_unavailable");
    }

    private static bool LocalFailure(Exception error) => StartupFailure.IsExpected(error)
        || error is JsonException or NotSupportedException or TimelineReviewStore.Changed;

    // Only this synchronous projection belongs to opening the window. Edits
    // while the read is outstanding or after it completes retire the offer.
    private async Task<(long Before, long After)> InspectSlotAsync()
    {
        restartBusy = true;
        RefreshPlanner();
        long before;
        try
        {
            var version = await Task.Run(reviewStore!.Inspect);
            if (lifetime.IsCancellationRequested) return default;
            before = LeseRevision;
            savedVersion = version;
            if (savedVersion.HasProgress && !busy && !form.IsKeyboardFocusWithin && displayed == null)
                form.Children.Move(form.Children.IndexOf(restart), 1);
            restart.IsExpanded = savedVersion.HasProgress;
            RestartMessage(savedVersion.HasProgress ? "restart_available" : "restart_save_note");
        }
        catch (Exception error) when (LocalFailure(error))
        {
            if (lifetime.IsCancellationRequested) return default;
            before = LeseRevision;
            StopSaving(error);
        }
        finally
        {
            restartBusy = false;
            if (!lifetime.IsCancellationRequested) RefreshPlanner();
        }
        return (before, LeseRevision);
    }

    private async Task RestoreSlotAsync()
    {
        restartBusy = true;
        form.IsEnabled = false;
        RefreshPlanner();
        try
        {
            var version = savedVersion;
            var record = await Task.Run(() => reviewStore!.Load(version));
            if (lifetime.IsCancellationRequested) return;
            if (!RestoreSelections(record))
            {
                RestartMessage("restart_session");
                return;
            }
            attached = true;
            RestartMessage("restart_loaded");
        }
        catch (Exception error) when (error is InvalidDataException or CryptographicException or JsonException)
        {
            if (!lifetime.IsCancellationRequested) RestartMessage("restart_invalid");
        }
        catch (Exception error) when (LocalFailure(error))
        {
            if (!lifetime.IsCancellationRequested) StopSaving(error);
        }
        finally
        {
            restartBusy = false;
            if (!lifetime.IsCancellationRequested)
            {
                form.IsEnabled = true;
                RefreshPlanner();
            }
        }
    }

    private async Task ForgetSlotAsync()
    {
        forgetting = true;
        restartBusy = true;
        form.IsEnabled = false;
        RefreshPlanner();
        try
        {
            var version = savedVersion;
            var empty = await Task.Run(() => reviewStore!.Forget(version));
            if (lifetime.IsCancellationRequested) return;
            savedVersion = empty;
            if (attached)
            {
                attached = false;
                unsavedEdits = false;
                editedInputs = null;
                ClearPrevious();
            }
            RestartMessage("restart_forgotten");
        }
        catch (Exception error) when (LocalFailure(error)) { StopSaving(error); }
        finally
        {
            forgetting = false;
            restartBusy = false;
            if (!closingForReview && !lifetime.IsCancellationRequested) form.IsEnabled = true;
            RefreshPlanner();
        }
    }

    private void UpdateDraft()
    {
        if (!attached || lifetime.IsCancellationRequested) return;
        // Queueing a comparison consumes editedInputs but does not save it.
        unsavedEdits = true;
        // Keep keystrokes in memory. A clean close can checkpoint complete
        // selections without crediting the edit as a verified comparison.
        try
        {
            var basis = priorChecks?.ForSelections(left.Selection, right.Selection) ?? new(null, null, []);
            var snapshot = SnapshotReview(basis);
            snapshot.Validate();
            editedInputs = snapshot;
            RestartMessage("restart_draft");
        }
        catch (Exception error) when (LocalFailure(error))
        {
            editedInputs = null;
            RestartMessage("restart_incomplete");
        }
    }

    private void QueueSave(TimelineReview snapshot)
    {
        editedInputs = null;
        queuedSave = snapshot;
        RestartMessage("restart_writing");
        if (!writing) restartTask = DrainSavesAsync();
    }

    private void SaveConfirmedProgress()
    {
        if (!attached || checks == null || lifetime.IsCancellationRequested) return;
        try
        {
            // Capture only committed UI state here. Never inspect controls on the I/O thread.
            QueueSave(SnapshotReview(checks.Anchor().Basis));
        }
        catch (Exception error) when (LocalFailure(error)) { StopSaving(error); }
    }

    private async Task DrainSavesAsync()
    {
        writing = true;
        RefreshRestart();
        RefreshProtocolControls();
        try
        {
            // At most one active write and one more recent complete snapshot.
            while (queuedSave is { } snapshot)
            {
                queuedSave = null;
                var expected = savedVersion;
                savedVersion = await Task.Run(() => reviewStore!.Save(expected, snapshot));
            }
            if (restartStatus == "restart_writing" || !attached)
            {
                unsavedEdits = false;
                RestartMessage(attached ? "restart_saved" : "restart_available");
            }
        }
        catch (Exception error) when (LocalFailure(error)) { StopSaving(error); }
        finally
        {
            writing = false;
            RefreshRestart();
            RefreshProtocolControls();
        }
    }

    private TimelineReview SnapshotReview(TimelineBasis basis)
    {
        var online = live.IsChecked == true;
        var bound = !online && verifyRecords.IsChecked == true;
        static string? Full(string? path) => path == null ? null : Path.GetFullPath(path);
        ReviewSelection Selection(Side side)
        {
            if (!online)
                return new(Full(side.Path), side.Alias.Text?.Trim(), bound ? Full(side.RecordPath) : null,
                    bound ? side.Revision.Text?.Trim() : null, null);
            if (side.Choices.SelectedItem is not HubCaptureChoice choice
                || !ReferenceEquals(choice.Group, side.Daemons.SelectedItem))
                throw new InvalidDataException("Missing current selection");
            return new(null, null, null, null, ReviewSelection.LiveKey(choice));
        }
        return new(1, online, bound, Selection(left), Selection(right),
            ReadCutoff(), Full(rulePath), basis);
    }

    private bool RestoreSelections(TimelineReview record)
    {
        // Resolve both live references against this Hub before changing either side.
        HubCaptureGroup? Find(Side side, string? key) => side.Daemons.Items.OfType<HubCaptureGroup>()
            .Where(group => group.Runtimes.Any(item => item.Revision > 0
                && ReviewSelection.LiveKey(group.DaemonId, item.Id, item.Revision) == key)).SingleOrDefault();
        var first = record.Live ? Find(left, record.A.Instance) : null;
        var second = record.Live ? Find(right, record.B.Instance) : null;
        if (record.Live && (first == null || second == null)) return false;

        void Select(Side side, ReviewSelection source, HubCaptureGroup? group)
        {
            side.Replace();
            if (group != null)
            {
                side.Daemons.SelectedItem = group;
                side.Choices.SelectedItem = side.Choices.Items.OfType<HubCaptureChoice>()
                    .Single(choice => ReviewSelection.LiveKey(choice) == source.Instance);
                return;
            }
            side.Alias.Text = source.Alias;
            side.Revision.Text = source.Revision ?? "";
            SelectFile(side, source.File);
            SelectRecord(side, source.Record);
        }

        InvalidateComparison(inputChanged: false);
        ClearPrevious();
        live.IsChecked = record.Live;
        verifyRecords.IsChecked = record.Bound;
        Select(left, record.A, first);
        Select(right, record.B, second);
        SelectRule(record.Rule);
        since.Text = record.Cutoff?.ToString(CultureInfo.InvariantCulture) ?? "";
        priorChecks = new(left.Selection, right.Selection, record.Progress);
        RefreshPlanner();
        return true;
    }
}
