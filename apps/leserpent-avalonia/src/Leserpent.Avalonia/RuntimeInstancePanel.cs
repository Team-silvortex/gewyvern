using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Media;

// Keep document order and focus ownership intact when the native card reflows.
// Only adjacent actions share a row. Status text always gets the full width.
internal sealed class RuntimeCardLayout : Panel
{
    protected override Size MeasureOverride(Size availableSize)
    {
        foreach (var child in Children)
            child.Measure(new Size(availableSize.Width, double.PositiveInfinity));
        return LayoutRows(availableSize.Width, arrange: false);
    }

    protected override Size ArrangeOverride(Size finalSize)
    {
        LayoutRows(finalSize.Width, arrange: true);
        return finalSize;
    }

    private Size LayoutRows(double width, bool arrange)
    {
        double x = 0, y = 0, rowHeight = 0, widest = 0;
        foreach (var child in Children)
        {
            if (!child.IsVisible) continue;
            var size = child.DesiredSize;
            if (rowHeight > 0 && (child is not Button || x == 0 || x + size.Width > width))
            {
                y += rowHeight + 7;
                x = rowHeight = 0;
            }
            if (arrange)
                child.Arrange(new Rect(x, y, child is Button ? Math.Min(width, size.Width) : width, size.Height));
            widest = Math.Max(widest, x + size.Width);
            rowHeight = Math.Max(rowHeight, size.Height);
            x = child is Button ? x + size.Width + 10 : 0;
        }
        return new Size(widest, y + rowHeight);
    }
}

// A native slot on the individual fleet card. Its controls are owned by the
// desktop, not part of the daemon's presentation document or its action IDs.
internal sealed class RuntimeInstancePanel : Border
{
    internal const string Session = "rust-web-console"; // stable product ID, not a browser command
    internal const string Unregister = "runtime-unregister";
    private readonly Button create = new()
    {
        Padding = new Thickness(12, 6), FontWeight = FontWeight.SemiBold,
        CornerRadius = new CornerRadius(8), Background = LeserpentTheme.Primary, Foreground = Brushes.Black,
    };
    private readonly Button unregister = new()
    {
        Padding = new Thickness(12, 6), CornerRadius = new CornerRadius(8),
        Foreground = LeserpentTheme.ErrorText, Background = Brushes.Transparent,
        BorderBrush = LeserpentTheme.PanelBorder, BorderThickness = new Thickness(1),
    };
    private readonly TextBlock note = new() { TextWrapping = TextWrapping.Wrap, FontSize = 13 };
    private readonly DesktopLocalization locale;
    private readonly Func<RuntimeInstancePanel, string, Task<ProductResult>> request;
    private sealed class PanelClick(Button target, Func<Task<ProductResult>> visit) : RoutedEventArgs(Button.ClickEvent)
    {
        internal Button Target => target;
        internal Task<ProductResult>? Invocation { get; private set; }
        internal void Invoke() => Invocation ??= visit();
    }
    internal string RuntimeId { get; }
    internal ulong Revision { get; }
    internal string? Feedback { get; private set; }
    internal IEnumerable<Button> Buttons => [create, unregister];

    internal RuntimeInstancePanel(string id, ulong revision, DesktopLocalization locale,
        Func<RuntimeInstancePanel, string, Task<ProductResult>> request)
    {
        RuntimeId = id;
        Revision = revision;
        this.locale = locale;
        this.request = request;
        BorderBrush = LeserpentTheme.PanelBorder;
        BorderThickness = new Thickness(0, 1, 0, 0);
        Padding = new Thickness(0, 10, 0, 0);
        var identity = new TextBlock
        {
            Text = $"{id}  /  #{revision}", Foreground = LeserpentTheme.Muted, FontSize = 13,
            TextWrapping = TextWrapping.Wrap, FlowDirection = FlowDirection.LeftToRight,
        };
        var actions = new WrapPanel { Children = { create, unregister } };
        create.Margin = new Thickness(0, 0, 10, 4);
        unregister.Margin = new Thickness(0, 0, 0, 4);
        create.Content = Label("instance.session");
        unregister.Content = Label("instance.unregister");
        AutomationProperties.SetAutomationId(this, $"instance:{id}:panel");
        AutomationProperties.SetName(this, identity.Text);
        AutomationProperties.SetLiveSetting(note, AutomationLiveSetting.Polite);
        Bind(create, Session);
        Bind(unregister, Unregister);
        Child = new StackPanel { Spacing = 7, Children = { identity, actions, note } };
    }

    private string Label(string key) => DesktopHubCatalogs.Resolve(locale, key);

    private void Bind(Button button, string action)
    {
        AutomationProperties.SetAutomationId(button, $"instance:{RuntimeId}:{action}");
        AutomationProperties.SetName(button, $"{button.Content} / {RuntimeId}");
        button.Click += (_, e) =>
        {
            if (!button.IsEffectivelyEnabled || !button.IsEffectivelyVisible) return;
            if (e is PanelClick click)
            {
                if (click.Target == button) click.Invoke();
            }
            else _ = request(this, action);
        };
    }

    internal void Project(bool available, string? feedback, bool sample)
    {
        create.IsEnabled = unregister.IsEnabled = available;
        Feedback = feedback;
        var detail = feedback != null ? Label(feedback) : "";
        if (sample) detail = $"{Label("instance.sample")} {detail}".Trim();
        note.Text = detail;
        note.IsVisible = detail.Length != 0;
        note.Foreground = feedback switch
        {
            "instance.unknown" or "instance.unavailable" or "instance.changed" => LeserpentTheme.ErrorText,
            "instance.created" or "instance.removed" => LeserpentTheme.Accent,
            _ => LeserpentTheme.Muted,
        };
        AutomationProperties.SetName(note, detail);
    }

    internal Task<ProductResult> InvokeAsync(string action, Func<Task<ProductResult>> visit)
    {
        var button = action switch { Session => create, Unregister => unregister, _ => null };
        if (button == null || !button.IsEffectivelyEnabled || !button.IsEffectivelyVisible)
            return Task.FromResult(new ProductResult("disabled"));
        var click = new PanelClick(button, visit);
        button.BringIntoView();
        button.RaiseEvent(click);
        return click.Invocation ?? Task.FromResult(new ProductResult("disabled"));
    }
}
