using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

// This modal is deliberately not a Lese route. The original owner must still
// revalidate the target and its revision after a positive answer.
internal sealed class DesktopLeseConsent : Window
{
    private readonly string request;
    private readonly Button decline = new();
    private readonly Button allow = new();
    private readonly TextBox? target;

    private DesktopLeseConsent(DesktopLocalization locale, string action, string label,
        string? requiredId, string? decision)
    {
        request = action;
        Title = decision ?? DesktopHubCatalogs.Resolve(locale, "lese.request");
        FlowDirection = locale.FlowDirection;
        Background = LeserpentTheme.Canvas;
        FontFamily = DesktopReadingVisuals.Font;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Width = 452;
        MinWidth = 320;
        Height = 294;
        MinHeight = 240;
        CanMinimize = false;
        var details = new TextBlock
        {
            Text = label, TextWrapping = TextWrapping.Wrap,
            Foreground = LeserpentTheme.Body, FontSize = 15,
        };
        AutomationProperties.SetName(details, label);
        decline.Content = locale.Text(DesktopTextKey.Cancel);
        allow.Content = decision ?? DesktopHubCatalogs.Resolve(locale, "lese.once");
        var review = new StackPanel { Spacing = 12, Children = { details } };
        if (requiredId != null)
        {
            Height = 384;
            target = new TextBox { MaxLength = 129, FlowDirection = FlowDirection.LeftToRight };
            AutomationProperties.SetName(target, DesktopRegistrationCatalogs.Resolve(locale, "runtime_id.label"));
            AutomationProperties.SetAutomationId(target, "instance-confirm-id");
            allow.IsEnabled = false;
            allow.Background = LeserpentTheme.Destructive;
            allow.Foreground = Brushes.White;
            target.PropertyChanged += (_, e) =>
            {
                if (e.Property == TextBox.TextProperty) allow.IsEnabled = target.Text == requiredId;
            };
            review.Children.Add(target);
        }
        decline.Click += (_, _) => Close(false);
        allow.Click += (_, _) => Close(requiredId == null || target?.Text == requiredId);
        KeyDown += (_, e) =>
        {
            if (e.Key != Key.Escape) return;
            e.Handled = true;
            Close(false);
        };
        Opened += (_, _) => decline.Focus();
        var buttons = new WrapPanel
        {
            HorizontalAlignment = HorizontalAlignment.Right,
            Children = { decline, allow },
        };
        decline.Margin = new Thickness(0, 0, 8, 4);
        var message = new ScrollViewer { Content = review, Margin = new Thickness(0, 0, 0, 16) };
        DockPanel.SetDock(buttons, Dock.Bottom);
        Content = new DockPanel { Margin = new Thickness(20), Children = { buttons, message } };
    }

    // A disappearing owner after approval is not a user cancellation.
    internal static async Task<string?> RejectionAsync(Window owner, string action, string label,
        string? requiredId = null, string? decision = null)
    {
        var locale = owner switch
        {
            HubWindow hub => hub.ConsentLocale,
            SavedEvidenceWindow review => review.ConsentLocale,
            RemoteMainWindow main => main.ProductLocale,
            RemoteOrchestraWorkspaceWindow { Owner: RemoteMainWindow session } => session.ProductLocale,
            _ => null,
        };
        if (locale == null || !owner.IsVisible || !owner.IsEffectivelyEnabled
            || owner.WindowState == WindowState.Minimized || string.IsNullOrWhiteSpace(label)) return "disabled";
        var prompt = new DesktopLeseConsent(locale, action, label, requiredId, decision);
        var accepted = await prompt.ShowDialog<bool>(owner);
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (!owner.IsVisible || !owner.IsEffectivelyEnabled || owner.WindowState == WindowState.Minimized)
            return "superseded";
        return accepted ? null : "cancelled";
    }

    // Only the built-in, disposable fixture can drive the human half of this
    // handshake. Never available to either production or --stdio scripts.
    internal static bool RespondForProbe(Window owner, string action, bool accept, string? typed = null)
    {
        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not ["--verify-desktop-lese", "--review", _]) return false;
        var prompt = desktop.Windows.OfType<DesktopLeseConsent>()
            .SingleOrDefault(w => w.Owner == owner && w.request == action && w.IsVisible);
        if (prompt == null || prompt.TryGetPlatformHandle() == null) return false;
        if (typed != null)
        {
            if (prompt.target == null) return false;
            prompt.target.Text = typed;
        }
        var choice = accept ? prompt.allow : prompt.decline;
        if (!choice.IsEffectivelyEnabled || !choice.IsEffectivelyVisible) return false;
        choice.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return true;
    }
}

internal sealed partial class HubWindow
{
    internal DesktopLocalization ConsentLocale => localization;
}

internal sealed partial class SavedEvidenceWindow
{
    internal DesktopLocalization ConsentLocale => locale;

    private async Task<string?> ConfirmReviewLeseAsync(string action, string label)
    {
        if (Owner is not HubWindow hub) return "disabled";
        var windows = hub.LeseWindowRevision;
        var observed = LeseRevision;
        var epoch = reviewEpoch;
        if (await DesktopLeseConsent.RejectionAsync(this, action, label) is { } reason) return reason;
        if (lifetime.IsCancellationRequested || Owner != hub || hub.LeseWindowRevision != windows + 1
            || LeseRevision != observed || epoch != reviewEpoch
            || reviewOwner != ReviewOwner.Ready || !form.IsEnabled) return "superseded";
        return null;
    }
}
