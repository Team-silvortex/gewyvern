using Avalonia.Controls;
using Avalonia.Interactivity;

internal sealed partial class RemoteOrchestraWorkspaceWindow
{
    internal long LeseProductRevision { get; private set; }
    private bool productReading;
    private bool productConfirming;
    private bool productDispatching;
    private bool productUncertain;

    internal string? LeseProductRuntime => runtimeFilter;
    internal ulong? LeseProductPlanRevision => planCatalog?.RuntimeRevision;

    private bool ProductWindowReady => !lifetime.IsCancellationRequested && IsVisible
        && IsEffectivelyEnabled && WindowState != WindowState.Minimized
        && (client != null || productSample != null)
        && (runtimeFilterBox.Text ?? "") == (runtimeFilter ?? "");

    internal bool CanReadProduct => ProductWindowReady && !Busy && !productConfirming && !productDispatching
        && string.IsNullOrEmpty(approvalNoteBox.Text)
        && reloadButton.IsEffectivelyEnabled && reloadButton.IsEffectivelyVisible;

    internal async Task<ProductResult> ReadProductAsync(string action, string runtimeId, Func<bool> current)
    {
        if (action is not ("orchestra-history" or "orchestra-plan-catalog")
            || string.IsNullOrEmpty(runtimeId) || !ValidIdentifier(runtimeId)
            || !CanReadProduct || !current())
            return new("disabled");

        var history = action == "orchestra-history";
        productReading = true;
        UpdateAvailability();
        var revision = LeseProductRevision;
        bool Current() => revision == LeseProductRevision && ProductWindowReady && current();
        try
        {
            // Fetch before changing the view. Do not go through reload's automatic
            // catalog/event fan-out, or the per-runtime plan cache.
            if (history)
            {
                var page = await ReadRunsPageAsync(runtimeId, 0, lifetime.Token);
                if (!Current()) return new("superseded");
                if (page.Events.Count != 0 || page.Runs.Count > RemoteOrchestraClient.DefaultPageSize
                    || page.Runs.Any(run => run.RuntimeId != runtimeId))
                    return new("failed");

                var preferred = selectedRun?.RuntimeId == runtimeId ? selectedRun.RunId : null;
                SetProductRuntime(runtimeId);
                runs.Clear();
                runs.AddRange(page.Runs);
                nextRunOffset = page.NextOffset;
                selectedRun = runs.FirstOrDefault(run => run.RunId == preferred) ?? runs.FirstOrDefault();
                events.Clear();
                nextEventOffset = selectedRun == null ? null : 0;
                RefreshRunProjection(selectedRun?.RunId);
                RefreshSelectedProjection();
                if (runs.Count == 0) SetStatus("status.no_runs", LeserpentTheme.Muted);
                else SetStatus("status.runs_loaded", LeserpentTheme.Body, runs.Count);
                return new("applied", "history", runs.Count, nextRunOffset != null);
            }

            var catalog = await ReadCatalogAsync(runtimeId, lifetime.Token);
            if (!Current()) return new("superseded");
            if (catalog.RuntimeId != runtimeId) return new("failed");
            SetProductRuntime(runtimeId);
            ApplyCatalog(catalog, selectedPlan?.PlanId ?? selectedRun?.PlanId);
            return new("applied", "catalog", catalog.Plans.Count);
        }
        catch (Exception error)
        {
            if (!Current()) return new("superseded");
            ShowFailure(error);
            return new("failed");
        }
        finally
        {
            productReading = false;
            UpdateAvailability();
        }
    }

    private void SetProductRuntime(string runtimeId)
    {
        // A failed manual filter refresh can leave rows from the preceding target.
        if (runtimeFilter == runtimeId && (planCatalog == null || planCatalog.RuntimeId == runtimeId)
            && runs.All(run => run.RuntimeId == runtimeId)) return;
        runtimeFilter = runtimeId;
        runtimeFilterBox.Text = runtimeId;
        ClearPlans();
        runs.Clear();
        events.Clear();
        selectedRun = null;
        nextRunOffset = nextEventOffset = null;
        RefreshRunProjection();
        RefreshSelectedProjection();
    }

    private Button? ProductButton(string action) => action switch
    {
        "orchestra-run" => runPlanButton,
        "orchestra-retry" => retryRunButton,
        "orchestra-cancel" => cancelRunButton,
        "orchestra-delete" => cleanupButton,
        _ => null,
    };

    private bool CanRequest(Button button)
    {
        if (!ProductWindowReady || productUncertain || Busy
            || !button.IsEffectivelyEnabled || !button.IsEffectivelyVisible
            || TopLevel.GetTopLevel(button) != this) return false;
        if (button == runPlanButton || button == retryRunButton)
        {
            if (planCatalog == null || plansList.SelectedItem is not PlanListItem item
                || item.Plan != selectedPlan || item.Plan.ExecutionMode != "automatic"
                || item.Plan.ExecutionReadiness != "ready_now"
                || runtimeFilter != null && planCatalog.RuntimeId != runtimeFilter
                || selectedRun != null && selectedRun.RuntimeId != planCatalog.RuntimeId) return false;
        }
        return button == runPlanButton || runsList.SelectedItem is RunListItem row && row.Run == selectedRun
            && (runtimeFilter == null || row.Run.RuntimeId == runtimeFilter);
    }

    internal string[] LeseProductActions() =>
        new[] { "orchestra-run", "orchestra-retry", "orchestra-cancel", "orchestra-delete" }
            .Where(action => CanRequest(ProductButton(action)!)).ToArray();

    private string ProductConfirmation(Button button)
    {
        var details = new List<string> { $"{button.Content} / {authority}" };
        if (button != runPlanButton && selectedRun is { } run)
        {
            details.Add($"{run.RuntimeId} / {run.RunId} / {run.PlanId} / {run.PlanRevision} / #{run.Attempt}");
            if (button == cleanupButton || button == cancelRunButton)
            {
                var cleanup = button == cleanupButton;
                var key = cleanup ? "cleanup" : "cancel";
                details.Add(Text($"{key}.body", cleanup ? run.RuntimeId : run.RunId));
                details.Add(Text($"{key}.warning"));
            }
        }
        if (button == runPlanButton || button == retryRunButton)
        {
            var catalog = planCatalog!;
            var plan = selectedPlan!;
            details.Add($"{catalog.RuntimeId} / #{catalog.RuntimeRevision} / {plan.PlanId} / {plan.Revision}");
            details.Add(Text(button == runPlanButton ? "help.run" : "help.retry"));
        }
        return string.Join("\n", details);
    }

    // Consent travels with this one routed event, never with the window or the
    // next human click. Only the existing button handler can start the command.
    private sealed class ProductClick(Button target, long revision) : RoutedEventArgs(Button.ClickEvent)
    {
        internal Button Target => target;
        internal long Revision => revision;
        internal Task<ProductResult>? Operation { get; set; }
    }

    private void SelectedClick(Button button, RoutedEventArgs e, Func<bool, Task<ProductResult>> execute)
    {
        if (e is not ProductClick click)
        {
            Observe(execute(false));
            return;
        }
        if (click.Operation == null && click.Target == button && click.Revision == LeseProductRevision
            && CanRequest(button))
            click.Operation = execute(true);
    }

    internal async Task<ProductResult> RequestProductAsync(string action, Func<string, Task<string?>> confirm)
    {
        if (productConfirming || productDispatching || ProductButton(action) is not { } button || !CanRequest(button))
            return new("disabled");
        var revision = LeseProductRevision;
        productConfirming = true;
        try
        {
            var refusal = await confirm(ProductConfirmation(button));
            if (refusal != null)
                return new(refusal is "cancelled" or "superseded" or "disabled" or "unknown" ? refusal : "failed");
        }
        catch (Exception)
        {
            return new("failed");
        }
        finally
        {
            productConfirming = false;
        }
        if (revision != LeseProductRevision || !CanRequest(button)) return new("superseded");

        var click = new ProductClick(button, revision);
        ProductResult result;
        productDispatching = true;
        try
        {
            button.RaiseEvent(click);
            if (click.Operation == null) return new("superseded");
            result = await click.Operation;
        }
        catch (Exception)
        {
            result = new("unknown");
        }
        finally
        {
            productDispatching = false;
        }
        if (result.Status == "unknown")
        {
            // A new command ID would be a second effect, not a retry of this request.
            productUncertain = true;
            LeseProductRevision++;
        }
        return result;
    }
}
