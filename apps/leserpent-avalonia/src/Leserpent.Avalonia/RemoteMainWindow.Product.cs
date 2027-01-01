using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;

internal sealed record DesktopProductView(string[] Rows, bool[] PanelEnabled, string[] Actions,
    bool Sample, bool Truncated);
internal sealed record ProductResult(string Status, string? Outcome = null, int? Count = null, bool? More = null,
    bool? AuthorityOwned = null, bool? Saturated = null);

internal interface IDesktopProductOffer
{
    DesktopProductView View { get; }
    Task<ProductResult> DispatchAsync(DesktopLesePlan plan, CancellationToken token);
}

internal sealed partial class RemoteMainWindow
{
    private string productFilter = "";
    private long productRevision;
    private bool productUncertain;
    private void MarkProductUncertain()
    {
        productUncertain = true;
        UpdateInstanceAvailability();
    }
    internal DesktopLocalization ProductLocale => localization;
    private bool LeseProductSample { get; set; }

    private bool ProductProjectionReady => !runtimeFilterTimer.IsEnabled
        && productFilter == RemoteRuntimeSearch.Normalize(runtimeFilterBox.Text);

    private bool CanCheckProductHealth => authorityHealthButton.IsEffectivelyVisible
        && authorityHealthButton.IsEffectivelyEnabled && currentAuthorityHealthState.IsRefreshEnabled;

    private bool CanRequestRegistration => !productUncertain && !instanceBusy && ProductReadAvailable
        && registrationWindow == null && registrationMutationEnabled && orchestraWorkspace == null
        && registrationButton.IsEffectivelyVisible && registrationButton.IsEffectivelyEnabled;

    // An offer can be issued only through the arrival for this channel's own
    // daemon card. An unrelated top level or another Hub is not a valid target.
    private bool ProductWindows(IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub,
        RemoteOrchestraWorkspaceWindow? workspace, Window? preview = null)
    {
        bool Ready(Window window) => window.IsVisible && window.IsEffectivelyEnabled
            && window.WindowState != WindowState.Minimized && desktop.Windows.Contains(window);
        return startRemoteClients != LeseProductSample && !isClosed && !lifetime.IsCancellationRequested
            && desktop.MainWindow == hub && Ready(hub) && Ready(this)
            && workspace == orchestraWorkspace && (workspace == null || workspace.Owner == this && Ready(workspace))
            && preview == productRefreshPreview && (preview == null || preview.Owner == this && Ready(preview))
            && desktop.Windows.All(w => !w.IsVisible || w == this || w == hub || w == workspace || w == preview);
    }

    internal ProductOffer? OfferProduct(IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub) =>
        ProductWindows(desktop, hub, orchestraWorkspace) && ProductProjectionReady
            ? new ProductOffer(this, desktop, hub) : null;

    internal sealed class ProductOffer : IDesktopProductOffer
    {
        private const int MaxRows = 128;
        private readonly RemoteMainWindow owner;
        private readonly IClassicDesktopStyleApplicationLifetime desktop;
        private readonly HubWindow hub;
        private readonly long hubRevision, windows, revision, workspaceRevision;
        private readonly RemoteOrchestraWorkspaceWindow? workspace;
        private readonly RemoteAuthorityHealthState health;
        private readonly Dictionary<string, RemoteRuntimeProjection> rows = new(StringComparer.Ordinal);
        public DesktopProductView View { get; }

        internal ProductOffer(RemoteMainWindow owner, IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub)
        {
            this.owner = owner;
            this.desktop = desktop;
            this.hub = hub;
            revision = owner.productRevision;
            hubRevision = hub.LeseRevision;
            windows = hub.LeseWindowRevision;
            health = owner.currentAuthorityHealthState;
            workspace = owner.orchestraWorkspace;
            workspaceRevision = workspace?.LeseProductRevision ?? 0;
            var actions = new List<string>();
            var panels = new List<bool>();
            var truncated = false;
            if (owner.CanCheckProductHealth) actions.Add("health");
            if (owner.ProductReadAvailable)
            {
                actions.Add("runtime-unregistration-receipt");
                if (owner.CanRequestRegistration) actions.Add("runtime-register");
                foreach (var runtime in owner.currentState.Runtimes)
                {
                    if (runtime.Revision == 0 || !ProductReadIdentifier(runtime.Id)
                        || owner.productFilter.Length != 0 && !RemoteRuntimeSearch.Matches(runtime, owner.productFilter))
                        continue;
                    if (rows.Count == MaxRows) { truncated = true; break; }
                    rows.Add("r" + Guid.NewGuid().ToString("N"), runtime);
                    panels.Add(workspace == null && owner.CanRequestInstance && owner.InstanceCanChange(runtime));
                }
                if (rows.Count > 0)
                {
                    actions.Add("leselang-export");
                    if (owner.CanRequestRegistration) actions.Add("runtime-registration-update");
                    if (panels.Contains(true))
                        actions.AddRange(["rust-web-console", "runtime-unregister"]);
                    if (owner.orchestraButton.IsEffectivelyVisible && owner.orchestraButton.IsEffectivelyEnabled
                        && workspace?.CanReadProduct != false)
                        actions.AddRange(["orchestra-history", "orchestra-plan-catalog"]);
                    if (!owner.productUncertain && workspace is { LeseProductRuntime: { } selected }
                        && rows.Values.FirstOrDefault(row => row.Id == selected) is { } current)
                    {
                        foreach (var action in workspace.LeseProductActions())
                        {
                            if (action is "orchestra-run" or "orchestra-retry"
                                && workspace.LeseProductPlanRevision != current.Revision) continue;
                            actions.Add(action);
                        }
                    }
                }
            }
            View = new([..rows.Keys], [..panels], [..actions], owner.LeseProductSample, truncated);
        }

        private bool SameWindows(long openings, RemoteOrchestraWorkspaceWindow? expected, Window? preview = null) =>
            hubRevision == hub.LeseRevision && hub.LeseWindowRevision == windows + openings
            && owner.ProductWindows(desktop, hub, expected, preview);

        private bool Current(long openings, RemoteOrchestraWorkspaceWindow? expected, Window? preview = null) =>
            revision == owner.productRevision && owner.ProductProjectionReady
            && SameWindows(openings, expected, preview);

        private bool InstanceCurrent(InstanceStage stage) => stage switch
        {
            InstanceStage.BeforeReview => Current(0, null),
            InstanceStage.AfterReview => Current(1, null),
            InstanceStage.CardRemoved => SameWindows(1, null),
            _ => false,
        };

        private bool Original() => Current(0, workspace) && health == owner.currentAuthorityHealthState
            && workspaceRevision == (workspace?.LeseProductRevision ?? 0);

        public async Task<ProductResult> DispatchAsync(DesktopLesePlan plan, CancellationToken token)
        {
            token.ThrowIfCancellationRequested();
            if (!Original()) return new("stale");
            if (!View.Actions.Contains(plan.Action, StringComparer.Ordinal)) return new("disabled");
            switch (plan.Action)
            {
                case "health":
                    if (plan.Value != "" || !owner.CanCheckProductHealth) return new("disabled");
                    await owner.RefreshAuthorityHealthAsync();
                    var observed = owner.currentAuthorityHealthState;
                    if (!Current(0, workspace) || observed.Generation != health.Generation + 1
                        || observed != owner.authorityHealthCoordinator.State) return new("superseded");
                    return observed is { Phase: RemoteAuthorityHealthPhase.Ready, Health: { } state }
                        ? new("applied", "ready", AuthorityOwned: state.AuthorityOwned,
                            Saturated: state.EffectQueue?.Saturated) : new("failed");
                case "runtime-unregistration-receipt":
                    return await owner.LookupProductReceiptAsync(plan.Value, Original);
                case "runtime-register":
                    return plan.Value == "" ? await RequestRegistrationAsync(plan.Action, null, token) : new("disabled");
                case "runtime-registration-update":
                    if (!rows.TryGetValue(plan.Value, out var update)) return new("stale");
                    return await RequestRegistrationAsync(plan.Action, update, token);
                case "runtime-unregister":
                case "rust-web-console":
                    if (!rows.TryGetValue(plan.Value, out var instance)) return new("stale");
                    if (workspace != null) return new("disabled");
                    return await owner.RequestInstanceAsync(instance, plan.Action, InstanceCurrent, token);
                case "leselang-export":
                    if (!rows.TryGetValue(plan.Value, out var target)) return new("stale");
                    return await owner.ExportProductRefreshAsync(target.Id, () =>
                        owner.productRefreshPreview is { } preview ? Current(1, workspace, preview) : Original());
                case "orchestra-history":
                case "orchestra-plan-catalog":
                    if (!rows.TryGetValue(plan.Value, out var row)) return new("stale");
                    if (workspace == null) owner.OpenOrchestraWorkspace(deferInitialLoad: true);
                    var current = owner.orchestraWorkspace;
                    if (current == null) return new("failed");
                    return await current.ReadProductAsync(plan.Action, row.Id,
                        () => Current(workspace == null ? 1 : 0, current));
                case "orchestra-run":
                case "orchestra-cancel":
                case "orchestra-retry":
                case "orchestra-delete":
                    if (workspace == null || plan.Value != "" || owner.productUncertain) return new("disabled");
                    var result = await workspace.RequestProductAsync(plan.Action, async label =>
                    {
                        if (!Original()) return "superseded";
                        if (await DesktopLeseConsent.RejectionAsync(workspace, plan.Action, label) is { } reason)
                            return reason;
                        return !token.IsCancellationRequested && Current(1, workspace)
                            && workspaceRevision == workspace.LeseProductRevision
                            && owner.ProductReadAvailable ? null : "superseded";
                    });
                    if (result.Status == "applied" && !Current(1, workspace)) result = new("unknown");
                    if (result.Status == "unknown") owner.MarkProductUncertain();
                    return result;
                default:
                    return new("disabled");
            }
        }

        // The program can request a human workflow, not fill out or accept
        // the plan. Only the existing registration client's checked result counts.
        private async Task<ProductResult> RequestRegistrationAsync(string action, RemoteRuntimeProjection? update,
            CancellationToken token)
        {
            if (!owner.CanRequestRegistration) return new("disabled");
            var title = DesktopRegistrationCatalogs.Resolve(owner.localization,
                update == null ? "entry.open" : "workspace.edit");
            var label = $"{title} / {owner.options.Endpoint.Authority}";
            if (update != null) label += $"\n{update.Id} / #{update.Revision}";
            if (await DesktopLeseConsent.RejectionAsync(owner, action, label) is { } reason) return new(reason);
            if (token.IsCancellationRequested || !Current(1, null) || !owner.CanRequestRegistration)
                return new("superseded");

            var window = owner.NewRegistrationWindow(update?.Id);
            bool ParentCurrent() => !token.IsCancellationRequested && !owner.isClosed
                && owner.IsVisible && owner.WindowState != WindowState.Minimized
                && !owner.lifetime.IsCancellationRequested && owner.ProductProjectionReady
                && hub.IsVisible && hub.WindowState != WindowState.Minimized && desktop.MainWindow == hub
                && hubRevision == hub.LeseRevision && hub.LeseWindowRevision == windows + 2
                && desktop.Windows.All(w => !w.IsVisible || w == owner || w == hub || w == window);
            bool FormCurrent() => ParentCurrent() && owner.registrationWindow == window
                && owner.productRevision == revision && owner.registrationMutationEnabled
                && RemoteFeedAuthorityPolicy.HasAuthoritativeSnapshot(owner.currentState);
            window.ProductOwnerCurrent = FormCurrent;
            window.ProductExpectedRevision = update?.Revision;
            var confirmed = await owner.ShowRegistrationWindowAsync(window);
            if (confirmed == null && !window.LeseApplyUncertain)
                return new(ParentCurrent() && owner.productRevision == revision ? "cancelled" : "superseded");
            if (confirmed != null && ParentCurrent() && window.LeseCanConfirm(confirmed)
                && (update == null ? confirmed.Mode == RemoteRegistrationMode.Register
                    : confirmed.Mode == RemoteRegistrationMode.Update && confirmed.RuntimeId == update.Id
                        && confirmed.Revision > update.Revision))
                return new("applied", update == null ? "registered" : "updated");
            owner.MarkProductUncertain();
            return new("unknown");
        }
    }
}
