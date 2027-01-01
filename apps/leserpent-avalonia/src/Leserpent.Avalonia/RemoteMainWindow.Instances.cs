using Avalonia;
using Avalonia.Controls;
using Avalonia.Threading;

internal sealed partial class RemoteMainWindow
{
    private readonly Dictionary<string, RuntimeInstancePanel> instancePanels = new(StringComparer.Ordinal);
    private readonly Dictionary<string, (ulong Revision, string Key)> instanceNotices = new(StringComparer.Ordinal);
    private Dictionary<string, RemoteRuntimeProjection> panelRuntimes = new(StringComparer.Ordinal);
    private bool fleetMounted;
    private bool instanceBusy;
    private enum InstanceStage { BeforeReview, AfterReview, CardRemoved }

    private void MountFleet(UiDocument document)
    {
        panelRuntimes = currentState.Runtimes.ToDictionary(row => row.Id, StringComparer.Ordinal);
        foreach (var id in instanceNotices.Keys.ToArray())
            if (!panelRuntimes.TryGetValue(id, out var row) || instanceNotices[id].Revision != row.Revision)
                instanceNotices.Remove(id);
        renderer.Mount(document);
        fleetMounted = true;
    }

    private Control? BuildInstancePanel(string id)
    {
        if (startRemoteClients == LeseProductSample || !ProductReadIdentifier(id)
            || !panelRuntimes.TryGetValue(id, out var row) || row.Revision == 0) return null;
        var panel = new RuntimeInstancePanel(id, row.Revision, localization, ManualInstanceAsync);
        panel.AttachedToVisualTree += (_, _) =>
        {
            instancePanels[id] = panel;
            ProjectInstance(panel);
        };
        panel.DetachedFromVisualTree += (_, _) =>
        {
            if (instancePanels.GetValueOrDefault(id) == panel) instancePanels.Remove(id);
        };
        return panel;
    }

    private bool CanRequestInstance => !productUncertain && !instanceBusy && !isClosed
        && !lifetime.IsCancellationRequested && startRemoteClients != LeseProductSample
        && registrationMutationEnabled && registrationWindow == null && ProductProjectionReady
        && RemoteFeedAuthorityPolicy.HasAuthoritativeSnapshot(currentState);

    private bool InstanceCanChange(RemoteRuntimeProjection row) =>
        panelRuntimes.GetValueOrDefault(row.Id) == row
        && instanceNotices.GetValueOrDefault(row.Id).Key != "instance.removed"
        && (productFilter.Length == 0 || RemoteRuntimeSearch.Matches(row, productFilter));

    private void ProjectInstance(RuntimeInstancePanel panel)
    {
        var id = panel.RuntimeId;
        var available = CanRequestInstance && panelRuntimes.TryGetValue(id, out var row)
            && row.Revision == panel.Revision && InstanceCanChange(row);
        panel.Project(available, instanceNotices.GetValueOrDefault(id).Key, LeseProductSample);
    }

    private void UpdateInstanceAvailability()
    {
        foreach (var panel in instancePanels.Values) ProjectInstance(panel);
    }

    private bool IsMounted(RuntimeInstancePanel panel) => instancePanels.GetValueOrDefault(panel.RuntimeId) == panel
        && panel.IsEffectivelyVisible && TopLevel.GetTopLevel(panel) == this
        && panelRuntimes.GetValueOrDefault(panel.RuntimeId)?.Revision == panel.Revision;

    private Task<ProductResult> ManualInstanceAsync(RuntimeInstancePanel panel, string action)
    {
        // Manual intervention retires an outstanding script offer, even on cancellation.
        productRevision++;
        return RunInstanceAsync(panel, action, null, lifetime.Token);
    }

    private async Task<ProductResult> RequestInstanceAsync(RemoteRuntimeProjection row, string action,
        Func<InstanceStage, bool> current, CancellationToken token)
    {
        if (!CanRequestInstance || !InstanceCanChange(row)) return new("disabled");
        if (!renderer.RevealRuntimeCard(row.Id)) return new("stale");
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (token.IsCancellationRequested || !current(InstanceStage.BeforeReview) || !InstanceCanChange(row))
            return new("superseded");
        if (!instancePanels.TryGetValue(row.Id, out var panel) || !IsMounted(panel)) return new("disabled");
        return await panel.InvokeAsync(action, () => RunInstanceAsync(panel, action, current, token));
    }

    private async Task<ProductResult> RunInstanceAsync(RuntimeInstancePanel panel, string action,
        Func<InstanceStage, bool>? current, CancellationToken token)
    {
        if (action is not (RuntimeInstancePanel.Session or RuntimeInstancePanel.Unregister)
            || !CanRequestInstance || !IsMounted(panel) || !ProductReadAvailable
            || !InstanceCanChange(panelRuntimes[panel.RuntimeId])) return new("disabled");
        var observed = productRevision;
        var id = panel.RuntimeId;
        var revision = panel.Revision;
        var remove = action == RuntimeInstancePanel.Unregister;
        var command = $"gui-{(remove ? "unregister" : "session")}-{Guid.NewGuid():N}";
        var sent = false;
        var key = "instance.changed";
        string Label(string name) => DesktopHubCatalogs.Resolve(localization, "instance." + name);
        bool Active(InstanceStage stage) => !token.IsCancellationRequested && observed == productRevision
            && ProductProjectionReady && ProductReadAvailable && IsMounted(panel)
            && registrationMutationEnabled && registrationWindow == null && !productUncertain
            && (current == null || current(stage));

        instanceBusy = true;
        instanceNotices[id] = (revision, "instance.pending");
        UpdateInstanceAvailability();
        try
        {
            using var visit = CancellationTokenSource.CreateLinkedTokenSource(token, lifetime.Token);
            var plan = remove ? null : await SessionPlanAsync(id, revision, visit.Token);
            if (!Active(InstanceStage.BeforeReview)) return new("superseded");
            if (!remove && plan == null)
            {
                key = "instance.unavailable";
                return new("disabled");
            }
            var title = Label(remove ? "unregister" : "session");
            var details = $"{title}\n{options.Endpoint.Authority}\n{id} / #{revision}\n";
            if (!remove) details += $"diagnostic / {principal}\n{plan}\n";
            details += "\n" + Label(remove ? "review_unregister" : "review_session");
            if (LeseProductSample) details = Label("sample") + "\n" + details;
            if (await DesktopLeseConsent.RejectionAsync(this, action, details, remove ? id : null, title) is { } reason)
            {
                key = reason == "cancelled" ? "instance.cancelled" : "instance.changed";
                return new(reason);
            }
            if (!Active(InstanceStage.AfterReview)) return new("superseded");

            using var client = startRemoteClients ? new RemoteInstancePanelClient(options) : null;
            instanceNotices[id] = (revision, "instance.awaiting_receipt");
            ProjectInstance(panel);
            sent = true;
            string record;
            if (remove)
            {
                var reply = client != null
                    ? await client.UnregisterAsync(id, revision, command, principal, true, visit.Token)
                    : await SampleRemovalAsync(id, revision, command, visit.Token);
                if (reply.CommandId != command || reply.Replayed || reply.Receipt.OperationGeneration == 0
                    || reply.Receipt.Removed is not [var target] || target.RuntimeId != id
                    || target.ExpectedRevision != revision) throw new InvalidDataException();
                record = command;
            }
            else
            {
                var reply = client != null
                    ? await client.CreateSessionAsync(id, revision, plan!, command, principal, true, visit.Token)
                    : await SampleSessionAsync(id, revision, plan!, command, visit.Token);
                if (reply.CommandId != command || reply.Replayed || reply.RuntimeId != id
                    || reply.RuntimeRevision != revision || reply.PlanRevision != plan || reply.RequestedBy != principal
                    || reply.PipelineKind != "diagnostic" || reply.Status != "running" || reply.Outcome != "ok"
                    || !ProductReadIdentifier(reply.SessionId) || !ProductReadIdentifier(reply.RunId))
                    throw new InvalidDataException();
                record = reply.SessionId;
            }
            // The authority can remove the card before the reply reaches us.
            // Never project a late success into a replacement card or another daemon.
            if (!Active(InstanceStage.AfterReview) && !(remove && !panelRuntimes.ContainsKey(id) && ProductReadAvailable
                && (current == null || current(InstanceStage.CardRemoved))
                && !visit.IsCancellationRequested && IsVisible && WindowState != WindowState.Minimized))
                throw new InvalidDataException();
            key = remove ? "instance.removed" : "instance.created";
            SetMutationStatus(DesktopRemoteText.Instance(key, id, record), LeserpentTheme.Accent);
            return new("applied", remove ? "unregistered" : "session_created");
        }
        catch (Exception)
        {
            if (!sent)
            {
                if (!Active(InstanceStage.BeforeReview)) return new("superseded");
                key = "instance.unavailable";
                return new("failed");
            }
            MarkProductUncertain();
            key = "instance.unknown";
            if (!isClosed) SetMutationStatus(DesktopRemoteText.Instance(key, id, command), LeserpentTheme.ErrorText);
            return new("unknown");
        }
        finally
        {
            instanceBusy = false;
            // The same ID/revision may have been removed and registered
            // again while this visit was awaiting a decision or receipt.
            if (panelRuntimes.GetValueOrDefault(id)?.Revision == revision
                && instanceNotices.GetValueOrDefault(id).Key is "instance.pending" or "instance.awaiting_receipt")
                instanceNotices[id] = (revision, key);
            if (!isClosed) UpdateInstanceAvailability();
        }
    }

    private async Task<string?> SessionPlanAsync(string id, ulong revision, CancellationToken token)
    {
        if (!startRemoteClients) return await SampleSessionPlanAsync(id, revision, token);
        using var client = new RemoteOrchestraClient(options);
        var catalog = await client.LoadPlansAsync(id, principal, token);
        if (catalog.RuntimeId != id || catalog.RuntimeRevision != revision) return null;
        var plan = catalog.Plans.SingleOrDefault(plan => plan.PlanId == "session_preparation");
        return plan is { ExecutionMode: "guided", ExecutionReadiness: "review_first",
            ApprovalMode: "operator_confirmation", RequiredCapabilities.Count: 0 }
            && plan.Revision == FormattableString.Invariant($"orchestra-v1-{revision}-session_preparation")
            ? plan.Revision : null;
    }
}
