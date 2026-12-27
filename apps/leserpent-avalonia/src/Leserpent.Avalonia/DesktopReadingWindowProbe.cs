using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Threading;
using Avalonia.VisualTree;

// Run only on shown windows. The detached probe cannot observe native focus or adorner clips.
internal static class DesktopReadingWindowProbe
{
    private static IFocusManager FocusManager(Control control) =>
        TopLevel.GetTopLevel(control)?.FocusManager
        ?? throw new InvalidDataException("Missing reading window focus manager");

    // Avalonia can share a focus manager between top levels. Opened is not an
    // input acknowledgement, especially while macOS is activating a new owner.
    private static Control? InputTarget(Control view)
    {
        if (TopLevel.GetTopLevel(view) is not Window { IsVisible: true } window
            || window.FocusManager?.GetFocusedElement() is not Control focused
            || !focused.IsFocused || !focused.IsEffectivelyVisible || !focused.IsEffectivelyEnabled)
            return null;
        if (TopLevel.GetTopLevel(focused) == window) return focused;
        // A native dropdown has its own PopupRoot. Follow the item to the
        // specific open picker rather than treating any popup as ours.
        return focused is ComboBoxItem
            && ItemsControl.ItemsControlFromItemContainer(focused) is ComboBox { IsDropDownOpen: true } picker
            && TopLevel.GetTopLevel(picker) == window ? focused : null;
    }

    internal static async Task AwaitInitialFocusAsync(Window window, Control expected)
    {
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void Check()
        {
            if (!window.IsVisible) ready.TrySetException(new InvalidDataException("Reading window closed before focus"));
            else if (InputTarget(window) == expected) ready.TrySetResult();
        }
        void Changed(object? sender, EventArgs args) =>
            Dispatcher.UIThread.Post(Check, DispatcherPriority.Background);
        window.Activated += Changed;
        window.Closed += Changed;
        expected.GotFocus += Changed;
        try
        {
            Check();
            await ready.Task.WaitAsync(TimeSpan.FromSeconds(3));
        }
        catch (TimeoutException)
        {
            throw new InvalidDataException($"{window.GetType().Name} did not focus "
                + $"{AutomationProperties.GetAutomationId(expected)} after opening");
        }
        finally
        {
            window.Activated -= Changed;
            window.Closed -= Changed;
            expected.GotFocus -= Changed;
        }
    }

    internal static void VerifyFocus(Control expected)
    {
        expected.UpdateLayout();
        var name = AutomationProperties.GetAutomationId(expected) ?? expected.GetType().Name;
        if (FocusManager(expected).GetFocusedElement() != expected || !expected.IsFocused
            || !expected.IsEffectivelyEnabled || !expected.IsEffectivelyVisible)
            throw new InvalidDataException($"Reading focus did not reach {name}");
        var ring = AdornerLayer.GetAdornerLayer(expected)?.Children.OfType<Border>()
            .SingleOrDefault(c => c.GetValue(AdornerLayer.AdornedElementProperty) == expected);
        if (ring == null || !ring.IsEffectivelyVisible || ring.Bounds.Width <= 0 || ring.Bounds.Height <= 0
            || !new Rect(expected.Bounds.Size).Contains(ring.Bounds)
            || (ring.Clip is { } clip && !clip.Bounds.Contains(ring.Bounds)))
            throw new InvalidDataException($"Missing or clipped reading focus ring on {name}: "
                + $"{ring?.Bounds} in {expected.Bounds.Size}, clip {ring?.Clip?.Bounds}");
    }

    internal static void TabTo(Control expected, bool reverse = false)
    {
        Press(expected, Key.Tab, reverse ? KeyModifiers.Shift : KeyModifiers.None);
        VerifyFocus(expected);
    }

    internal static void CheckPaging(ScrollViewer area, Control focus, string sample,
        bool homeEnd = true)
    {
        area.UpdateLayout();
        var scrolled = DesktopReadabilityProbe.CheckPaging(area, sample, (presenter, key) =>
        {
            Press(area, key);
            VerifyFocus(focus);
            if (area.Offset != presenter.Offset || area.Viewport != presenter.Viewport)
                throw new InvalidDataException($"{sample}: {key} lost the viewer binding");
        }, homeEnd);
        if (!scrolled)
            throw new InvalidDataException($"{sample}: expected a scrollable native sample");
    }

    internal static Action<int> TextScaler(Control view)
    {
        // Keep Fluent presenters mounted. Scale the text owner once, not the
        // template-generated labels that inherit its font size.
        var sizes = view.GetVisualDescendants().OfType<Control>()
            .Where(c => c is TextBlock or Button or ComboBox && c.TemplatedParent == null
                && c.FindAncestorOfType<Button>() == null && c.FindAncestorOfType<ComboBox>() == null)
            .Select(c => (Control: c, Size: c.GetValue(TextBlock.FontSizeProperty))).ToArray();
        return percent =>
        {
            foreach (var (control, size) in sizes)
                control.SetCurrentValue(TextBlock.FontSizeProperty, size * percent / 100);
            view.UpdateLayout();
        };
    }

    internal static async Task<string> VerifySamplesAsync(Window window)
    {
        var original = window.Content;
        var direction = window.FlowDirection;
        var tutorial = window is DesktopTutorialWindow;
        var samples = 0;
        var scrolledFeedback = 0;
        var minimum = double.PositiveInfinity;
        try
        {
            foreach (var locale in DesktopLocalization.OfficialLocales)
            {
                var local = DesktopLocalization.ForVerification(locale.Locale);
                window.FlowDirection = local.FlowDirection;
                foreach (var percent in DesktopReadabilityProbe.TextScales)
                {
                    // Reuse a single real window, yielding between batches so it can close.
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    if (!window.IsVisible) throw new InvalidDataException("Reading check interrupted");
                    for (var index = 0; index < (tutorial ? 6 : 2); index++)
                    {
                        var sample = $"{locale.Locale} {percent}% sample {index + 1}";
                        Control view = tutorial ? DesktopTutorialView.ReadingSample(local, index, window.Close)
                            : DesktopLanguageForm.ReadingSample(local, failed: index == 1, window.Close);
                        try
                        {
                            window.Content = view;
                            window.UpdateLayout();
                            if (percent != 100) TextScaler(view)(percent);
                            foreach (var text in view.GetVisualDescendants().OfType<TextBlock>())
                                if (text.IsEffectivelyVisible && !string.IsNullOrEmpty(text.Text))
                                    DesktopReadabilityProbe.CheckText(text, sample);
                            var height = CheckSample(view, sample, ref scrolledFeedback);
                            if (height < 60) throw new InvalidDataException($"{sample}: no room to read");
                            minimum = Math.Min(minimum, height);
                            samples++;
                        }
                        finally
                        {
                            (view as DesktopLanguageForm)?.Retire();
                        }
                    }
                }
            }
        }
        finally
        {
            if (window.IsVisible)
            {
                window.FlowDirection = direction;
                window.Content = original;
            }
        }
        if (!tutorial && (scrolledFeedback == 0 || scrolledFeedback == samples))
            throw new InvalidDataException("Missing overflowing or short native feedback");
        return $"native_samples={samples}, min_body_height={minimum}, native_page_roundtrip=true"
            + (tutorial ? "" : $", scrolled_feedback={scrolledFeedback}");
    }

    private static double CheckSample(Control view, string sample, ref int scrolledFeedback)
    {
        if (view is DesktopTutorialView lesson)
        {
            lesson.FocusStep();
            var article = lesson.ReadingArea.Viewer;
            CheckPaging(article, lesson.CurrentStepButton, sample, homeEnd: false);
            return article.Viewport.Height;
        }
        var form = (DesktopLanguageForm)view;
        var body = form.FormBody;
        form.FocusChoice();
        VerifyFocus(form.LanguageChoice);
        Press(form, Key.PageUp);
        Press(form, Key.Home);
        CheckPaging(body, body, sample);
        var feedback = form.ReadingArea.Viewer;
        if (feedback.Focusable != (feedback.ScrollBarMaximum.Y > 0))
            throw new InvalidDataException($"{sample}: stale feedback tab stop");
        if (feedback.Focusable)
        {
            feedback.Focus(NavigationMethod.Tab);
            CheckPaging(feedback, feedback, $"{sample} feedback");
            scrolledFeedback++;
        }
        return body.Viewport.Height;
    }

    internal static void Press(Control view, Key key, KeyModifiers modifiers = KeyModifiers.None)
    {
        if (!TryPress(view, key, modifiers))
            throw new InvalidDataException($"{view.GetType().Name} has no owned keyboard target before {key}");
    }

    internal static void ReleaseSpace(Button expected)
    {
        if (InputTarget(expected) != expected)
            throw new InvalidDataException("Space release would not reach the focused button");
        expected.RaiseEvent(new KeyEventArgs { RoutedEvent = InputElement.KeyUpEvent, Key = Key.Space });
        expected.UpdateLayout();
    }

    internal static bool TryPress(Control view, Key key, KeyModifiers modifiers = KeyModifiers.None)
    {
        if (InputTarget(view) is not { } focused) return false;
        var args = new KeyEventArgs { RoutedEvent = InputElement.KeyDownEvent, Key = key, KeyModifiers = modifiers };
        focused.RaiseEvent(args);
        view.UpdateLayout();
        if (!args.Handled)
            throw new InvalidDataException($"{view.GetType().Name} did not handle {key} on {focused.GetType().Name}");
        return true;
    }
}
