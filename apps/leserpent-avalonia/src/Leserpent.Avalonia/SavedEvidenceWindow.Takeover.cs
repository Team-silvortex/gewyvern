using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;

internal sealed partial class SavedEvidenceWindow
{
    private enum ReviewOwner { Ready, Operator, Returning }
    private ReviewOwner reviewOwner;
    private object reviewEpoch = new();
    private bool inControl => reviewOwner == ReviewOwner.Operator;
    private bool HandBackPending => handBackTask is { IsCompleted: false };
    private bool ReviewDraining => picker == PickerState.Superseded
        || pendingComparison?.IsCancellationRequested == true || pendingReview?.IsCancellationRequested == true
        || pendingProtocol?.IsCancellationRequested == true;
    private bool CanReview => !ProtocolActive && reviewOwner == ReviewOwner.Ready && !busy
        && pendingReview == null && !lifetime.IsCancellationRequested && form.IsEnabled;
    private bool CanHandBack => inControl && !HandBackPending && !busy && pendingReview == null
        && !lifetime.IsCancellationRequested && form.IsEnabled;
    private bool CanCompare => !ProtocolActive && !busy && !lifetime.IsCancellationRequested && form.IsEnabled
        && (!inControl || pendingReview == null);
    private bool CanPick => pendingProtocol == null && picker == PickerState.Idle && !lifetime.IsCancellationRequested
        && form.IsEnabled && (pendingComparison == null || inControl && pendingComparison.IsCancellationRequested);

    private readonly Button takeOver = new(), handBack = new(), endTakeover = new();
    private readonly TextBlock controlStatus = Label("", LeserpentTheme.Body);
    private readonly TextBlock handBackNote = Label("", LeserpentTheme.Muted);
    private readonly TextBlock switchHint = Label("", LeserpentTheme.Muted);
    private readonly Border controlBar = new() { IsVisible = false };
    private readonly ScrollViewer reviewBody = new();
    private readonly ScrollViewer controlNotes = new() { MaxHeight = 118 };
    private Task? handBackTask;
    private bool generating;
    private bool modelMayHaveRun;

    private Control WithTakeoverBar()
    {
        void Action(Button button, string id, string key)
        {
            BindLabels(() => Caption(button, id, Text(key)));
            button.MinHeight = 38;
            button.HorizontalAlignment = HorizontalAlignment.Stretch;
            button.HorizontalContentAlignment = HorizontalAlignment.Center;
        }

        Action(takeOver, "take-over", "take_over");
        Action(handBack, "hand-back", "hand_back");
        Action(endTakeover, "end-takeover", "end_takeover");
        handBack.Background = LeserpentTheme.Accent;
        handBack.Foreground = Avalonia.Media.Brushes.Black;
        handBack.FontWeight = Avalonia.Media.FontWeight.SemiBold;
        switchHint.HorizontalAlignment = HorizontalAlignment.Right;
        switchHint.VerticalAlignment = VerticalAlignment.Center;
        Identify(controlStatus, "control-status", "");
        BindLabels(() =>
        {
            switchHint.Text = Text("keyboard");
            AutomationProperties.SetHelpText(takeOver, switchHint.Text);
            handBackNote.Text = Text("hand_back_note");
            AutomationProperties.SetHelpText(handBack, handBackNote.Text);
        });
        takeOver.Click += (_, _) => TakeOver();
        handBack.Click += async (_, e) =>
        {
            if (!CanHandBack) return;
            var task = handBackTask = OnClick(e, HandBackAsync());
            try { await task; }
            finally
            {
                // A retake can drain the row reader before this outer click
                // finishes. Only the click that still owns the slot releases it.
                if (ReferenceEquals(handBackTask, task))
                {
                    handBackTask = null;
                    if (inControl && !lifetime.IsCancellationRequested) RefreshTakeover();
                }
            }
        };
        endTakeover.Click += (_, _) =>
        {
            if (!CanHandBack) return;
            // Keep the visible checklist even if the first read was interrupted
            // and there was never an earlier comparison to continue from.
            checks?.KeepProgressVisible();
            ReleaseLesePause();
            reviewOwner = ReviewOwner.Ready;
            modelMayHaveRun = false;
            RefreshPlanner();
        };

        // Keep the decision in reach even when the user is reading the last source.
        var actions = new Grid { ColumnDefinitions = new ColumnDefinitions("*,*"), ColumnSpacing = 8 };
        // A second click at the takeover position must never dispatch a hand-back.
        takeOver.HorizontalAlignment = HorizontalAlignment.Left;
        Grid.SetColumn(handBack, 1);
        Grid.SetColumn(switchHint, 1);
        actions.Children.Add(switchHint);
        actions.Children.Add(takeOver);
        actions.Children.Add(endTakeover);
        actions.Children.Add(handBack);
        controlBar.Background = LeserpentTheme.Panel;
        controlBar.Padding = new Thickness(16, 10);
        controlNotes.Content = new StackPanel { Spacing = 4, Children = { controlStatus, handBackNote } };
        controlBar.Child = new StackPanel
        {
            Spacing = 6,
            Children = { actions, controlNotes },
        };
        DockPanel.SetDock(controlBar, Dock.Bottom);
        RefreshTakeover();
        reviewBody.Content = WithProtocolReview();
        InstallReviewNavigation(reviewBody, controlNotes);
        return new DockPanel { Children = { controlBar, reviewBody } };
    }

    private void RefreshTakeover()
    {
        RefreshProtocolControls();
        controlBar.IsVisible = !ProtocolActive && (inControl || pendingComparison != null || pendingReview != null
            || displayed != null || priorChecks != null);
        switchHint.IsVisible = takeOver.IsVisible = !inControl;
        takeOver.IsEnabled = !inControl && controlBar.IsVisible && form.IsEnabled
            && !lifetime.IsCancellationRequested;
        handBack.IsVisible = endTakeover.IsVisible = handBackNote.IsVisible = inControl;
        handBack.IsEnabled = endTakeover.IsEnabled = CanHandBack;
        var status = reviewOwner switch
        {
            ReviewOwner.Operator when lesePause => Text("script_pause"),
            ReviewOwner.Operator or ReviewOwner.Returning when ReviewDraining => Text("takeover_drain"),
            ReviewOwner.Operator => Text("in_control"),
            ReviewOwner.Returning when pendingComparison != null => Text("busy"),
            ReviewOwner.Returning when pendingReview != null => DesktopHubCatalogs.Resolve(locale, "lese.busy"),
            _ => "",
        };
        if (inControl && modelMayHaveRun) status += "\n" + Text("takeover_model");
        controlStatus.IsVisible = status.Length > 0;
        if (controlStatus.Text != status) controlNotes.ScrollToHome();
        controlStatus.Text = status;
        AutomationProperties.SetName(controlStatus, status);
    }

    private void TakeOver()
    {
        if (!takeOver.IsEffectivelyEnabled || !takeOver.IsEffectivelyVisible || inControl) return;
        reviewOwner = ReviewOwner.Operator;
        RetireVisit();
        since.Focus();
        UpdateLayout();
        cutoffField.BringIntoView();
    }

    private void RetireVisit(bool keepCompletedReceipt = false)
    {
        if (pendingProtocol != null) InvalidateProtocol();
        // A single action can span both slots (compare, then verify).
        reviewEpoch = new();
        RetireLeseRead();
        if (picker == PickerState.Waiting) picker = PickerState.Superseded;
        // Withdraw the right to commit immediately. Only each reader's finally
        // can release its slot. Keep the display and its verified prefix intact.
        if (pendingComparison is { IsCancellationRequested: false } read)
        {
            read.Cancel();
            SetSummary("");
        }
        // A failed close may leave this same view open. Retire pending
        // proposals, not the completed verification of an unchanged view.
        if (keepCompletedReceipt && pendingReview == null && FullReceipt) ClearPlanner();
        else CancelReview();
    }

    private async Task HandBackAsync()
    {
        // Reject an incomplete form before a reread retires the current
        // pause. A validation error is not a human intervention.
        if (InputError() is { } issue)
        {
            SetSummary(issue.Key);
            ShowProblem(issue.Field);
            return;
        }
        reviewOwner = ReviewOwner.Returning;
        var epoch = reviewEpoch;
        var request = new object();
        var complete = false;
        try
        {
            // Even unchanged paths can now point at different evidence. Never
            // resume a proposal, approval or provider request from the old visit.
            var read = CompareAsync(handingBack: true, reveal: request);
            var basis = priorChecks;
            if (await read is not { } next || epoch != reviewEpoch || !ReferenceEquals(basis, priorChecks)
                || !ReferenceEquals(next.Timeline, displayed) || checks is not { } current) return;
            await CheckRemainingAsync();
            complete = ReferenceEquals(current, checks) && current.Pending.Length == 0;
        }
        finally
        {
            if (reviewOwner == ReviewOwner.Returning && epoch == reviewEpoch && !lifetime.IsCancellationRequested)
            {
                reviewOwner = complete ? ReviewOwner.Ready : ReviewOwner.Operator;
                if (complete) modelMayHaveRun = false;
                RefreshPlanner();
                RevealReviewFeedback(request, complete);
            }
        }
    }
}
