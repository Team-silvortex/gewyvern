using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class HubWindow
{
    private readonly ScrollViewer body;
    private Control? lastHubTarget;
    private Control? pendingHubFocus;

    // A disabled button cannot hold keyboard focus. Its non-tab-stop parent
    // preserves the native Tab order in both directions while work is pending.
    private sealed class RefreshSlot : Border
    {
        public RefreshSlot(Button button)
        {
            Child = button;
            FocusAdorner = DesktopReadingVisuals.FocusRing;
            IsTabStop = false;
            AutomationProperties.SetLabeledBy(this, button);
        }
    }

    private void TrackTopologyFocus()
    {
        // A background scroll can put the former target offscreen. Redirect
        // native focus restoration before its implicit BringIntoView runs.
        GettingFocus += (_, args) =>
        {
            if (pendingHubFocus == body && args.NavigationMethod == NavigationMethod.Unspecified
                && args.OldFocusedElement == null && args.NewFocusedElement != body)
                args.TrySetNewFocusedElement(body);
        };
        // The focus manager is shared with owned windows. Only a focus event
        // routed through this Hub supersedes its return target.
        AddHandler(GotFocusEvent, (_, args) =>
        {
            // Avalonia can restore the temporary reading surface before
            // Activated. That is not a new selection by the user.
            if (args.NewFocusedElement is RefreshSlot { Child: Button busy })
            {
                lastHubTarget = pendingHubFocus = busy;
                return;
            }
            if (args.NewFocusedElement == body && args.NavigationMethod == NavigationMethod.Unspecified
                && pendingHubFocus is Button) return;
            lastHubTarget = args.NewFocusedElement is Button || args.NewFocusedElement == topologyFilterBox
                ? args.NewFocusedElement as Control : null;
            pendingHubFocus = null;
        }, RoutingStrategies.Bubble, handledEventsToo: true);
        Activated += (_, _) => Dispatcher.UIThread.Post(() =>
        {
            if (IsActive) RestoreHubFocus();
        }, DispatcherPriority.Background);
    }

    private void ReconcileTopologyFocus(Button? action, StackPanel? list, bool hadFocus)
    {
        if (action == null || action != lastHubTarget
            || (action.IsEffectivelyVisible && TopLevel.GetTopLevel(action) == this)) return;

        // Runtime IDs are scoped to the daemon. A row with the same ID on a
        // different card must never inherit focus, even if this row vanished.
        Button? replacement = null;
        if (action.Tag is string id && list != null && topologyCards.Exists(card => card.RuntimeList == list))
            replacement = list.Children.OfType<Button>().FirstOrDefault(
                row => Equals(row.Tag, id) && row.IsEffectivelyVisible);
        lastHubTarget = replacement;
        pendingHubFocus = (Control?)replacement ?? topologyFilterBox;
        if (hadFocus) RestoreHubFocus();
    }

    private void RestoreHubFocus()
    {
        if (lifetime.IsCancellationRequested || !IsVisible || pendingHubFocus is not { } target) return;
        if (FocusManager?.GetFocusedElement() is { } current && current != body
            && !(current is RefreshSlot slot && slot.Child == target)) return;
        pendingHubFocus = null;
        if (target is Button { IsEnabled: false, IsEffectivelyVisible: true } button
            && TopLevel.GetTopLevel(button) == this)
        {
            ParkHubAction(button);
            return;
        }
        if (TopLevel.GetTopLevel(target) != this || !target.IsEffectivelyVisible
            || !target.Focus(NavigationMethod.Tab)) FocusTopologyFilter();
    }

    private void SuspendHubAction(Button button)
    {
        if (button.IsFocused) ParkHubAction(button);
        else if (button == lastHubTarget) pendingHubFocus = button;
        button.IsEnabled = false;
    }

    private void ParkHubAction(Button button)
    {
        Control waiting = body;
        if (button.Parent is RefreshSlot slot)
        {
            slot.Focusable = true;
            waiting = slot;
        }
        if (waiting.IsFocused || waiting.Focus(NavigationMethod.Tab)) pendingHubFocus = button;
    }

    private void ResumeHubAction(Button button)
    {
        button.IsEnabled = true;
        var slot = button.Parent as RefreshSlot;
        if (pendingHubFocus == button && (body.IsFocused || slot?.IsFocused == true)) RestoreHubFocus();
        if (slot != null) slot.Focusable = false;
    }

    private void OnReadingKeyDown(object? sender, KeyEventArgs args)
    {
        if (lifetime.IsCancellationRequested || args.Handled || args.KeyModifiers != KeyModifiers.None
            || args.Source is not Control { IsFocused: true } source) return;
        var area = source is RefreshSlot ? body : source as ScrollViewer;
        if ((area != statusArea && area != body)
            || !DesktopReadingNavigation.Move(area, args.Key, statusText.FontSize)) return;
        if (area == body) KeepReadingPosition();
        args.Handled = true;
    }

    private void KeepReadingPosition()
    {
        if (pendingHubFocus?.Parent is RefreshSlot { IsFocused: true })
        {
            body.Focus(NavigationMethod.Tab);
            return;
        }
        if (pendingHubFocus == null && (lastHubTarget is not { IsFocused: false } target
            || !DesktopReadingNavigation.OutsideViewport(body, target))) return;
        pendingHubFocus = body.IsFocused ? null : body;
        lastHubTarget = null;
    }
}
