using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.LogicalTree;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    private void InstallReviewNavigation(ScrollViewer body, ScrollViewer notes)
    {
        DesktopReadingNavigation.GuardSpaceRelease(this);
        Deactivated += (_, _) => revealRequest = null;
        AddHandler(PointerPressedEvent, (_, _) => revealRequest = null, RoutingStrategies.Tunnel);
        AddHandler(PointerWheelChangedEvent, (_, _) => revealRequest = null, RoutingStrategies.Tunnel);
        var controls = body.GetLogicalDescendants().Concat(controlBar.GetLogicalDescendants());
        foreach (var control in controls.OfType<Control>())
            if (control is Button or ComboBox) control.FocusAdorner = DesktopReadingVisuals.FocusRing;

        body.Focusable = notes.Focusable = true;
        body.IsTabStop = notes.IsTabStop = false;
        body.FocusAdorner = notes.FocusAdorner = DesktopReadingVisuals.FocusRing;
        BindLabels(() => AutomationProperties.SetName(body, Text("open")));
        AutomationProperties.SetLabeledBy(notes, controlStatus);
        notes.ScrollChanged += (_, _) =>
        {
            notes.IsTabStop = notes.ScrollBarMaximum.Y > 0;
            if (!notes.IsTabStop && notes.IsFocused && IsActive && !lifetime.IsCancellationRequested)
            {
                var target = inControl ? endTakeover : takeOver;
                if (!target.IsEffectivelyEnabled || !target.IsEffectivelyVisible || !target.Focus(NavigationMethod.Tab))
                    body.Focus(NavigationMethod.Tab);
            }
        };

        bool CanNavigate() => IsActive && !lifetime.IsCancellationRequested && !protocolMode.IsDropDownOpen
            && !left.Daemons.IsDropDownOpen && !left.Choices.IsDropDownOpen
            && !right.Daemons.IsDropDownOpen && !right.Choices.IsDropDownOpen;

        DesktopReadingNavigation.ObserveViewport(body, reading =>
        {
            if (reading) revealRequest = null;
            body.IsTabStop = body.ScrollBarMaximum.Y > 0;
            if (CanNavigate()) DesktopReadingNavigation.KeepFocusVisible(body, reading);
        });

        Control? lastBodyFocus = null;
        body.AddHandler(GotFocusEvent, (_, args) =>
        {
            lastBodyFocus = args.NewFocusedElement as Control;
            if (lastBodyFocus is TextBox or ComboBox) revealRequest = null;
        }, RoutingStrategies.Bubble, handledEventsToo: true);

        bool TryFocus(Control target) => target.Focusable && target.IsEffectivelyVisible
            && target.IsEffectivelyEnabled && TopLevel.GetTopLevel(target) == this
            && target.Bounds.Width > 0 && target.Bounds.Height > 0 && target.Focus(NavigationMethod.Tab);

        AddHandler(KeyDownEvent, (_, args) =>
        {
            if (args.Key is Key.Tab or Key.F6) revealRequest = null;
            if (args.Handled || args.KeyModifiers != KeyModifiers.None || !CanNavigate()
                || args.Source is not Control { IsFocused: true } source
                || FocusManager?.GetFocusedElement() != source || TopLevel.GetTopLevel(source) != this
                || source is TextBox || source.FindAncestorOfType<TextBox>() != null) return;

            if (args.Key != Key.F6)
            {
                if (source is ScrollViewer area && (area == body || area == notes))
                    args.Handled = DesktopReadingNavigation.Move(area, args.Key, controlStatus.FontSize);
                return;
            }
            if (controlBar.IsKeyboardFocusWithin)
            {
                // Reading elsewhere while in the dock must not rewind the form.
                var restored = lastBodyFocus is { } original && original.GetVisualAncestors().Contains(body)
                    && !DesktopReadingNavigation.OutsideViewport(body, original) && TryFocus(original);
                args.Handled = restored || TryFocus(body);
            }
            else if (body.IsKeyboardFocusWithin && controlBar.IsEffectivelyVisible)
            {
                // Hand-back starts work. Even while draining, never make it the landing target.
                args.Handled = TryFocus(inControl ? endTakeover : takeOver)
                    || controlStatus.IsEffectivelyVisible && TryFocus(notes);
            }
        }, RoutingStrategies.Tunnel);
    }
}
