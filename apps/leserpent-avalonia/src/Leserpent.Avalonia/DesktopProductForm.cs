using System.Diagnostics;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;

// The form owns all fields, the submit control, validation and the operation.
// An external proposal can only request a human handoff and a redacted receipt.
internal interface IProductForm
{
    ProductFormVisit Visit { get; }
    string? SubmissionLabel { get; }
}

internal sealed class ProductFormVisit
{
    private static readonly TimeSpan VisitLimit = TimeSpan.FromMinutes(5);
    private TaskCompletionSource<ProductResult>? pending;
    private Func<bool>? canAttribute;
    private bool dispatched;
    internal bool Spent { get; private set; }
    internal bool AwaitingInput => pending != null && !dispatched;

    // Completion is reserved for the first submission after consent. A timeout,
    // dismissal, late response or new channel cannot re-arm the same form.
    internal async Task<ProductResult> AwaitHumanAsync(Window owner, CancellationToken token, Func<bool> current)
    {
        if (Spent || !owner.IsVisible) return new("disabled");
        Spent = true;
        var started = Stopwatch.GetTimestamp();
        canAttribute = () => !token.IsCancellationRequested
            && Stopwatch.GetElapsedTime(started) < VisitLimit && current();
        var wait = pending = new(TaskCreationOptions.RunContinuationsAsynchronously);
        ProductResult Stopped() => new(dispatched ? "unknown" : "cancelled");
        void Closed(object? sender, EventArgs e) => wait.TrySetResult(Stopped());
        owner.Closed += Closed;
        try
        {
            owner.Activate();
            return await wait.Task.WaitAsync(VisitLimit, token);
        }
        catch (Exception ex) when (ex is OperationCanceledException or TimeoutException)
        {
            return Stopped();
        }
        finally
        {
            owner.Closed -= Closed;
            pending = null;
            canAttribute = null;
        }
    }

    internal Submission? BeginManualSubmit()
    {
        if (pending == null || dispatched || pending.Task.IsCompleted) return null;
        // A later manual click still belongs to the user. It cannot supply
        // a receipt for a visit whose window or lifetime has already changed.
        if (canAttribute?.Invoke() != true)
        {
            pending.TrySetResult(new("superseded"));
            return null;
        }
        dispatched = true;
        return new(pending);
    }

    internal sealed class Submission(TaskCompletionSource<ProductResult> pending) : IDisposable
    {
        // Only the initial acknowledgement, never inferred service completion.
        internal void Received(string phase)
        {
            if (phase == "failed") pending.TrySetResult(new("failed", phase));
            else if (phase is "planned" or "deploying" or "bootstrapped" or "session_bound"
                or "installing" or "service_ready" or "runtime_registered"
                or "retiring_service" or "service_retired" or "runtime_unregistered")
                pending.TrySetResult(new("requested", phase));
        }

        public void Dispose() => pending.TrySetResult(new("unknown"));
    }
}

internal sealed partial class HubWindow
{
    // The original desktop sample has inert wizard callbacks. The extended Hub
    // fixture opts into its own disposable forms instead of a live authority.
    internal bool ProductFormSample { get; init; }

    internal IDesktopProductOffer? OfferProductForms(
        IClassicDesktopStyleApplicationLifetime desktop, DesktopLeseRoutes original)
    {
        if (desktop.Args is not ["--desktop-lese"] && !(ProductFormSample
            && desktop.Args is ["--verify-desktop-lese", "--review", _])) return null;
        var offer = new ProductFormOffer(desktop, this, original);
        return offer.View.Actions.Length == 0 ? null : offer;
    }

    private sealed class ProductFormOffer(
        IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub, DesktopLeseRoutes original)
        : IDesktopProductOffer
    {
        private static readonly string[] Actions =
            ["reverse-daemon-bootstrap", "gewyvern-provision", "gewyvern-retire", "daemon-retire"];

        private static string? Wizard(string action)
        {
            switch (action)
            {
                case "reverse-daemon-bootstrap": return "hub-deploy-daemon";
                case "gewyvern-provision": return "hub-provision-runtime";
                case "gewyvern-retire": return "hub-retire-runtime";
                case "daemon-retire": return "hub-retire-daemon";
                default: return null;
            }
        }

        public DesktopProductView View { get; } = new([], [], Actions.Where(action =>
            Wizard(action) is { } wizard && hub.WizardButton(wizard) is { } button && hub.CanInvoke(button))
            .ToArray(), hub.ProductFormSample, false);

        public async Task<ProductResult> DispatchAsync(DesktopLesePlan plan, CancellationToken token)
        {
            if (!View.Actions.Contains(plan.Action) || plan.Value != "" || plan.Side != null
                || Wizard(plan.Action) is not { } action) return new("disabled");
            if (original != DesktopLeseRoutes.Read(desktop, hub)
                || hub.WizardButton(action) is not { Content: string label } button || !hub.CanInvoke(button))
                return new("stale");
            var note = DesktopHubCatalogs.Resolve(hub.ConsentLocale, "lese.manual_submission");
            if (await DesktopLeseConsent.RejectionAsync(hub, plan.Action, $"{label}\n\n{note}") is { } reason)
                return new(reason);
            if (token.IsCancellationRequested || original with { WindowRevision = original.WindowRevision + 1 }
                != DesktopLeseRoutes.Read(desktop, hub) || button.Content as string != label)
                return new("superseded");

            var opened = await hub.LeseOpenWizardAsync(desktop, action);
            if (opened != "applied") return new(opened);
            if (hub.leseWizard?.ManualWindow is not IProductForm form
                || form is not Window window || form.SubmissionLabel == null) return new("unknown");
            bool Current() => desktop.MainWindow == hub && hub.IsVisible && !hub.lifetime.IsCancellationRequested
                && hub.WindowState != WindowState.Minimized && window.Owner == hub && window.IsVisible
                && window.WindowState != WindowState.Minimized && window.IsEffectivelyEnabled
                && hub.leseWizard?.ManualWindow == window && hub.LeseWindowRevision == original.WindowRevision + 2
                && desktop.Windows.Contains(window) && desktop.Windows.All(w => !w.IsVisible || w == window || w == hub);
            if (!Current()) return new("superseded");
            var result = await form.Visit.AwaitHumanAsync(window, token, Current);
            if (result.Status is "requested" or "failed" && !Current()) return new("unknown");
            return result;
        }
    }
}
