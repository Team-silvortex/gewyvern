using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.VisualTree;

internal static class DesktopReadingNavigation
{
    // A Space release follows focus, which can move between the two halves
    // of a keystroke (Tab, refresh, or a new window). Do not click a new button.
    internal static void GuardSpaceRelease(Window window) =>
        window.AddHandler(InputElement.KeyUpEvent, static (_, args) =>
        {
            if (args.Key == Key.Space && args.Source is Button { ClickMode: ClickMode.Release, IsPressed: false })
                args.Handled = true;
        }, RoutingStrategies.Tunnel);

    internal static void ObserveViewport(ScrollViewer area, Action<bool> onChanged)
    {
        // Two focus moves can share one layout pass. Avalonia reports only
        // the final offset, which can still be based on the earlier layout.
        Vector? focusOffset = null;
        area.AddHandler(InputElement.GotFocusEvent, (_, args) =>
        {
            if (args.NewFocusedElement != area) focusOffset = area.Offset;
        }, RoutingStrategies.Bubble, handledEventsToo: true);
        area.ScrollChanged += (_, change) =>
        {
            if (change.Source != area) return;
            var reading = change.OffsetDelta != default && change.ExtentDelta == default
                && change.ViewportDelta == default && area.Offset != focusOffset;
            focusOffset = null;
            onChanged(reading);
        };
    }

    internal static bool OutsideViewport(ScrollViewer body, Control control) =>
        control.TranslatePoint(default, body) is { } position
        && (position.Y >= body.Viewport.Height || position.Y + control.Bounds.Height <= 0);

    internal static void KeepFocusVisible(ScrollViewer body, bool reading)
    {
        if (!body.IsKeyboardFocusWithin || body.IsFocused
            || TopLevel.GetTopLevel(body)?.FocusManager?.GetFocusedElement() is not Control focused) return;
        // Reflow preserves the current control. A deliberate scroll instead
        // lets the user read without typing into or activating a hidden control.
        if (reading)
        {
            if (OutsideViewport(body, focused)) body.Focus(NavigationMethod.Tab);
        }
        else if (focused.TranslatePoint(default, body) is { } position
            && (position.Y < 0 || position.Y + focused.Bounds.Height > body.Viewport.Height))
            focused.BringIntoView();
    }

    internal static bool Move(IScrollable area, Key key, double fontSize)
    {
        var height = area.Viewport.Height;
        var limit = Math.Max(0, area.Extent.Height - height);
        var position = area.Offset;
        var increment = Math.Min(Math.Ceiling(fontSize * 1.5), height / 3);
        var next = key switch
        {
            Key.Up => position.Y - increment,
            Key.Down => position.Y + increment,
            Key.PageUp => position.Y - PageDistance(area, increment, forward: false),
            Key.PageDown => position.Y + PageDistance(area, increment, forward: true),
            Key.Home => 0,
            Key.End => limit,
            _ => (double?)null,
        };
        if (next is null) return false;
        if (height > 0)
            area.Offset = new Vector(position.X, Math.Clamp(next.Value, 0, limit));
        return true;
    }

    private static double PageDistance(IScrollable area, double overlap, bool forward)
    {
        var height = area.Viewport.Height;
        if (height <= 0 || area is not Visual view) return height;
        const int inset = DesktopReadingVisuals.FocusClearance;
        var edge = forward ? height - inset : inset;
        var distance = height - overlap;
        // Only a line crossing the outgoing edge can be split on both pages.
        // A large heading can need more than half a viewport, unlike normal prose.
        foreach (var block in view.GetVisualDescendants().OfType<TextBlock>())
        {
            if (!block.IsEffectivelyVisible || block.Bounds.Height <= 0
                || block.TranslatePoint(new Point(0, block.Padding.Top), view) is not { } start
                || start.Y >= edge || start.Y + block.Bounds.Height <= edge) continue;
            var top = start.Y;
            foreach (var line in block.TextLayout.TextLines)
            {
                var bottom = top + line.Height;
                if (top < edge && bottom > edge)
                {
                    var fit = forward ? top - inset : height - inset - bottom;
                    if (fit > 0) distance = Math.Min(distance, fit);
                    break;
                }
                top = bottom;
            }
        }
        return distance;
    }
}
