using System.Text;
using Avalonia;
using Avalonia.Controls;

internal sealed partial class RemoteMainWindow
{
    private Window? productRefreshPreview;

    // Offline windows are inert unless opted in. A sample must never use a live client.
    private bool ProductReadAvailable =>
        !isClosed && !lifetime.IsCancellationRequested && IsVisible && IsEffectivelyEnabled
        && startRemoteClients != LeseProductSample
        && RemoteFeedAuthorityPolicy.HasAuthoritativeSnapshot(currentState);

    private static bool ProductReadIdentifier(string value) =>
        value is { Length: > 0 and <= 128 }
        && value.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_' or '.' or ':');

    internal async Task<ProductResult> LookupProductReceiptAsync(string commandId, Func<bool> current)
    {
        if (!current()) return new("superseded");
        if (!ProductReadAvailable) return new("disabled");
        if (!ProductReadIdentifier(commandId)) return new("failed");
        var generation = currentState.SnapshotGeneration;
        var originalNotice = mutationNotice;
        bool StillCurrent() => current() && ProductReadAvailable
            && generation == currentState.SnapshotGeneration && ReferenceEquals(originalNotice, mutationNotice);

        ProductResult Finish(string? outcome = null)
        {
            if (!StillCurrent()) return new("superseded");
            var key = "instance.receipt_" + (outcome ?? "failed");
            SetMutationStatus(DesktopRemoteText.Instance(key), outcome == null ? LeserpentTheme.ErrorText
                : outcome == "present" ? LeserpentTheme.Accent : LeserpentTheme.Body);
            return outcome != null ? new("applied", outcome) : new("failed");
        }

        try
        {
            RemoteUnregistrationReceiptLookup? lookup;
            if (!startRemoteClients)
            {
                await Task.Yield();
                lookup = SampleProductReceipt(commandId);
            }
            else
            {
                using var client = new RemoteUnregistrationReceiptClient(options);
                lookup = await client.LookupAsync(commandId, principal, lifetime.Token);
            }
            if (lookup == null || !string.Equals(lookup.CommandId, commandId, StringComparison.Ordinal))
                return Finish();
            if (lookup.Receipt is not { } receipt) return Finish("missing");
            return Finish(lookup.ReplayHorizon.Classify(receipt.OperationGeneration)
                == RemoteUnregistrationGenerationState.Retained ? "present" : null);
        }
        catch (Exception)
        {
            return Finish();
        }
    }

    private RemoteUnregistrationReceiptLookup? SampleProductReceipt(string commandId)
    {
        if (sampleRemoval is { } stored && stored.CommandId == commandId)
            return new(commandId, stored.Receipt, new(2, 2, 1, 2, 3, 0));
        if (commandId is not ("recorded" or "missing")) return null;
        return new(commandId, commandId == "recorded"
            ? new RemoteUnregistrationReceipt(1, [new("sample-removed", 1)], 0, 0, 0, 1)
            : null, new RemoteUnregistrationReplayHorizon(1, 1, 1, 1, 2, 0));
    }

    internal async Task<ProductResult> ExportProductRefreshAsync(string runtimeId, Func<bool> current)
    {
        if (!current()) return new("superseded");
        if (!ProductReadAvailable || productRefreshPreview != null) return new("disabled");
        if (!ProductReadIdentifier(runtimeId)) return new("failed");
        var revision = currentState.Runtimes.FirstOrDefault(row => row.Id == runtimeId)?.Revision;
        if (revision == null) return new("disabled");
        var generation = currentState.SnapshotGeneration;
        bool StillCurrent() => current() && ProductReadAvailable
            && generation == currentState.SnapshotGeneration
            && currentState.Runtimes.Any(row => row.Id == runtimeId && row.Revision == revision);

        Window? preview = null;
        try
        {
            string source;
            if (!startRemoteClients)
            {
                await Task.Yield();
                source = SampleProductRefresh(runtimeId);
            }
            else
            {
                source = await leselangClient.ExportRefreshAsync(
                    runtimeId, capabilities: false, cancellationToken: lifetime.Token);
            }
            if (!StillCurrent() || productRefreshPreview != null) return new("superseded");
            if (!IsProductRefresh(source, runtimeId)) return new("failed");

            preview = CreateProductRefreshPreview(source);
            productRefreshPreview = preview;
            preview.Show(this);
            if (!StillCurrent() || productRefreshPreview != preview || !ProductPreviewDisplays(source))
            {
                preview.Close();
                return new("superseded");
            }
            return new("applied", "preview", Encoding.UTF8.GetByteCount(source));
        }
        catch (Exception)
        {
            preview?.Close();
            return new(StillCurrent() ? "failed" : "superseded");
        }
    }

    private static string SampleProductRefresh(string runtimeId) =>
        $"fn main() = runtime.refresh(runtime_id: \"{runtimeId}\")\n";

    // Accept only the Rust printer's single refresh call, never a matching substring.
    private static bool IsProductRefresh(string source, string runtimeId)
    {
        const string prefix = "fn main() = runtime.refresh(runtime_id: \"";
        const string suffix = "\")\n";
        return source.Length == prefix.Length + runtimeId.Length + suffix.Length
            && source.StartsWith(prefix, StringComparison.Ordinal)
            && source.AsSpan(prefix.Length, runtimeId.Length).SequenceEqual(runtimeId.AsSpan())
            && source.EndsWith(suffix, StringComparison.Ordinal)
            && Encoding.UTF8.GetByteCount(source) <= RemoteLeselangClient.MaxSourceBytes;
    }

    private Window CreateProductRefreshPreview(string source)
    {
        var control = new LeselangExportControl("product-refresh", localization: localization);
        control.ShowVerifiedSource(source, LeseProductSample);
        var window = new Window
        {
            Width = 640,
            Height = 360,
            MinWidth = 480,
            MinHeight = 280,
            WindowStartupLocation = WindowStartupLocation.CenterOwner,
            Background = LeserpentTheme.Canvas,
            Content = new Border { Padding = new Thickness(20), Child = control },
        };
        void Localize(object? sender, EventArgs args)
        {
            window.Title = DesktopRemoteOperationCatalogs.Resolve(localization, "leselang.label");
            window.FlowDirection = localization.FlowDirection;
        }
        Localize(null, EventArgs.Empty);
        localization.Changed += Localize;
        window.Closed += (_, _) =>
        {
            localization.Changed -= Localize;
            if (productRefreshPreview == window) productRefreshPreview = null;
        };
        return window;
    }

    private bool ProductPreviewDisplays(string source) =>
        productRefreshPreview is { IsVisible: true, Content: Border { Child: LeselangExportControl control } } window
        && window.Owner == this && control.DisplaysSource(window, source);

    internal bool HasProductRefreshPreview(string runtimeId) =>
        !startRemoteClients && LeseProductSample && ProductReadIdentifier(runtimeId)
        && ProductPreviewDisplays(SampleProductRefresh(runtimeId));

    internal void CloseProductRefreshPreview()
    {
        if (!startRemoteClients && LeseProductSample) productRefreshPreview?.Close();
    }
}
