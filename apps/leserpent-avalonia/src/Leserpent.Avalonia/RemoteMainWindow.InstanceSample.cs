using Avalonia;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class RemoteMainWindow
{
    private RemoteFeedState? singleInstanceSample;
    internal int SampleInstanceCalls { get; private set; }
    internal string? SampleSessionOwner { get; private set; }
    internal string? SampleRemovalOwner { get; private set; }
    internal bool SamplePlanChanged { get; set; }
    internal bool SampleReplyUnrelated { get; set; }
    internal bool SampleDeferRemoval { get; set; }
    private RemoteInstanceRemovalReceipt? sampleRemoval;
    internal string SampleDisplayedCommand => SampleRemovalDisplayed && sampleRemoval is { } stored
        && mutationStatusText.Text!.Contains(stored.CommandId, StringComparison.Ordinal)
        ? stored.CommandId : throw new InvalidDataException("Missing removal command on the actual status bar");
    internal bool SampleRegistrationDisplayed(bool update) => LeseProductSample && mutationStatusBar.IsVisible
        && mutationStatusText.Text?.Contains(DesktopRegistrationCatalogs.Resolve(localization,
            update ? "action.apply.update" : "action.apply.register"), StringComparison.Ordinal) == true;
    internal bool SampleRemovalDisplayed => mutationNotice?.Key == "instance.removed"
        && mutationStatusBar.IsVisible && mutationStatusText.Text?.Contains("runtime-blue") == true;

    internal bool SampleReceiptDisplayed(string outcome) => LeseProductSample
        && mutationStatusBar.IsEffectivelyVisible && mutationNotice?.Key == "instance.receipt_" + outcome
        && mutationStatusText.Text == DesktopHubCatalogs.Resolve(localization, mutationNotice.Key);

    private void RequireInstanceSample()
    {
        if (!LeseProductSample || startRemoteClients || isClosed)
            throw new InvalidOperationException("Expected the offline instance surface");
    }

    internal void SetInstancePair(bool show)
    {
        RequireInstanceSample();
        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not ["--verify-desktop-lese", "--review", _])
            throw new InvalidOperationException("Only the native fixture can change the instance list.");
        if (!show)
        {
            ApplyLeseFeed(singleInstanceSample ?? throw new InvalidOperationException("Missing sample fleet"));
            singleInstanceSample = null;
            return;
        }
        singleInstanceSample = currentState;
        var twins = new[] { "green", "blue" }.Select(id => new RemoteRuntimeProjection
        {
            Id = "runtime-" + id, Name = "One display name", Revision = 7,
            RefreshStatus = RefreshStatus.Ready, Tags = new RuntimeTags { Environment = "sample" },
            Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
        }).ToArray();
        ApplyLeseFeed(currentState with { Runtimes = twins, SnapshotGeneration = currentState.SnapshotGeneration + 1 });
    }

    internal bool SamplePanelShows(string id, string key) =>
        LeseProductSample && instancePanels.TryGetValue(id, out var panel) && IsMounted(panel)
        && panel.Feedback == key && panel.Bounds is { Width: > 0, Height: > 0 };

    internal async Task OpenSampleSessionPromptAsync(string id)
    {
        RequireInstanceSample();
        if (!renderer.RevealRuntimeCard(id)) throw new InvalidDataException("Missing manual instance");
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (!instancePanels.TryGetValue(id, out var panel) || !IsMounted(panel))
            throw new InvalidDataException("Manual panel is not mounted");
        var button = panel.Buttons.Single(b =>
            Avalonia.Automation.AutomationProperties.GetAutomationId(b) == $"instance:{id}:rust-web-console");
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
    }

    internal async Task VerifyInstanceLayoutsAsync()
    {
        RequireInstanceSample();
        var original = (Width, Height, localization.Preference);
        var count = 0;
        var rowsChecked = 0;
        var shortest = double.MaxValue;
        try
        {
            foreach (var (width, height) in new[] { (MinWidth, MinHeight), (1080d, 760d) })
            {
                Width = width;
                Height = height;
                for (var i = 0; i < 50 && (Math.Abs(ClientSize.Width - width) > 1
                    || Math.Abs(ClientSize.Height - height) > 1); i++) await Task.Delay(20);
                if (Math.Abs(ClientSize.Width - width) > 1 || Math.Abs(ClientSize.Height - height) > 1)
                    throw new InvalidOperationException($"Unverified native window dimensions: {ClientSize}");
                foreach (var language in DesktopLocalization.OfficialLocales.Where(l => l.BuiltIn))
                {
                    localization.SetPreference(language.Locale);
                    await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
                    var sampleLabel = DesktopHubCatalogs.Resolve(localization, "instance.sample");
                    if (caFingerprintText.IsEffectivelyVisible || credentialSourceText.Text != sampleLabel
                        || Avalonia.Automation.AutomationProperties.GetName(credentialSourceBadge) != sampleLabel
                        || Avalonia.Automation.AutomationProperties.GetHelpText(credentialSourceBadge) != sampleLabel)
                        throw new InvalidDataException("A sample window must not imply access to a real credential or CA");
                    var surface = renderer.Surface;
                    shortest = Math.Min(shortest, surface.Bounds.Height);
                    foreach (var id in new[] { "runtime-green", "runtime-blue" })
                    {
                        if (!renderer.RevealRuntimeCard(id))
                            throw new InvalidDataException("Instance slot missing");
                        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
                        if (!instancePanels.TryGetValue(id, out var panel) || !IsMounted(panel))
                            throw new InvalidDataException($"Panel did not mount: {language.Locale} {ClientSize}, surface={surface.Bounds}");
                        VerifyCardActions(panel);
                        rowsChecked++;
                        foreach (var button in panel.Buttons)
                        {
                            button.Focus(NavigationMethod.Tab);
                            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
                            var area = button.FindAncestorOfType<ScrollViewer>()
                                ?? throw new InvalidDataException("Missing instance viewport");
                            bool InView() => button.TranslatePoint(default, area) is { X: >= -1, Y: >= -1 } pt
                                && pt.X + button.Bounds.Width <= area.Bounds.Width + 1
                                && pt.Y + button.Bounds.Height <= area.Bounds.Height + 1;
                            for (var attempt = 0; attempt < 16 && !InView(); attempt++) await Task.Delay(16);
                            if (!button.IsFocused || !button.IsEffectivelyVisible || !InView()
                                || button.Bounds.Height < 20 || button.Bounds.Width < 20)
                                throw new InvalidDataException($"Clipped instance control {id} {language.Locale} {ClientSize}: " +
                                    $"surface={surface.Bounds}, position={button.TranslatePoint(default, area)}, bounds={button.Bounds}, " +
                                    $"area={area.Bounds}, offset={area.Offset}, extent={area.Extent}, focus={button.IsFocused}");
                            count++;
                        }
                    }
                }
            }
            if (count != 64 || rowsChecked != 32) throw new InvalidDataException("Missing instance locales or controls");
            Console.WriteLine($"desktop instance layout valid: locales=8 sizes=2 cards=2 button_checks={count} " +
                $"min_viewport={shortest} focus=true action_rows={rowsChecked} sample_identity=true");
        }
        finally
        {
            (Width, Height) = (original.Width, original.Height);
            localization.SetPreference(original.Preference);
            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        }
    }

    private static void VerifyCardActions(RuntimeInstancePanel panel)
    {
        var card = panel.FindAncestorOfType<Border>()
            ?? throw new InvalidDataException("Missing instance card");
        var actions = card.GetVisualDescendants().OfType<Button>()
            .Where(b => !panel.Buttons.Contains(b)).ToArray();
        if (actions.Length != 3 || actions.Any(b => b.Bounds is { Width: <= 0 } or { Height: <= 0 }))
            throw new InvalidDataException("Incomplete instance actions");
        var bounds = actions.Select(b => new Rect(b.TranslatePoint(default, card)!.Value, b.Bounds.Size)).ToArray();
        if (bounds.Any(b => b.X < 0 || b.Right > card.Bounds.Width + 1)
            || bounds.Where((b, i) => bounds.Take(i).Any(other => b.Intersects(other))).Any()
            || (bounds.Sum(b => b.Width) + 64 <= card.Bounds.Width && bounds.Any(b => b.Y != bounds[0].Y)))
            throw new InvalidDataException("Expected one row of actions where space allows, without overlap or clipping");
    }

    private async Task<string?> SampleSessionPlanAsync(string id, ulong revision, CancellationToken token)
    {
        RequireInstanceSample();
        await Task.Yield();
        token.ThrowIfCancellationRequested();
        return !SamplePlanChanged && panelRuntimes.GetValueOrDefault(id)?.Revision == revision
            ? $"orchestra-v1-{revision}-session_preparation" : null;
    }

    private async Task<RemoteInstanceSessionReceipt> SampleSessionAsync(string id, ulong revision,
        string plan, string command, CancellationToken token)
    {
        RequireInstanceSample();
        if (!SamplePanelShows(id, "instance.awaiting_receipt"))
            throw new InvalidDataException("Session request not projected on the active panel");
        SampleInstanceCalls++;
        SampleSessionOwner = id;
        await Task.Yield();
        token.ThrowIfCancellationRequested();
        return new(command, SampleReplyUnrelated ? "different" : id, revision, plan, "session-sample",
            "orun-session-sample", "diagnostic", principal, "running", "ok", false);
    }

    private async Task<RemoteInstanceRemovalReceipt> SampleRemovalAsync(string id, ulong revision,
        string command, CancellationToken token)
    {
        RequireInstanceSample();
        if (!SamplePanelShows(id, "instance.awaiting_receipt"))
            throw new InvalidDataException("Removal request not projected on the active panel");
        SampleInstanceCalls++;
        SampleRemovalOwner = id;
        sampleRemoval = new(command, new(2, [new(id, revision)], 0, 0, 0, 2), false);
        if (!SampleDeferRemoval) ProjectSampleRemoval();
        await Task.Yield();
        token.ThrowIfCancellationRequested();
        return sampleRemoval;
    }

    internal void ProjectSampleRemoval()
    {
        RequireInstanceSample();
        var id = sampleRemoval?.Receipt.Removed.Single().RuntimeId
            ?? throw new InvalidDataException("Missing sample receipt");
        ApplyLeseFeed(currentState with
        {
            Runtimes = currentState.Runtimes.Where(r => r.Id != id).ToArray(),
            SnapshotGeneration = currentState.SnapshotGeneration + 1,
        });
    }
}
