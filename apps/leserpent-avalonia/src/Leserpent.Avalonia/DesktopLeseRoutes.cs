using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;

// The helper can propose one intent. Only the original, still-visible desktop
// owns the controls, current choices and any resulting side effects.
internal sealed record DesktopLeseRoutes(
    HubWindow Hub, long HubRevision, long WindowRevision, DesktopTutorialWindow? Tutorial, long TutorialRevision,
    DesktopLanguageWindow? Language, long LanguageRevision, HubRuleWindow? Rule, long RuleRevision,
    SavedEvidenceWindow? Review, long ReviewRevision, bool Blocked)
{
    private HubWindow.LeseHubOffer? HubOffer { get; init; }

    internal string WindowKind => Blocked ? "blocked" : Review != null ? "review"
        : Rule != null ? "rule" : Language != null ? "language"
        : Tutorial != null ? "tutorial" : "hub";

    internal static DesktopLeseRoutes Read(IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub)
    {
        DesktopTutorialWindow? tutorial = null;
        DesktopLanguageWindow? language = null;
        HubRuleWindow? rule = null;
        SavedEvidenceWindow? review = null;
        var blocked = !ReferenceEquals(desktop.MainWindow, hub) || !hub.IsVisible
            || hub.WindowState == WindowState.Minimized;
        foreach (var window in desktop.Windows)
        {
            if (!window.IsVisible || ReferenceEquals(window, hub)) continue;
            if (window.Owner != hub || !window.IsEffectivelyEnabled || window.WindowState == WindowState.Minimized)
                blocked = true;
            else if (window is DesktopTutorialWindow lesson && tutorial == null) tutorial = lesson;
            else if (window is DesktopLanguageWindow settings && language == null) language = settings;
            else if (window is HubRuleWindow editor && editor == hub.LeseRule) rule = editor;
            else if (window is SavedEvidenceWindow workspace && workspace == hub.LeseReview) review = workspace;
            else blocked = true;
        }
        // The owner may be disabled only by its one known, unambiguous modal.
        blocked |= rule == null && review == null
            ? !hub.IsEffectivelyEnabled || tutorial != null && language != null
            : tutorial != null || language != null || rule != null && review != null;
        return new(hub, hub.LeseRevision, hub.LeseWindowRevision, tutorial, tutorial?.Lesson.LeseRevision ?? 0,
            language, language?.Form.LeseRevision ?? 0, rule, rule?.LeseRevision ?? 0,
            review, review?.LeseRevision ?? 0, blocked)
        {
            HubOffer = !blocked && tutorial == null && language == null && rule == null && review == null
                ? hub.LeseOffer() : null,
        };
    }

    internal bool LostResultWindow(DesktopLeseRoutes after, string action)
    {
        if (Review == null && Rule == null && Language == null) return false;
        // Only count actual Avalonia windows. A picker action is not a blanket
        // exemption: an unrelated application window may come and go during it.
        var dialogs = action switch
        {
            "review-set-key" => 2, // One consent, then the original key dialog.
            "review-save" or "review-restore" or "review-forget" or "review-generate" or "review-approve" => 1,
            _ => 0,
        };
        if (after.Blocked || WindowRevision + dialogs != after.WindowRevision) return true;
        if (after.WindowKind == "hub" && action is "rule-close" or "language-apply" or "language-cancel")
            return false;
        return Review != after.Review || Rule != after.Rule || Language != after.Language;
    }

    internal async Task<string> DispatchAsync(
        IClassicDesktopStyleApplicationLifetime desktop, HubWindow.LeseCards? cards, string action, string value,
        string? side, SavedEvidenceWindow.LeseOffer? offer = null)
    {
        if (this != Read(desktop, Hub)) return "stale";
        if (Blocked || Rule != null && !action.StartsWith("rule-", StringComparison.Ordinal)) return "disabled";
        if (action.StartsWith("review-", StringComparison.Ordinal))
            return Review == null ? "disabled" : await Review.ApplyLeseAsync(action, value, side, offer);
        if (Review != null) return "disabled";
        switch (action)
        {
            case "hub-add-daemon":
            case "hub-deploy-daemon":
            case "hub-retire-daemon":
            case "hub-provision-runtime":
            case "hub-retire-runtime":
            case "hub-refresh":
            case "hub-refresh-all":
            case "hub-close":
            case "account-sign-in":
            case "account-cancel-sign-in":
            case "account-sign-out":
                if (value != "" || side != null) return "invalid";
                if (HubOffer is not { } original || cards == null) return "disabled";
                if (action == "hub-refresh") return Hub.LeseRefresh(original.SingleRefresh);
                if (action == "hub-refresh-all") return original.RefreshAllEnabled ? Hub.LeseRefreshAll() : "disabled";
                if (action == "hub-close" || action.StartsWith("account-", StringComparison.Ordinal))
                {
                    var label = Hub.LeseRequestLabel(action);
                    if (label == null) return "disabled";
                    if (await DesktopLeseConsent.RejectionAsync(Hub, action, label) is { } reason) return reason;
                    // Only the consent dialog may have opened. Never renew a
                    // grant for a replaced account or a newly exposed control.
                    if (this with { WindowRevision = WindowRevision + 1 } != Read(desktop, Hub)
                        || label != Hub.LeseRequestLabel(action)) return "stale";
                    return Hub.LeseConfirmedRequest(action, original.AccountRevision);
                }
                return await Hub.LeseOpenWizardAsync(desktop, action);
            case "hub-open-rule":
            case "hub-open-daemon":
            case "hub-manage":
            case "hub-open-runtime":
                return cards?.Open(desktop, action, value) ?? "disabled";
            case "rule-edit":
            case "rule-run":
            case "rule-reset":
            case "rule-close":
                if (Rule == null) return "disabled";
                return await Rule.ApplyLeseAsync(action, value);
            case "hub-open-tutorial":
            case "hub-open-language":
            case "hub-open-review":
                if (Tutorial != null || Language != null) return "disabled";
                if (!Hub.LeseOpen(action)) return "disabled";
                if (action == "hub-open-review" && Hub.LeseReview is { } workspace)
                {
                    var opened = Read(desktop, Hub);
                    if (opened.Blocked || opened.Review != workspace || !await workspace.AwaitLeseOpeningAsync()
                        || opened with { ReviewRevision = workspace.LeseRevision } != Read(desktop, Hub))
                        return "superseded";
                }
                return desktop.Windows.Any(w => w.IsVisible && w.Owner == Hub && (action switch
                {
                    "hub-open-tutorial" => w is DesktopTutorialWindow,
                    "hub-open-language" => w is DesktopLanguageWindow,
                    _ => w == Hub.LeseReview,
                })) ? "applied" : "unknown";
            case "hub-advanced":
            case "hub-filter-focus":
            case "hub-filter-set":
            case "hub-filter-clear":
                return Tutorial == null && Language == null ? Hub.LeseChange(action, value) : "disabled";
            case "tutorial-select":
            case "tutorial-previous":
            case "tutorial-next":
            case "tutorial-close":
                if (Tutorial == null || Language != null) return "disabled";
                return Tutorial.Lesson.LeseNavigate(Tutorial, action, value);
            case "language-select":
            case "language-pack-source":
            case "language-pack-install":
            case "language-pack-download":
            case "language-pack-remove":
            case "language-apply":
            case "language-cancel":
                if (Language == null || Tutorial != null) return "disabled";
                var result = await Language.Form.ApplyLeseAsync(action, value);
                if (result == "applied" && action is "language-apply" or "language-cancel" && Language.IsVisible)
                    return "unknown";
                return result;
            default:
                return "invalid";
        }
    }
}

internal sealed partial class HubWindow
{
    internal SavedEvidenceWindow? LeseReview { get; private set; }
    internal long LeseRevision { get; private set; }
    internal long LeseWindowRevision { get; private set; }
    // Even a window opened and closed between observations retires the old offer.
    // macOS may announce the opening before registering its owner.
    internal IDisposable ObserveLeseWindows() => WindowOpenedEvent.AddClassHandler<Window>(
        (_, _) => LeseWindowRevision++, RoutingStrategies.Direct | RoutingStrategies.Bubble, handledEventsToo: true);
    internal bool LeseAdvanced => advancedLifecycleActions.IsExpanded;
    internal int LeseFilterLength => topologyFilterBox.Text?.Length ?? 0;
    internal bool LeseFilterFocused => topologyFilterBox.IsFocused;
    internal string LesePreference => localization.Preference;
    internal int LeseVisibleRows => topologyCards.Where(card => card.Root.IsVisible)
        .Sum(card => card.RenderedRuntimeCount);

    internal bool LeseOpen(string action)
    {
        var button = action switch
        {
            "hub-open-tutorial" => tutorialButton,
            "hub-open-language" => languageButton,
            "hub-open-review" => compare,
            _ => null,
        };
        if (button == null || !CanInvoke(button)) return false;
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return true;
    }

    internal string LeseChange(string action, string value)
    {
        if (lifetime.IsCancellationRequested || !IsVisible || !IsEffectivelyEnabled) return "stale";
        if (action == "hub-advanced")
        {
            if (!advancedLifecycleActions.IsEffectivelyEnabled || !advancedLifecycleActions.IsEffectivelyVisible)
                return "disabled";
            var expanded = !LeseAdvanced;
            advancedLifecycleActions.IsExpanded = expanded;
            return LeseAdvanced == expanded ? "applied" : "unknown";
        }
        if (!topologyFilterBox.IsEffectivelyEnabled || !topologyFilterBox.IsEffectivelyVisible)
            return "disabled";
        switch (action)
        {
            case "hub-filter-focus":
                FocusTopologyFilter();
                topologyFilterBox.SelectAll();
                return LeseFilterFocused ? "applied" : "unknown";
            case "hub-filter-set":
                if (string.IsNullOrEmpty(value) || RemoteRuntimeSearch.SanitizeInput(value) != value)
                    return "invalid";
                topologyFilterBox.Text = value;
                clearTopologyFilterButton.IsVisible = true;
                // Apply the same projection now; a posted TextChanged must not
                // turn acceptance of the edit into premature search success.
                ApplyTopologyFilter();
                return topologyFilterBox.Text == value && projectedFilter == RemoteRuntimeSearch.Normalize(value)
                    ? "applied" : "unknown";
            case "hub-filter-clear":
                if (!CanInvoke(clearTopologyFilterButton)) return "disabled";
                clearTopologyFilterButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                return LeseFilterLength == 0 && projectedFilter.Length == 0 ? "applied" : "unknown";
            default:
                return "invalid";
        }
    }
}

internal sealed partial class DesktopTutorialView
{
    internal long LeseRevision { get; private set; }
    internal int LeseStep => selectedStep + 1;
    internal string LeseNavigate(DesktopTutorialWindow owner, string action, string value)
    {
        if (requestClose == null || !owner.IsVisible || TopLevel.GetTopLevel(this) != owner)
            return "stale";
        var target = action switch
        {
            "tutorial-previous" => selectedStep - 1,
            "tutorial-next" => selectedStep + 1,
            "tutorial-close" => stepButtons.Count,
            "tutorial-select" when value is [>= '1' and <= '6'] => value[0] - '1',
            _ => -1,
        };
        var button = action switch
        {
            "tutorial-previous" => previousButton,
            "tutorial-next" => nextButton,
            "tutorial-close" => closeButton,
            "tutorial-select" when target >= 0 && target < stepButtons.Count => stepButtons[target],
            _ => null,
        };
        if (button == null) return "invalid";
        if (!button.IsEffectivelyVisible || !button.IsEffectivelyEnabled) return "disabled";
        var previous = stepButtons[selectedStep];
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (target == stepButtons.Count) return !owner.IsVisible && requestClose == null ? "applied" : "unknown";
        // Keep the reading cursor on the new step only if it followed the old
        // one. A separately focused button belongs to the person taking over.
        if (owner.IsVisible && selectedStep == target && previous.IsFocused && previous != stepButtons[target])
            FocusStep();
        return owner.IsVisible && selectedStep == target && lessonTitle.Text == CurrentSteps[target].Title
            ? "applied" : "unknown";
    }
}
