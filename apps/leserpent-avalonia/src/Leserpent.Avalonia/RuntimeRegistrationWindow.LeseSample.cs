using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class RuntimeRegistrationWindow
{
    private const string SampleEndpoint = "https://registration.invalid:9443";
    private ProductRegistrationSample? ProductSample { get; init; }

    internal static RuntimeRegistrationWindow CreateProductSample(
        DesktopLocalization locale, string? runtimeIdToEdit)
    {
        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not (["--verify-desktop-lese", "--review", _] or ["--verify-desktop-lese", "--stdio"]))
            throw new InvalidOperationException("Expected an isolated registration sample.");

        var sample = new ProductRegistrationSample(runtimeIdToEdit);
        var operations = new RuntimeRegistrationWindowOperations(
            (id, _, token) =>
            {
                token.ThrowIfCancellationRequested();
                var name = id switch
                {
                    "runtime-green" => "Green",
                    "runtime-blue" => "Blue",
                    _ => throw new InvalidDataException("Unexpected sample row."),
                };
                return Task.FromResult(new RemoteRegistrationDetails(
                    new(id, name, SampleEndpoint, null, null, null, null), 7));
            },
            (intent, _, token) => sample.Review(intent, null, token),
            (intent, revision, _, token) => sample.Review(intent, revision, token),
            (reviewed, _, token) => sample.Apply(reviewed, token));
        return new RuntimeRegistrationWindow(operations, "verification-principal", locale,
            runtimeIdToEdit, closeAfterApply: true) { ProductSample = sample };
    }

    private sealed class ProductRegistrationSample(string? updateId)
    {
        internal bool ProbeStarted { get; set; }
        internal RemoteRegistrationPlan? Reviewed { get; private set; }
        internal RemoteRegistrationResult? Receipt { get; private set; }

        internal Task<RemoteRegistrationPlan> Review(
            RemoteRegistrationIntent intent, ulong? revision, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (Receipt != null || (updateId == null
                ? revision != null : revision != 7 || intent.RuntimeId != updateId))
                throw new InvalidDataException("Unexpected sample review.");
            var reviewed = new RemoteRegistrationPlan(
                $"sample-registration-{Guid.NewGuid():N}",
                revision == null ? RemoteRegistrationMode.Register : RemoteRegistrationMode.Update,
                intent, revision, plannedRevision: 8);
            Reviewed = reviewed;
            return Task.FromResult(reviewed);
        }

        internal Task<RemoteRegistrationResult> Apply(RemoteRegistrationPlan reviewed, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (Receipt != null || !ReferenceEquals(reviewed, Reviewed))
                throw new InvalidDataException("Unexpected sample submission.");
            var receipt = new RemoteRegistrationResult(
                reviewed.CommandId, reviewed.Mode, reviewed.Intent.RuntimeId, reviewed.PlannedRevision);
            Receipt = receipt;
            return Task.FromResult(receipt);
        }
    }

    // Never reachable on a client-backed dialog or from the interactive stdio sample.
    internal async Task VerifyProductInputAsync(bool submit)
    {
        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not ["--verify-desktop-lese", "--review", _]
            || ProductSample is not { ProbeStarted: false, Reviewed: null } sample
            || ownedClient != null || !closeAfterApply || !IsVisible || registrationClosed)
            throw new InvalidOperationException("Expected a fresh built-in registration sample.");
        sample.ProbeStarted = true;
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (!IsVisible || !reviewButton.IsEffectivelyEnabled || !CheckProductOwner())
            throw new InvalidOperationException("Registration sample is not ready.");
        if (mode == RemoteRegistrationMode.Update)
        {
            if (details is not { Revision: 7 } || !runtimeId.IsReadOnly || runtimeId.Text != runtimeIdToEdit)
                throw new InvalidDataException("Registration sample did not load the selected revision.");
        }
        else
        {
            runtimeId.Text = "runtime-registration-sample";
            endpoint.Text = SampleEndpoint;
        }
        runtimeName.Text = "Reviewed sample";
        // Drain deferred TextChanged events before the native review locks the fields.
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (!IsVisible || !reviewButton.IsEffectivelyEnabled || !CheckProductOwner())
            throw new InvalidOperationException("Registration sample expired before review.");
        reviewButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (plan == null || !ReferenceEquals(plan, sample.Reviewed) || plan.Mode != mode
            || plan.Intent.Name != "Reviewed sample" || plan.ExpectedRevision != details?.Revision
            || !planPanel.IsEffectivelyVisible || !runtimeName.IsReadOnly
            || !confirmation.IsEffectivelyEnabled || confirmation.IsChecked == true
            || applyButton.IsEnabled || sample.Receipt != null)
            throw new InvalidDataException("Registration sample did not require human review.");

        if (submit)
        {
            confirmation.IsChecked = true;
            if (!applyButton.IsEffectivelyEnabled)
                throw new InvalidDataException("Registration sample did not enable the reviewed action.");
            applyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        else
        {
            if (!closeButton.IsEffectivelyEnabled)
                throw new InvalidDataException("Registration sample cannot be cancelled.");
            closeButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        if (!registrationClosed)
            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (!registrationClosed || LeseApplyUncertain
            || (submit
                ? sample.Receipt is not { } receipt || !LeseCanConfirm(receipt) || LeseCanConfirm(receipt with { })
                : sample.Receipt != null || completed != null))
            throw new InvalidDataException("Registration sample returned an unexpected outcome.");
    }
}
