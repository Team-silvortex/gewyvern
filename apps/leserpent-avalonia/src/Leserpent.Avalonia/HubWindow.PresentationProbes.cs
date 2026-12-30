using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Input;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class HubWindow
{
    // DesiredSize alone cannot tell us whether Auto rows squeezed a star row to zero.
    internal void ProbeHubViewport()
    {
        var scroll = topologyRoot.FindAncestorOfType<ScrollViewer>()
            ?? throw new InvalidDataException("Hub list is not scrollable");
        try
        {
            foreach (var expanded in new[] { false, true })
            {
                advancedLifecycleActions.IsExpanded = expanded;
                UpdateLayout();
                if (scroll.Viewport.Height < 100 || !FullyVisible(statusText))
                    throw new InvalidDataException($"Hub lost its list or footer at {ClientSize}: "
                        + $"viewport={scroll.Viewport.Height}, expanded={expanded}");
                var last = topologyCards[^1].RefreshButton;
                last.Focus(NavigationMethod.Tab);
                UpdateLayout();
                if (!last.IsFocused || !FullyVisible(last))
                    throw new InvalidDataException("Hub keyboard focus could not reach the last card");
                scroll.ScrollToHome();
                UpdateLayout();
                if (last.IsFocused || !scroll.IsFocused || FullyVisible(last))
                    throw new InvalidDataException("An offscreen Hub button can still receive Enter");
                DesktopReadingWindowProbe.VerifyFocus(scroll);
                Find();
                Find();
                scroll.ScrollToEnd();
                UpdateLayout();
                if (FullyVisible(topologyFilterBox) || !scroll.IsFocused)
                    throw new InvalidDataException("An offscreen Hub search box retained keyboard input");
                Find();
            }
        }
        finally
        {
            advancedLifecycleActions.IsExpanded = false;
            scroll.Offset = default;
        }

        void Find()
        {
            DesktopReadingWindowProbe.Press(this, Key.F,
                OperatingSystem.IsMacOS() ? KeyModifiers.Meta : KeyModifiers.Control);
            if (!topologyFilterBox.IsFocused || !FullyVisible(topologyFilterBox))
                throw new InvalidDataException($"Hub Find did not reveal the filter: focused={topologyFilterBox.IsFocused}, "
                    + $"position={topologyFilterBox.TranslatePoint(default, scroll)}, size={topologyFilterBox.Bounds.Size}, "
                    + $"viewport={scroll.Viewport}, offset={scroll.Offset.Y}, expanded={advancedLifecycleActions.IsExpanded}");
        }
    }

    internal async Task ProbeRefreshFocusAsync()
    {
        // The same runtime IDs exist under several authorities. Row index and
        // runtime ID alone must not move the keyboard to another authority.
        var card = topologyCards[^1];
        var row = card.RuntimeList.Children.OfType<Button>().Last();
        var id = AutomationProperties.GetAutomationId(row);
        UpdateLayout();
        row.Focus(NavigationMethod.Tab);
        UpdateLayout();
        if (!row.IsFocused || !FullyVisible(row))
            throw new InvalidDataException("Hub runtime row could not take focus");
        DesktopReadingWindowProbe.Press(this, Key.Space);
        var refreshing = ProbeRefreshAllControlAsync();
        var previous = localization.Preference;
        localization.SetPreference("fr");
        var localizedBusy = !refreshAllTopologyButton.IsEnabled
            && refreshAllTopologyButton.Content as string == HubText("action.refreshing")
            && statusText.Text == HubFormat("status.refreshing_all", topologyCards.Count);
        localization.SetPreference(previous);
        await refreshing;
        if (!localizedBusy)
            throw new InvalidDataException("Language change lost the pending Hub refresh state");
        await Dispatcher.Yield(DispatcherPriority.Background);
        UpdateLayout();
        var current = card.RuntimeList.Children.OfType<Button>().First();
        if (AutomationProperties.GetAutomationId(current) != id || !current.IsFocused || !FullyVisible(current))
            throw new InvalidDataException($"Hub refresh lost the focused runtime row: "
                + $"focused={current.IsFocused}, position={current.TranslatePoint(default, this)}, "
                + $"actual={FocusManager?.GetFocusedElement()?.GetType().Name}, row={id}");
        DesktopReadingWindowProbe.ReleaseSpace(current);
        topologyFilterBox.Text = "runtime-a";
        ApplyTopologyFilter();
        UpdateLayout();
        if (!topologyFilterBox.IsFocused || !FullyVisible(topologyFilterBox))
            throw new InvalidDataException("Hub silently retargeted a filtered-out runtime");
        ClearTopologyFilter();
        UpdateLayout();
        card.RuntimeList.Children.OfType<Button>().First().Focus(NavigationMethod.Tab);
        UpdateLayout();
        var refresh = RefreshTopologyAsync(card);
        DesktopReadingWindowProbe.Press(this, Key.F,
            OperatingSystem.IsMacOS() ? KeyModifiers.Meta : KeyModifiers.Control);
        if (refresh.IsCompleted || !topologyFilterBox.IsFocused || !FullyVisible(topologyFilterBox))
            throw new InvalidDataException("Find could not take focus during a pending Hub refresh");
        await refresh;
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (!topologyFilterBox.IsFocused || !FullyVisible(topologyFilterBox))
            throw new InvalidDataException($"A late Hub refresh stole the user's focus: "
                + $"focused={topologyFilterBox.IsFocused}, position={topologyFilterBox.TranslatePoint(default, this)}");
    }

    private bool FullyVisible(Control control)
    {
        if (!control.IsEffectivelyVisible || control.Bounds.Height <= 0
            || control.TransformToVisual(this) is not { } transform) return false;
        var bounds = new Rect(control.Bounds.Size).TransformToAABB(transform);
        if (!new Rect(ClientSize).Contains(bounds)) return false;
        return control.FindAncestorOfType<ScrollViewer>() is not { } area
            || (area.TransformToVisual(this) is { } origin
                && new Rect(area.Viewport).TransformToAABB(origin).Contains(bounds));
    }

    internal void ProbeHubStatus()
    {
        var footer = statusText.FindAncestorOfType<ScrollViewer>()
            ?? throw new InvalidDataException("Missing Hub feedback region");
        SetOpaqueStatus(new string('W', 512), LeserpentTheme.ErrorText);
        UpdateLayout();
        if (footer.ScrollBarMaximum.Y <= 0 || !footer.Focusable || !FullyVisible(footer))
            throw new InvalidDataException("Long Hub status cannot be read with a keyboard");
        var last = topologyCards[^1].RuntimeList.Children.OfType<Button>().Last();
        last.Focus(NavigationMethod.Tab);
        UpdateLayout();
        DesktopReadingWindowProbe.TabTo(footer);
        DesktopReadingWindowProbe.CheckPaging(footer, footer, "Hub status");
        DesktopReadingWindowProbe.Press(footer, Key.End);
        SetOpaqueStatus(new string('M', 512), LeserpentTheme.ErrorText);
        UpdateLayout();
        if (footer.Offset.Y != 0 || !footer.IsFocused)
            throw new InvalidDataException("A new Hub message opened at the previous offset");
        SetStatus(DesktopHubPresentation.Text("status.ready", daemonCardCount), LeserpentTheme.Muted);
        UpdateLayout();
        if (footer.Focusable || footer.IsFocused || FocusManager?.GetFocusedElement() is null
            || !FullyVisible(statusText))
            throw new InvalidDataException("Short Hub status left a stale or missing tab stop");
    }

    internal int ProbeHubTextSizes()
    {
        // The paging probe leaves the list at the last card. Check discovery
        // from the top, before focus can scroll any button into view.
        body.ScrollToHome();
        UpdateLayout();
        var scaler = DesktopReadingWindowProbe.TextScaler(this);
        try
        {
            foreach (var scale in DesktopReadabilityProbe.TextScales)
            {
                scaler(scale);
                var sample = $"Hub {localization.Preference} {scale}%";
                if (topologyFilterBox.Bounds.Width < 120 || !FullyVisible(statusText))
                    throw new InvalidDataException($"{sample}: missing filter or footer");
                ProbeHomeActions(sample);
                foreach (var text in this.GetVisualDescendants().OfType<TextBlock>())
                    if (text.IsEffectivelyVisible && !string.IsNullOrEmpty(text.Text))
                        DesktopReadabilityProbe.CheckText(text, sample);
            }
            return DesktopReadabilityProbe.TextScales.Length;
        }
        finally
        {
            scaler(100);
        }
    }

    private void ProbeHomeActions(string sample)
    {
        var compare = ProbeEntry("hub-compare-saved");
        var actions = new[] { languageButton, localStartButton, compare, tutorialButton,
            ProbeEntry("hub-add-daemon"), ProbeEntry("hub-deploy-daemon") };
        foreach (var button in actions.OfType<Button>())
        {
            if (!FullyVisible(button) || !button.IsEffectivelyEnabled || !button.IsHitTestVisible
                || button.Bounds.Width < 40 || button.Bounds.Height < 40)
                throw new InvalidDataException($"{sample}: inaccessible {AutomationProperties.GetAutomationId(button)} "
                    + $"at {button.TranslatePoint(default, body)}, size={button.Bounds.Size}, viewport={body.Viewport}");
        }
        if (AutomationProperties.GetName(compare) != HubText("evidence.open")
            || AutomationProperties.GetHelpText(compare) != HubText("evidence.intro")
            || !compare.GetVisualDescendants().OfType<TextBlock>()
                .Any(text => text.Text == HubText("evidence.open") && FullyVisible(text)))
            throw new InvalidDataException($"{sample}: missing localized comparison label or guidance");
    }

    internal async Task ProbeLanguageRoundtripAsync(IClassicDesktopStyleApplicationLifetime desktop)
    {
        var initial = localization.Preference;
        var generation = topologyRefresh.Generation;
        var snapshots = topologyCards.Select(c => c.State.State.Snapshot).ToArray();
        topologyFilterBox.Text = "runtime-b";
        ApplyTopologyFilter();
        advancedLifecycleActions.IsExpanded = true;
        UpdateLayout();
        var card = topologyCards[^1];
        var origin = card.RuntimeList.Children.OfType<Button>().Single();
        origin.Focus(NavigationMethod.Tab);
        VerifyHubFocus(origin, "before changing language");
        var tutorial = await ProbeDialogAsync<DesktopTutorialWindow>(tutorialButton);
        DesktopLanguageWindow? settings = null;
        try
        {
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(tutorial, tutorial.Lesson.CurrentStepButton);
            var firstStep = Peer(tutorial.Lesson.CurrentStepButton);
            DesktopReadingWindowProbe.Press(tutorial.Lesson, Key.D3);
            var step = tutorial.Lesson.CurrentStepButton;
            var first = settings = await ProbeDialogAsync<DesktopLanguageWindow>(languageButton);
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(first, first.Form.LanguageChoice);
            var draft = first.Form.LanguageChoice.SelectedItem;
            if (DesktopReadingWindowProbe.TryPress(tutorial.Lesson, Key.Down)
                || first.Form.LanguageChoice.SelectedItem != draft)
                throw new InvalidDataException("Inactive tutorial redirected a key to language settings");
            first.Form.LanguageChoice.IsDropDownOpen = true;
            if (DesktopReadingWindowProbe.TryPress(tutorial.Lesson, Key.Escape)
                || !first.Form.LanguageChoice.IsDropDownOpen)
                throw new InvalidDataException("Inactive tutorial closed a language dropdown");
            DesktopReadingWindowProbe.Press(first.Form, Key.Escape);
            DesktopReadingWindowProbe.VerifyFocus(first.Form.LanguageChoice);
            DesktopReadingWindowProbe.Press(first.Form, Key.Down);
            if (first.Form.LanguageChoice.SelectedItem == draft)
                throw new InvalidDataException("Language settings did not create a draft before cancellation");
            DesktopReadingWindowProbe.Press(first.Form, Key.Escape);
            var second = settings = await ProbeDialogAsync<DesktopLanguageWindow>(languageButton);
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(second, second.Form.LanguageChoice);
            if (first == second || first.IsVisible
                || second.Form.LanguageChoice.SelectedItem is not DesktopLanguageChoice saved
                || saved.Preference != initial || localization.Preference != initial)
                throw new InvalidDataException("Reopening language settings revived a cancelled draft");
            DesktopReadingWindowProbe.Press(second.Form, Key.Down);
            DesktopReadingWindowProbe.Press(second.Form, Key.Enter, DesktopLanguageReview.ApplyModifier);
            UpdateLayout();
            if (second.IsVisible || localization.Preference != "zh-CN"
                || desktop.MainWindow != this || !IsVisible || !tutorial.IsVisible
                || tutorial.Title?.Contains(localization.Text(DesktopTextKey.LearningCenter)
                    .TrimEnd('.'), StringComparison.Ordinal) != true
                || tutorial.Lesson.CurrentStepButton != step)
                throw new InvalidDataException("Language switch lost the Hub or its current lesson");
            if (tutorialButton.Content as string != localization.Text(DesktopTextKey.QuickTour)
                || AutomationProperties.GetName(tutorialButton) != HubText("a11y.tutorial")
                || AutomationProperties.GetName(statusArea) != HubText("a11y.status")
                || statusText.Text != HubFormat("status.daemon_open", localization.Text(DesktopTextKey.LocalOrchestra))
                || topologyFilterBox.PlaceholderText != localization.Text(DesktopTextKey.FindDaemonOrRuntime))
                throw new InvalidDataException($"Language switch left stale labels on the open Hub: {statusText.Text}");
            localization.SetPreference("ar");
            UpdateLayout();
            if (FlowDirection != Avalonia.Media.FlowDirection.RightToLeft
                || tutorial.FlowDirection != FlowDirection || tutorial.Lesson.CurrentStepButton != step
                || topologyFilterBox.FlowDirection != FlowDirection || !FullyVisible(statusText))
                throw new InvalidDataException("Hub and open tutorial lost alignment in right-to-left mode");
            if (topologyFilterBox.Text != "runtime-b" || !advancedLifecycleActions.IsExpanded
                || RenderedRuntimeCount != daemonCardCount || generation != topologyRefresh.Generation
                || !topologyCards.Select(c => c.State.State.Snapshot)
                    .SequenceEqual(snapshots, ReferenceEqualityComparer.Instance))
                throw new InvalidDataException("Language switch reset the Hub draft or data");
            tutorial.Close();
            firstStep.Invoke();
            var replacement = card.RuntimeList.Children.OfType<Button>().Single();
            if (origin == replacement || !Equals(origin.Tag, replacement.Tag))
                throw new InvalidDataException("Language change did not rebind the same filtered runtime");
            await VerifyHubReturnAsync(replacement);
            if (tutorial.Lesson.CurrentStepButton != step)
                throw new InvalidDataException("A retired tutorial accepted a stale step selector");
        }
        finally
        {
            if (settings?.IsVisible == true) settings.Close();
            if (tutorial.IsVisible) tutorial.Close();
            localization.SetPreference(initial);
            advancedLifecycleActions.IsExpanded = false;
            ClearTopologyFilter();
        }
    }
}
