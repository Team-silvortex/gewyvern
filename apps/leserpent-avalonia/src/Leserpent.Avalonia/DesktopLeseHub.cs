using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class HubWindow
{
    private LeseArrival? leseWizard;
    internal readonly record struct LeseHubOffer(long AccountRevision, ulong RefreshGeneration,
        bool RefreshAllEnabled, (Button Button, RemoteTopologyState State)? SingleRefresh);

    internal LeseHubOffer LeseOffer() => new(accountControl.LeseRevision, topologyRefresh.Generation,
        CanInvoke(refreshAllTopologyButton) && !topologyRefresh.IsRefreshingAll, LeseSingleRefresh);

    internal DesktopLeseDestination? LeseWizardDestination(IClassicDesktopStyleApplicationLifetime desktop) =>
        leseWizard?.Read(desktop);

    private Button? WizardButton(string action) => action switch
        {
            "hub-add-daemon" => addButton,
            "hub-deploy-daemon" => deployButton,
            "hub-retire-daemon" when LeseAdvanced => retireDaemonButton,
            "hub-provision-runtime" when LeseAdvanced => provisionButton,
            "hub-retire-runtime" when LeseAdvanced => retireButton,
            _ => null,
        };

    internal async Task<string> LeseOpenWizardAsync(IClassicDesktopStyleApplicationLifetime desktop, string action)
    {
        var button = WizardButton(action);
        if (button == null || !CanInvoke(button) || leseWizard != null) return "disabled";

        // Only a newly opened, owned manual form is a successful navigation.
        // A startup error, an old hidden form or a click alone is not one.
        var before = desktop.Windows.ToArray();
        var revision = LeseWindowRevision;
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        var opened = desktop.Windows.Where(window => window.IsVisible && !before.Contains(window)).ToArray();
        if (opened is [StartupErrorWindow]) return "failed";
        if (opened is not [var wizard] || wizard.Owner != this || LeseWindowRevision != revision + 1
            || !(action switch
            {
                "hub-add-daemon" => wizard is DesktopConnectionWindow,
                "hub-deploy-daemon" => wizard is BootstrapDeploymentWindow,
                "hub-retire-daemon" => wizard is DaemonRetirementWindow,
                "hub-provision-runtime" => wizard is GewyvernProvisioningWindow,
                "hub-retire-runtime" => wizard is GewyvernRetirementWindow,
                _ => false,
            })) return "unknown";

        var arrival = new LeseArrival("w" + Guid.NewGuid().ToString("N"), "manual-wizard", wizard);
        leseWizard = arrival;
        wizard.Closed += (_, _) => { if (leseWizard == arrival) leseWizard = null; };
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        return desktop.MainWindow == this && IsVisible && !lifetime.IsCancellationRequested
            && LeseWindowRevision == revision + 1 && wizard.Owner == this && wizard.IsEffectivelyEnabled
            && wizard.WindowState != WindowState.Minimized && LeseWizardDestination(desktop)?.State == "open"
            ? "applied" : "superseded";
    }

    // The nullary operation has no authority to pick one of several cards.
    internal (Button Button, RemoteTopologyState State)? LeseSingleRefresh =>
        LeseProjectionReady && topologyCards.Where(card => card.Root.IsEffectivelyVisible).ToArray() is [var card]
            ? (card.RefreshButton, card.State.State) : null;

    internal string LeseRefresh((Button Button, RemoteTopologyState State)? offered)
    {
        if (offered is not { } target) return "disabled";
        if (LeseSingleRefresh is not { } current || target.Button != current.Button
            || !ReferenceEquals(target.State, current.State)) return "stale";
        var card = topologyCards.Single(item => item.RefreshButton == target.Button);
        if (!CanInvoke(target.Button) || topologyRefresh.IsRefreshingAll
            || topologyRefresh.IsAuthorityRefreshing(card.DaemonId)) return "disabled";
        target.Button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return topologyRefresh.IsAuthorityRefreshing(card.DaemonId) ? "requested" : "unknown";
    }

    internal string LeseRefreshAll()
    {
        if (!CanInvoke(refreshAllTopologyButton) || topologyRefresh.IsRefreshingAll) return "disabled";
        var previous = topologyRefresh.Generation;
        refreshAllTopologyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return topologyRefresh.Generation == previous + 1 && refreshAllPresentationOperation != null
            ? "requested" : "unknown";
    }

    internal string? LeseRequestLabel(string action)
    {
        if (lifetime.IsCancellationRequested || !IsVisible || !IsEffectivelyEnabled
            || WindowState == WindowState.Minimized) return null;
        if (action != "hub-close") return accountControl.LeseLabel(this, action);
        // Escape belongs to the filter while it contains text.
        return LeseFilterLength == 0 ? $"{localization.Text(DesktopTextKey.Close)}: {Title}" : null;
    }

    internal string LeseConfirmedRequest(string action, long accountRevision)
    {
        if (action != "hub-close") return accountControl.LeseRequest(this, action, accountRevision);
        Close();
        return lifetime.IsCancellationRequested && !IsVisible ? "applied" : "closing";
    }
}
