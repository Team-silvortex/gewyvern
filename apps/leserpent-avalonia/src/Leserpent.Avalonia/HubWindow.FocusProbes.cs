using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Threading;

internal sealed partial class HubWindow
{
    private enum LessonReturn { Replaced, Removed, ScrollThenPeerRefresh, ScrollThenRefresh }

    internal bool RequireProbeActivation { get; init; }

    // Opened and logical focus can both precede native activation. Only wait
    // at scenario boundaries; never refocus a control to make a check pass.
    internal async Task AwaitProbeActivationAsync(string stage)
    {
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void Check(object? sender, EventArgs args)
        {
            if (!IsVisible) ready.TrySetException(new InvalidDataException($"Hub closed during {stage}"));
            else if (IsActive) ready.TrySetResult();
        }
        Activated += Check;
        Closed += Check;
        try
        {
            if (IsVisible && !IsActive) Activate();
            Check(this, EventArgs.Empty);
            await ready.Task.WaitAsync(TimeSpan.FromSeconds(3));
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (!IsActive) throw new InvalidDataException($"Hub lost activation during {stage}");
        }
        catch (TimeoutException)
        {
            throw new InvalidDataException($"Hub did not receive native activation during {stage}");
        }
        finally
        {
            Activated -= Check;
            Closed -= Check;
        }
    }

    internal async Task ProbeRefreshActionsAsync()
    {
        var local = topologyCards[0];
        var remote = topologyCards[^1];
        var button = remote.RefreshButton;
        var actions = new[] { refreshAllTopologyButton, local.RefreshButton, button };
        foreach (var action in actions)
        {
            action.Focus(NavigationMethod.Tab);
            VerifyHubFocus(action, "before periodic refresh");
            var refresh = RefreshAllTopologiesAsync(TopologyRefreshTrigger.Periodic);
            if (action.IsEnabled || refresh.IsCompleted)
                throw new InvalidDataException("Expected a pending refresh on the selected Hub command");
            VerifyBusySlot(action);
            await refresh;
            VerifyHubFocus(action, "after periodic refresh");
        }

        foreach (var term in new[] { "", "runtime" })
        {
            topologyFilterBox.Text = term;
            ApplyTopologyFilter();
            await Dispatcher.Yield(DispatcherPriority.Background);
            foreach (var action in actions)
                foreach (var modifiers in new[] { KeyModifiers.None, KeyModifiers.Shift })
                    await ProbeBusyTabAsync(action, modifiers);
        }
        ClearTopologyFilter();
        await Dispatcher.Yield(DispatcherPriority.Background);
        button.Focus(NavigationMethod.Tab);
        VerifyHubFocus(button, "before reading during refresh");
        var transitions = new List<bool>();
        if (updateRule != null) throw new InvalidDataException("Unexpected active observer");
        updateRule = () => transitions.Add(button.IsEnabled);
        try
        {
            var reading = RefreshTopologyAsync(remote);
            DesktopReadingWindowProbe.Press(this, Key.PageUp);
            await reading;
        }
        finally
        {
            updateRule = null;
        }
        if (transitions is not [false, true])
            throw new InvalidDataException("The Hub observer missed the restored refresh command");
        VerifyHubFocus(body, "page up during refresh");
        button.Focus(NavigationMethod.Tab);
        var pending = RefreshTopologyAsync(remote);
        FocusTopologyFilter();
        await pending;
        VerifyHubFocus(topologyFilterBox, "user selection during refresh");

        // A peer update must not replace this row, but a pending search
        // must project all cards even when one refresh finishes first.
        var row = remote.RuntimeList.Children.OfType<Button>().First();
        row.Focus(NavigationMethod.Tab);
        await RefreshTopologyAsync(local);
        VerifyHubFocus(row, "peer card refreshed");
        button.Focus(NavigationMethod.Tab);
        VerifyHubFocus(button, "before hiding command with filter");
        topologyFilterBox.Text = "alpha.example";
        await RefreshTopologyAsync(local);
        if (VisibleDaemonCardCount != 1 || remote.Root.IsVisible)
            throw new InvalidDataException("Single-card update skipped a pending Hub filter");
        VerifyHubFocus(topologyFilterBox, "command hidden by filter");
        ClearTopologyFilter();
        UpdateLayout();

        foreach (var scenario in Enum.GetValues<LessonReturn>())
            await ProbeLessonReturnAsync(remote, scenario);
    }

    private void VerifyBusySlot(Button button)
    {
        if (button.Parent is not RefreshSlot slot || slot.IsTabStop || button.IsEnabled)
            throw new InvalidDataException("Refresh did not leave a non-interactive focus target");
        VerifyHubFocus(slot, "busy refresh");
        DesktopReadingWindowProbe.VerifyFocus(slot);
        if (ControlAutomationPeer.CreatePeerForElement(slot)?.GetName() != AutomationProperties.GetName(button))
            throw new InvalidDataException("Refresh lost its accessible name while waiting");
    }

    private async Task ProbeBusyTabAsync(Button button, KeyModifiers modifiers)
    {
        button.Focus(NavigationMethod.Tab);
        VerifyHubFocus(button, $"before idle Tab ({modifiers})");
        DesktopReadingWindowProbe.Press(this, Key.Tab, modifiers);
        if (FocusManager?.GetFocusedElement() is not Control neighbor || neighbor == button || neighbor is RefreshSlot)
            throw new InvalidDataException("Unexpected idle Tab order in Hub");
        button.Focus(NavigationMethod.Tab);
        VerifyHubFocus(button, $"before busy Tab ({modifiers})");
        var pending = RefreshAllTopologiesAsync(TopologyRefreshTrigger.Periodic);
        VerifyBusySlot(button);
        DesktopReadingWindowProbe.Press(this, Key.Tab, modifiers);
        VerifyHubFocus(neighbor, $"busy Tab ({modifiers})");
        await pending;
        VerifyHubFocus(neighbor, $"Tab after refresh ({modifiers})");
    }

    private async Task ProbeLessonReturnAsync(DaemonTopologyCard card, LessonReturn scenario)
    {
        var row = card.RuntimeList.Children.OfType<Button>().First();
        row.Focus(NavigationMethod.Tab);
        VerifyHubFocus(row, $"before lesson ({scenario})");
        var lesson = new DesktopTutorialWindow(localization);
        try
        {
            lesson.Show(this);
            var step = lesson.Lesson.CurrentStepButton;
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(lesson, step);
            var scroll = scenario is LessonReturn.ScrollThenPeerRefresh or LessonReturn.ScrollThenRefresh;
            if (scroll)
            {
                body.ScrollToHome();
                UpdateLayout();
                if (FullyVisible(row)) throw new InvalidDataException("Expected the old row outside the viewport");
            }
            if (scenario == LessonReturn.Removed)
            {
                topologyFilterBox.Text = "alpha.example";
                await RefreshTopologyAsync(card);
                if (card.Root.IsVisible) throw new InvalidDataException("Expected the old card to be filtered out");
                topologyFilterBox.Text = "";
            }
            var peer = scenario == LessonReturn.ScrollThenPeerRefresh;
            await RefreshTopologyAsync(peer ? topologyCards[0] : card);
            var current = card.RuntimeList.Children.OfType<Button>().Single(b => Equals(b.Tag, row.Tag));
            if (ReferenceEquals(row, current) != peer || !step.IsFocused)
                throw new InvalidDataException($"Incorrect row lifetime or interrupted lesson: {scenario}");
            lesson.Close();
            await VerifyHubReturnAsync(scroll ? body : scenario == LessonReturn.Removed ? topologyFilterBox : current);
            if (scroll && body.Offset.Y != 0)
                throw new InvalidDataException($"Hub jumped back to an offscreen row: {scenario}");
        }
        finally
        {
            if (lesson.IsVisible) lesson.Close();
        }
    }

    internal void ProbeOpenActionFocus()
    {
        var remote = ProbeEntry($"hub-open-{topologyCards[^1].DaemonId}");
        remote.Focus(NavigationMethod.Tab);
        VerifyHubFocus(remote, "before opening daemon");
        DesktopReadingWindowProbe.Press(this, Key.Enter);
        if (statusText.Text != "verification only" || !FullyVisible(statusText)
            || statusText.Foreground != LeserpentTheme.ErrorText)
            throw new InvalidDataException("Synthetic open failure did not reach the Hub status");
        VerifyHubFocus(remote, "failed open");

        var fault = new FormatException("Synthetic open fault");
        try
        {
            OpenDaemon(() => throw fault, remote, null);
            throw new InvalidDataException("Unexpected open fault was swallowed");
        }
        catch (FormatException error) when (error == fault) { }
        VerifyHubFocus(remote, "faulted open");
        localStartButton!.Focus(NavigationMethod.Tab);
        ProbeGettingStartedEntry();
        VerifyHubFocus(localStartButton, "completed open");
        var compare = ProbeEntry("hub-compare-saved");
        DesktopReadingWindowProbe.TabTo(compare);
        DesktopReadingWindowProbe.TabTo(tutorialButton);
        DesktopReadingWindowProbe.TabTo(compare, reverse: true);
        DesktopReadingWindowProbe.TabTo(localStartButton, reverse: true);
    }

    private async Task ProbeBusyReturnAsync(DaemonTopologyCard card,
        TaskCompletionSource<RemoteTopologySnapshot> reply, RemoteTopologySnapshot snapshot)
    {
        if (RequireProbeActivation) await AwaitProbeActivationAsync("secondary Hub setup");
        card.RefreshButton.Focus(NavigationMethod.Tab);
        VerifyHubFocus(card.RefreshButton, "before controlled lesson");
        var lesson = new DesktopTutorialWindow(localization);
        try
        {
            lesson.Show(this);
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(lesson, lesson.Lesson.CurrentStepButton);
            var refresh = RefreshTopologyAsync(card);
            lesson.Close();
            await VerifyHubReturnAsync((RefreshSlot)card.RefreshButton.Parent!);
            if (refresh.IsCompleted || card.RefreshButton.IsEnabled)
                throw new InvalidDataException("The controlled Hub loader was not still pending");
            reply.SetResult(snapshot);
            await refresh;
            VerifyHubFocus(card.RefreshButton, "after controlled refresh");
        }
        finally
        {
            reply.TrySetCanceled();
            if (lesson.IsVisible) lesson.Close();
        }
    }

    private async Task VerifyHubReturnAsync(Control expected)
    {
        // Returning to the Hub may require a user activation, especially
        // when another application is in front. Never focus the target here.
        if (RequireProbeActivation) await AwaitProbeActivationAsync("return to owner");
        else Activate();
        await DesktopReadingWindowProbe.AwaitInitialFocusAsync(this, expected);
        await Dispatcher.Yield(DispatcherPriority.Background);
        VerifyHubFocus(expected, "return from lesson");
    }

    private void VerifyHubFocus(Control expected, string context)
    {
        UpdateLayout();
        if (expected.IsFocused && FullyVisible(expected) && expected.IsEffectivelyEnabled
            && (!RequireProbeActivation || IsActive)) return;
        static string Name(Control? control) => control == null ? "none" :
            AutomationProperties.GetAutomationId(control) ?? control.GetType().Name;
        throw new InvalidDataException($"Hub {context}: expected visible focus on {Name(expected)}, "
            + $"got {Name(FocusManager?.GetFocusedElement() as Control)}; active={IsActive}, "
            + $"enabled={expected.IsEffectivelyEnabled}, visible={FullyVisible(expected)}, "
            + $"pending={Name(pendingHubFocus)}, last={Name(lastHubTarget)}");
    }
}
