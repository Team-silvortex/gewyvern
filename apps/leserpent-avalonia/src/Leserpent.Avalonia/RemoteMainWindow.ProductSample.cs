using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;

// The synthetic window never starts a client. Its health still passes through
// the same refresh coordinator and label projection as the visible button.
internal sealed partial class RemoteMainWindow
{
    private bool failSampleHealth;
    private TaskCompletionSource? heldSampleHealth;
    internal int ProductHealthChecks { get; private set; }
    internal bool ProductHealthDisplayed => LeseProductSample && authorityHealthText.IsEffectivelyVisible
        && currentAuthorityHealthState.Phase == RemoteAuthorityHealthPhase.Ready
        && authorityHealthText.Text == DesktopRemotePresentation.AuthorityHealth(currentAuthorityHealthState)
            .Resolve(localization);

    internal void EnableProductSample()
    {
        if (startRemoteClients || isClosed || IsVisible
            || Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not (["--verify-desktop-lese", "--review", _] or ["--verify-desktop-lese", "--stdio"]))
            throw new InvalidOperationException("Expected an isolated desktop sample");
        LeseProductSample = true;
        ApplyLocalization();
        // Keep all other destinations inert, including their descendants.
        // Only this fixture has a coordinator backed by the sample loader.
        // The remote IR still has no effect handler. Its per-runtime native
        // slots below are usable, backed exclusively by the sample authority.
        debuggerButton.IsEnabled = false;
        if (reconnectButton.Parent is Control status) status.IsEnabled = false;
        authorityHealthButton.Click += (_, _) => RefreshAuthorityHealth();
        orchestraButton.Click += (_, _) => OpenOrchestraWorkspace();
        registrationButton.Click += (_, _) => ObserveUiOperation(OpenRuntimeRegistrationAsync());
        ((Control)Content!).IsEnabled = true;
    }

    internal void ObserveProductHeartbeat()
    {
        if (!LeseProductSample) throw new InvalidOperationException("Expected sample window");
        ApplyState(currentState with { Detail = "Unchanged sample heartbeat" });
    }

    internal void FailSampleHealth() => failSampleHealth = true;
    internal TaskCompletionSource HoldSampleHealth() =>
        heldSampleHealth = new(TaskCreationOptions.RunContinuationsAsynchronously);

    internal void EditAndRestoreProductFilter()
    {
        if (!LeseProductSample) throw new InvalidOperationException("Expected sample window");
        var before = runtimeFilterBox.Text;
        runtimeFilterBox.Text = "edited";
        runtimeFilterBox.Text = before;
        ApplyRuntimeFilter();
    }

    private async Task<RemoteHealth> SampleProductHealthAsync(CancellationToken token)
    {
        if (!LeseProductSample || startRemoteClients) throw new InvalidOperationException("No sample");
        ProductHealthChecks++;
        if (heldSampleHealth is { } held)
        {
            heldSampleHealth = null;
            await held.Task.WaitAsync(token);
        }
        if (failSampleHealth)
        {
            failSampleHealth = false;
            throw new TimeoutException();
        }
        return new("ready", true, 1, null);
    }
}
