using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Automation.Provider;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Threading;

internal sealed partial class HubWindow
{
    private enum ClosePoint { BeforeLoad, LateSuccess, LateFailure }
    private const string SyntheticOpenError = "Synthetic Hub open failure";

    // Exercise real, previously issued automation peers. No profile, connection
    // or workspace is opened: the secondary Hub owns only a controlled loader.
    internal async Task ProbeHubLifetimeAsync(RemoteTopologySnapshot fixture)
    {
        foreach (var point in Enum.GetValues<ClosePoint>())
        {
            var entered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var reply = new TaskCompletionSource<RemoteTopologySnapshot>(
                TaskCreationOptions.RunContinuationsAsynchronously);
            var calls = 0;
            var opens = 0;
            var revisions = new List<ulong>();
            var snapshot = fixture;
            Func<Task<RemoteTopologySnapshot>> load = () => Task.FromResult(snapshot);
            var hub = new HubWindow([], true, null,
                () => { opens++; return SyntheticOpenError; }, _ => throw new InvalidOperationException(),
                (_, revision) => { revisions.Add(revision); return null; },
                (_, _, _) => throw new InvalidOperationException(),
                _ => { calls++; return load(); }, (_, _) => throw new InvalidOperationException(),
                () => { }, () => { }, () => { }, () => { }, () => { }, _ => { },
                () => opens++, () => opens++,
                DesktopLocalization.ForVerification(), SilvortexAccountSession.DisabledForVerification())
            {
                RequireProbeActivation = this.RequireProbeActivation,
            };
            try
            {
                var card = hub.topologyCards.Single();
                if (point == ClosePoint.LateFailure) load = () => throw new FormatException("Offline failure");
                hub.Show(this);
                if (point == ClosePoint.LateFailure)
                {
                    var failure = load;
                    await hub.ProbeUnexpectedRefreshAsync(card, RemoteTopologyPhase.Unavailable);
                    load = () => Task.FromResult(snapshot);
                    await hub.RefreshAllTopologiesAsync(TopologyRefreshTrigger.Operator);
                    load = failure;
                    hub.refreshAllTopologyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    await hub.ProbeUnexpectedRefreshAsync(card, RemoteTopologyPhase.Retained);
                    load = () => Task.FromResult(snapshot);
                    var retry = await hub.RefreshAllTopologiesAsync(TopologyRefreshTrigger.Operator);
                    if (retry.LiveCount != 1 || card.State.State.ConsecutiveFailures != 0)
                        throw new InvalidDataException("Retry did not recover the Hub card after a loader fault");
                    hub.VerifyHubStatus(DesktopHubPresentation.RefreshSummary(retry).Resolve(hub.localization),
                        LeserpentTheme.Accent, "after successful retry");
                }
                else await hub.AwaitStartupTopologyAsync();
                await Dispatcher.Yield(DispatcherPriority.Background);
                hub.UpdateLayout();
                IInvokeProvider Row() => Peer(card.RuntimeList.Children.OfType<Button>().First());
                if (point == ClosePoint.LateSuccess)
                {
                    await hub.ProbeShortcutScopeAsync();
                    if (calls != 1 || opens != 0 || hub.topologyRefresh.Generation != 1)
                        throw new InvalidDataException("Modified keys triggered a Hub command");
                    var old = Row();
                    load = () => throw new OperationCanceledException("Synthetic loader timeout");
                    if (await hub.RefreshTopologyAsync(card) != RemoteTopologyPhase.Retained
                        || card.State.State.Snapshot?.Revision != fixture.Revision)
                        throw new InvalidDataException("A cancelled loader did not retain the Hub snapshot");
                    old.Invoke();
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    if (revisions.Count != 0)
                        throw new InvalidDataException("A retained revision revived a detached row");
                    snapshot = fixture with { Revision = fixture.Revision + 1 };
                    load = () => Task.FromResult(snapshot);
                    if (await hub.RefreshTopologyAsync(card) != RemoteTopologyPhase.Live)
                        throw new InvalidDataException("Hub refresh could not recover from cancellation");
                    hub.UpdateLayout();
                    old.Invoke();
                    Row().Invoke();
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    if (!revisions.SequenceEqual([snapshot.Revision]))
                        throw new InvalidDataException("Hub dispatched a replaced row or lost its replacement");
                    revisions.Clear();

                    var delayed = new TaskCompletionSource<RemoteTopologySnapshot>(
                        TaskCreationOptions.RunContinuationsAsynchronously);
                    load = () => delayed.Task;
                    await hub.ProbeBusyReturnAsync(card, delayed, snapshot);

                    foreach (var (fault, cardFirst) in new[] { (true, true), (false, false), (true, false) })
                    {
                        var loading = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
                        var result = new TaskCompletionSource<RemoteTopologySnapshot>(
                            TaskCreationOptions.RunContinuationsAsynchronously);
                        load = () => { loading.TrySetResult(); return result.Task; };
                        if (!fault) snapshot = snapshot with { Revision = snapshot.Revision + 1 };
                        await hub.ProbeRefreshStatusAsync(card, loading.Task, result, snapshot, fault, cardFirst);
                        if (opens != 1) throw new InvalidDataException("Expected exactly one synthetic Hub open");
                        opens = 0;
                    }
                }

                var peers = new[] { Row(), Peer(hub.localStartButton!), Peer(hub.tutorialButton),
                    Peer(hub.languageButton) };
                load = () => { entered.TrySetResult(); return reply.Task; };
                var refresh = hub.RefreshAllTopologiesAsync(TopologyRefreshTrigger.Operator);
                if (point != ClosePoint.BeforeLoad)
                    await entered.Task.WaitAsync(TimeSpan.FromSeconds(3));
                var state = card.State.State;
                var caption = hub.refreshAllTopologyButton.Content;
                var status = hub.statusText.Text;
                hub.topologyFilterBox.Text = "pending"; // TextChanged may run after Closed.
                hub.Close();
                foreach (var peer in peers) peer.Invoke();
                await Dispatcher.Yield(DispatcherPriority.Background);
                if (opens != 0 || revisions.Count != 0 || hub.topologyFilterTimer.IsEnabled
                    || hub.topologyRefreshTimer.IsEnabled || !hub.lifetime.IsCancellationRequested)
                    throw new InvalidDataException($"Retired Hub accepted input or restarted a timer at {point}");
                if (point == ClosePoint.BeforeLoad ? entered.Task.IsCompleted : refresh.IsCompleted)
                    throw new InvalidDataException($"Incorrect loader admission or premature drain at {point}");

                if (point == ClosePoint.LateFailure) reply.SetException(new IOException("Synthetic failure"));
                else reply.SetResult(snapshot with { Revision = snapshot.Revision + 1 });
                try
                {
                    await refresh.WaitAsync(TimeSpan.FromSeconds(3));
                    throw new InvalidDataException($"Closed Hub reported refresh success at {point}");
                }
                catch (OperationCanceledException) when (refresh.IsCanceled) { }
                if (!ReferenceEquals(state, card.State.State) || hub.refreshAllTopologyButton.Content != caption
                    || hub.statusText.Text != status || hub.refreshAllPresentationOperation != null
                    || hub.topologyRefresh.IsRefreshingAll || hub.topologyRefresh.IsAuthorityRefreshing(card.DaemonId)
                    || point == ClosePoint.BeforeLoad && entered.Task.IsCompleted)
                    throw new InvalidDataException($"Hub refresh committed after close or failed to drain at {point}");
            }
            finally
            {
                if (hub.IsVisible) hub.Close();
                reply.TrySetCanceled();
            }
        }
    }

    private void VerifyHubStatus(string expected, IBrush foreground, string stage)
    {
        if (!statusText.IsEffectivelyVisible || statusText.Text != expected || statusText.Foreground != foreground
            || AutomationProperties.GetName(statusText) != HubFormat("a11y.status_value", expected))
            throw new InvalidDataException($"Unexpected Hub status or accessible name {stage}: {statusText.Text}");
    }

    private async Task ProbeRefreshStatusAsync(DaemonTopologyCard card, Task loading,
        TaskCompletionSource<RemoteTopologySnapshot> result, RemoteTopologySnapshot snapshot, bool fault, bool cardFirst)
    {
        try
        {
            var generation = topologyRefresh.Generation;
            var button = cardFirst ? card.RefreshButton : refreshAllTopologyButton;
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            var refresh = refreshAllPresentationOperation;
            await loading.WaitAsync(TimeSpan.FromSeconds(3));
            if (card.RefreshButton.IsEnabled || (cardFirst ? refresh != null
                : refresh is not { IsCompleted: false } || refreshAllTopologyButton.IsEnabled
                    || statusText.Text != HubFormat("status.refreshing_all", topologyCards.Count)))
                throw new InvalidDataException("Manual Hub refresh was not pending before open");

            card.OpenButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            VerifyHubStatus(SyntheticOpenError, LeserpentTheme.ErrorText, "before refresh completion");
            if (fault)
            {
                // A periodic observer joins after the newer error is already visible.
                ObserveTopologyOperation(RefreshAllTopologiesAsync(TopologyRefreshTrigger.Periodic));
                result.SetException(new FormatException("Late offline failure"));
                await ProbeUnexpectedRefreshAsync(card, RemoteTopologyPhase.Retained, SyntheticOpenError);
                return;
            }
            if (refresh == null) throw new InvalidDataException("Manual Hub refresh did not start");
            result.SetResult(snapshot);
            var summary = await refresh.WaitAsync(TimeSpan.FromSeconds(3));
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (summary.LiveCount != 1 || topologyRefresh.Generation != generation + 1
                || card.State.State.Snapshot?.Revision != snapshot.Revision
                || refreshAllPresentationOperation != null || topologyRefresh.IsRefreshingAll
                || topologyRefresh.IsAuthorityRefreshing(card.DaemonId)
                || !card.RefreshButton.IsEnabled || !refreshAllTopologyButton.IsEnabled
                || refreshAllTopologyButton.Content as string != localization.Text(DesktopTextKey.RefreshAll))
                throw new InvalidDataException("Manual Hub refresh did not commit and restore its controls");
            VerifyHubStatus(SyntheticOpenError, LeserpentTheme.ErrorText, "after refresh completion");
        }
        finally
        {
            result.TrySetCanceled();
        }
    }

    private async Task ProbeUnexpectedRefreshAsync(DaemonTopologyCard card, RemoteTopologyPhase phase,
        string? newerStatus = null)
    {
        var operation = AwaitStartupTopologyAsync();
        try
        {
            await operation.WaitAsync(TimeSpan.FromSeconds(3));
            throw new InvalidDataException("Unexpected Hub loader failure was swallowed");
        }
        catch (FormatException) when (operation.IsFaulted) { }
        await Dispatcher.Yield(DispatcherPriority.Background);
        var state = card.State.State;
        var summary = phase == RemoteTopologyPhase.Unavailable
            ? HubFormat("summary.unavailable", 1)
            : DesktopHubPresentation.TopologySummary(state, card.RenderedRuntimeCount, false, card.Name)
                .Resolve(localization);
        if (state.Phase != phase || state.ConsecutiveFailures != 1
            || card.Summary.Text != summary
            || !card.RefreshButton.IsEnabled || !refreshAllTopologyButton.IsEnabled)
            throw new InvalidDataException($"Failed Hub refresh did not leave loading: {state.Phase}, expected {phase}");
        VerifyHubStatus(newerStatus ?? HubText("status.refresh_unexpected"),
            LeserpentTheme.ErrorText, "after refresh failure");
    }

    private static IInvokeProvider Peer(Button button) =>
        ControlAutomationPeer.CreatePeerForElement(button) as IInvokeProvider
        ?? throw new InvalidDataException("Missing desktop button invocation peer");

    private async Task ProbeShortcutScopeAsync()
    {
        static bool Send(Control target, Key key, KeyModifiers modifiers = KeyModifiers.None)
        {
            var args = new KeyEventArgs { RoutedEvent = KeyDownEvent, Key = key, KeyModifiers = modifiers };
            target.RaiseEvent(args);
            return args.Handled;
        }

        if (Send(this, Key.F1, KeyModifiers.Shift) || Send(this, Key.F5, KeyModifiers.Control)
            || Send(this, Key.F, KeyModifiers.Meta | KeyModifiers.Alt)
            || !Send(this, Key.F, KeyModifiers.Control) || !Send(this, Key.F, KeyModifiers.Meta))
            throw new InvalidDataException("Hub keyboard shortcut modifiers were not respected");
        topologyFilterBox.Text = "    ";
        Send(topologyFilterBox, Key.Escape, KeyModifiers.Shift);
        if (topologyFilterBox.Text != "    " || !Send(topologyFilterBox, Key.Escape)
            || !IsVisible || topologyFilterBox.Text != string.Empty)
            throw new InvalidDataException("Escape closed the Hub or discarded text with a modified key");
        topologyFilterBox.Text = "no-such-row";
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (!topologyFilterTimer.IsEnabled && VisibleDaemonCardCount != 0)
            throw new InvalidDataException("A new Hub query was not scheduled");
        Send(topologyFilterBox, Key.Escape);
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (topologyFilterTimer.IsEnabled || VisibleDaemonCardCount != 1 || !IsVisible)
            throw new InvalidDataException("Clearing search left a duplicate Hub projection queued");
    }
}
