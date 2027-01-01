using Avalonia;
using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Automation.Provider;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Media;

// User-only setup. The planner cannot discover this dialog or submit its own key.
internal sealed class TimelineKeyWindow : Window
{
    // PasswordChar masks pixels, not TextBoxAutomationPeer.Value on macOS.
    // Preserve the label and keyboard focus without offering the secret as a value.
    private sealed class SecretEntry : TextBox
    {
        protected override Type StyleKeyOverride => typeof(TextBox);
        protected override AutomationPeer OnCreateAutomationPeer() => new SecretPeer(this);
    }

    private sealed class SecretPeer(SecretEntry owner) : ControlAutomationPeer(owner)
    {
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Edit;
        protected override string GetClassNameCore() => nameof(SecretEntry);
    }

    private readonly SecretEntry secret = new()
    {
        PasswordChar = '\u2022', IsUndoEnabled = false, MaxLength = 4097,
        FlowDirection = FlowDirection.LeftToRight,
    };
    private readonly Button save = new() { IsEnabled = false };
    private readonly Button cancel = new();
    private readonly TextBlock status = new() { Foreground = LeserpentTheme.Destructive, TextWrapping = TextWrapping.Wrap };
    private bool saving;

    internal TimelineKeyWindow(DesktopLocalization locale) : this(locale,
        key => PlatformCredentialVault.Store(OpenAiTimelinePlanner.Service, OpenAiTimelinePlanner.Account, key),
        !string.IsNullOrEmpty(Environment.GetEnvironmentVariable("OPENAI_API_KEY"))) { }

    internal static TimelineKeyWindow ForVerification(DesktopLocalization locale) => new(locale, null, false);

    private TimelineKeyWindow(DesktopLocalization locale, Action<string>? store, bool useEnvironment)
    {
        string Text(string key) => DesktopHubCatalogs.Resolve(locale, "evidence.planner_" + key);
        Title = Text("set_key");
        FlowDirection = locale.FlowDirection;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Width = 470;
        Height = 325;
        MinWidth = 340;
        MinHeight = 225;
        Background = LeserpentTheme.Canvas;
        AutomationProperties.SetName(secret, Title);
        AutomationProperties.SetAutomationId(secret, "timeline-provider-credential");
        secret.IsEnabled = store != null && !useEnvironment;
        save.Content = Text("key_store");
        cancel.Content = locale.Text(DesktopTextKey.Cancel);
        cancel.Click += (_, _) => Close(false);
        secret.TextChanged += (_, _) => save.IsEnabled = store != null && !useEnvironment && !saving && Valid(secret.Text);
        save.Click += async (_, _) =>
        {
            if (store == null || saving || useEnvironment || secret.Text is not { } key || !Valid(key)) return;
            saving = true;
            secret.Text = "";
            save.IsEnabled = secret.IsEnabled = cancel.IsEnabled = false;
            try
            {
                await Task.Run(() => store(key));
                saving = false;
                Close(true);
            }
            catch (Exception error) when (StartupFailure.IsExpected(error))
            {
                saving = false;
                secret.IsEnabled = cancel.IsEnabled = true;
                status.Text = Text("key_failed");
            }
        };
        Closing += (_, e) =>
        {
            if (saving) e.Cancel = true;
            else secret.Text = "";
        };
        Content = new ScrollViewer
        {
            Content = new StackPanel
            {
                Margin = new Thickness(18), Spacing = 12,
                Children =
                {
                    new TextBlock
                    {
                        Text = Text(useEnvironment ? "key_environment" : "key_scope"),
                        TextWrapping = TextWrapping.Wrap, Foreground = LeserpentTheme.Body,
                    },
                    new TextBlock
                    {
                        Text = $"{OpenAiTimelinePlanner.Service} / {OpenAiTimelinePlanner.Account}",
                        TextWrapping = TextWrapping.Wrap, Foreground = LeserpentTheme.Muted,
                    },
                    secret, new WrapPanel { Children = { save, cancel } }, status,
                },
            },
        };
    }

    private static bool Valid(string? key) => key is { Length: >= 16 and <= 4096 }
        && key.StartsWith("sk-", StringComparison.Ordinal) && key.All(c => c is >= '!' and <= '~');

    internal static async Task ProbeAsync(Window owner, DesktopLocalization locale)
    {
        const string sample = "sk-offline-example-only";
        var writes = 0;
        var setup = new TimelineKeyWindow(locale, value =>
        {
            if (value == sample) writes++;
        }, false);
        var finished = setup.ShowDialog<bool>(owner);
        if (setup.secret.PasswordChar == default || setup.secret.IsUndoEnabled
            || Valid(sample + " ") || Valid("not a key") || Valid(sample + new string('x', 4096)))
            throw new InvalidDataException("Credential form is not isolated");
        setup.secret.Text = sample;
        var peer = ControlAutomationPeer.CreatePeerForElement(setup.secret);
        if (peer is IValueProvider || peer.GetName() != setup.Title || !peer.IsKeyboardFocusable())
            throw new InvalidDataException("The credential must be labelled, focusable and value-free");
        await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(() => { },
            Avalonia.Threading.DispatcherPriority.Background);
        if (!setup.save.IsEnabled) throw new InvalidDataException("Credential form unavailable");
        setup.save.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!await finished || writes != 1 || !string.IsNullOrEmpty(setup.secret.Text))
            throw new InvalidDataException("Credential form did not clear after saving");
        setup = new TimelineKeyWindow(locale, _ => writes++, false);
        finished = setup.ShowDialog<bool>(owner);
        setup.secret.Text = sample;
        setup.cancel.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (await finished || writes != 1 || !string.IsNullOrEmpty(setup.secret.Text))
            throw new InvalidDataException("Cancelled credential form retained a value");
        setup = new TimelineKeyWindow(locale, _ => writes++, true);
        finished = setup.ShowDialog<bool>(owner);
        setup.secret.Text = sample;
        setup.save.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (setup.secret.IsEnabled || setup.save.IsEnabled || setup.saving || finished.IsCompleted)
            throw new InvalidDataException("Environment override allowed a key replacement");
        setup.cancel.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (await finished || writes != 1 || !string.IsNullOrEmpty(setup.secret.Text))
            throw new InvalidDataException("Environment override modified the vault");
    }
}
