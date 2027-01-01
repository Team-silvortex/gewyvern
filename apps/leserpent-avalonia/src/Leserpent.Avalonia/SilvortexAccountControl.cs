using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

// The verification Hub supplies only an in-memory presentation and click sink.
internal interface ISilvortexAccountActions
{
    SilvortexAccountSnapshot Snapshot { get; }
    event Action<SilvortexAccountSnapshot>? SnapshotChanged;
    void BeginRestore();
    Task SignInAsync();
    void CancelSignIn();
    Task SignOutAsync();
}

internal sealed partial class SilvortexAccountSession : ISilvortexAccountActions { }

internal sealed class SilvortexAccountControl : Border, IDisposable
{
    private readonly DesktopLocalization localization;
    private readonly ISilvortexAccountActions session;
    private readonly TextBlock labelText = new()
    {
        Foreground = LeserpentTheme.Accent,
        FontSize = 10,
        FontWeight = FontWeight.Bold,
        LetterSpacing = 1.3,
        TextWrapping = TextWrapping.Wrap,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly TextBlock identityText = new()
    {
        Foreground = LeserpentTheme.Body,
        FontSize = 13,
        FontWeight = FontWeight.SemiBold,
        TextWrapping = TextWrapping.Wrap,
        MaxLines = 3,
        TextTrimming = TextTrimming.CharacterEllipsis,
    };
    private readonly TextBlock statusText = new()
    {
        Foreground = LeserpentTheme.Muted,
        FontSize = 11,
        TextWrapping = TextWrapping.Wrap,
        MaxWidth = 270,
    };
    private readonly TextBlock accessText = new()
    {
        Foreground = LeserpentTheme.Accent,
        FontSize = 11,
        TextWrapping = TextWrapping.Wrap,
        MaxWidth = 270,
    };
    private readonly Button actionButton = new()
    {
        Padding = new Thickness(12, 7),
        MinWidth = 88,
        HorizontalAlignment = HorizontalAlignment.Right,
    };
    private SilvortexAccountSnapshot snapshot;
    private long revision;
    private bool disposed;

    public SilvortexAccountControl(
        ISilvortexAccountActions session,
        DesktopLocalization localization)
    {
        this.session = session;
        this.localization = localization;
        snapshot = session.Snapshot;
        Background = Brush.Parse("#17150F");
        BorderBrush = LeserpentTheme.PanelBorder;
        BorderThickness = new Thickness(1);
        CornerRadius = new CornerRadius(10);
        Padding = new Thickness(14, 11);
        Width = 300;
        MinWidth = 260;
        MaxWidth = 300;
        VerticalAlignment = VerticalAlignment.Top;

        AutomationProperties.SetAutomationId(statusText, "hub-silvortex-status");
        AutomationProperties.SetAutomationId(accessText, "hub-silvortex-core-access");
        AutomationProperties.SetAutomationId(actionButton, "hub-silvortex-action");
        var marker = new Border
        {
            Background = Brush.Parse("#34230E"),
            CornerRadius = new CornerRadius(12),
            MinWidth = 24,
            MinHeight = 24,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new TextBlock
            {
                Text = "S",
                Foreground = LeserpentTheme.Primary,
                FontSize = 11,
                FontWeight = FontWeight.Bold,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            },
        };
        var labelRow = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("Auto,*"),
            ColumnSpacing = 8,
            Children = { marker, labelText },
        };
        Grid.SetColumn(labelText, 1);
        var body = new StackPanel
        {
            Spacing = 3,
            Children = { identityText, statusText },
        };
        Child = new StackPanel
        {
            Spacing = 9,
            Children = { labelRow, body, actionButton, accessText },
        };

        actionButton.Click += OnAction;
        session.SnapshotChanged += OnSnapshotChanged;
        localization.Changed += OnLocalizationChanged;
        ApplyLocalization();
        session.BeginRestore();
    }

    public IReadOnlyList<Control> AuditedControls => [statusText, accessText, actionButton];

    public void Dispose()
    {
        if (disposed)
        {
            return;
        }
        disposed = true;
        actionButton.Click -= OnAction;
        session.SnapshotChanged -= OnSnapshotChanged;
        localization.Changed -= OnLocalizationChanged;
    }

    public void VerifyLayoutEnvelope()
    {
        Measure(new Size(Width, 360));
        var desired = DesiredSize;
        if (!double.IsFinite(desired.Width)
            || !double.IsFinite(desired.Height)
            || desired.Width <= 0
            || desired.Height <= 0
            || desired.Width > Width
            || desired.Height > 360)
        {
            throw new InvalidDataException(
                "Team Silvortex account controls exceeded their layout envelope");
        }
    }

    public void ProbeLocalizedPresentation(
        string expectedLabel,
        string expectedIdentity,
        string expectedAction,
        string expectedStatus)
    {
        if (labelText.Text != expectedLabel
            || identityText.Text != expectedIdentity
            || actionButton.Content as string != expectedAction
            || statusText.Text != expectedStatus
            || accessText.Text != Text("access.core")
            || AutomationProperties.GetName(accessText) != accessText.Text
            || AutomationProperties.GetName(actionButton) != expectedAction
            || FlowDirection != localization.FlowDirection)
        {
            throw new InvalidDataException(
                "Team Silvortex localized account presentation drifted");
        }
    }

    internal long LeseRevision => Interlocked.Read(ref revision);

    private string? DisplayedAction => snapshot switch
    {
        { Status: SilvortexAccountStatus.AwaitingCallback } => "account-cancel-sign-in",
        { IsSignedIn: true } => "account-sign-out",
        { Phase: SilvortexAccountPhase.SignedOut or SilvortexAccountPhase.Error } => "account-sign-in",
        _ => null,
    };

    internal string? LeseLabel(Window owner, string action)
    {
        if (disposed || !ReferenceEquals(snapshot, session.Snapshot) || DisplayedAction != action
            || TopLevel.GetTopLevel(actionButton) != owner || !actionButton.IsEffectivelyVisible
            || !actionButton.IsEffectivelyEnabled) return null;
        if (AutomationProperties.GetName(actionButton) is not { Length: > 0 } label) return null;
        return action == "account-cancel-sign-in" ? $"{label}: {Text("a11y.sign_in")}" : label;
    }

    private sealed class ConfirmedClick(string action, long revision) : RoutedEventArgs(Button.ClickEvent)
    {
        internal string Action { get; } = action;
        internal long Revision { get; } = revision;
        internal bool Requested { get; set; }
    }

    internal string LeseRequest(Window owner, string action, long expected)
    {
        if (LeseLabel(owner, action) == null || LeseRevision != expected) return "stale";
        var click = new ConfirmedClick(action, expected);
        actionButton.RaiseEvent(click);
        return click.Requested ? "requested" : "stale";
    }

    private void OnAction(object? sender, RoutedEventArgs eventArgs)
    {
        // The button changes meaning. Never turn a stale Cancel click into
        // Sign out while the new account presentation is still queued.
        var current = snapshot;
        if (disposed || !ReferenceEquals(current, session.Snapshot) || DisplayedAction == null
            || !actionButton.IsEffectivelyEnabled) return;
        if (eventArgs is ConfirmedClick click)
        {
            if (click.Action != DisplayedAction || click.Revision != LeseRevision
                || !actionButton.IsEffectivelyVisible) return;
            click.Requested = true;
        }
        Interlocked.Increment(ref revision);
        if (current.Status == SilvortexAccountStatus.AwaitingCallback)
        {
            session.CancelSignIn();
            return;
        }
        _ = current.IsSignedIn
            ? session.SignOutAsync()
            : session.SignInAsync();
    }

    private void OnSnapshotChanged(SilvortexAccountSnapshot value)
    {
        Interlocked.Increment(ref revision);
        if (disposed)
        {
            return;
        }
        Dispatcher.UIThread.Post(() =>
        {
            if (!disposed && ReferenceEquals(value, session.Snapshot))
            {
                // An offer read between notification and presentation cannot
                // inherit a button that only just became available.
                Interlocked.Increment(ref revision);
                Apply(value);
            }
        });
    }

    private void OnLocalizationChanged(object? sender, EventArgs eventArgs)
    {
        if (!disposed)
        {
            ApplyLocalization();
        }
    }

    private void ApplyLocalization()
    {
        FlowDirection = localization.FlowDirection;
        labelText.Text = Text("label");
        accessText.Text = Text("access.core");
        AutomationProperties.SetName(accessText, accessText.Text);
        AutomationProperties.SetHelpText(actionButton, Text("a11y.help"));
        Apply(snapshot);
    }

    private void Apply(SilvortexAccountSnapshot value)
    {
        snapshot = value;
        identityText.Text = value.Phase switch
        {
            SilvortexAccountPhase.Disabled => Text("identity.disabled"),
            SilvortexAccountPhase.SignedOut => Text("identity.signed_out"),
            SilvortexAccountPhase.Working => Text("identity.working"),
            SilvortexAccountPhase.SignedIn => value.DisplayName
                ?? value.Email
                ?? value.Subject
                ?? Text("identity.authenticated"),
            SilvortexAccountPhase.Error => Text("identity.error"),
            _ => Text("identity.unavailable"),
        };
        statusText.Text = value.IsSignedIn
            ? value.Email ?? value.Subject ?? Status(value)
            : Status(value);
        statusText.Foreground = value.Phase == SilvortexAccountPhase.Error
            ? LeserpentTheme.Destructive
            : LeserpentTheme.Muted;
        actionButton.Content = value.Phase switch
        {
            SilvortexAccountPhase.Disabled => Text("action.disabled"),
            SilvortexAccountPhase.Working => Text("action.working"),
            SilvortexAccountPhase.SignedIn => Text("action.signed_in"),
            SilvortexAccountPhase.Error => Text("action.error"),
            _ => Text("action.signed_out"),
        };
        var cancellable = value.Status == SilvortexAccountStatus.AwaitingCallback;
        if (cancellable) actionButton.Content = DesktopConnectionCatalogs.Resolve(localization, "cancel");
        actionButton.IsEnabled = cancellable || value.Phase is
            SilvortexAccountPhase.SignedOut
            or SilvortexAccountPhase.SignedIn
            or SilvortexAccountPhase.Error;
        actionButton.Background = value.IsSignedIn
            ? LeserpentTheme.PanelBorder
            : LeserpentTheme.Accent;
        actionButton.Foreground = value.IsSignedIn
            ? LeserpentTheme.Body
            : Brushes.Black;
        AutomationProperties.SetName(
            actionButton,
            cancellable || !actionButton.IsEnabled ? actionButton.Content?.ToString() : value.IsSignedIn
                ? Text("a11y.sign_out")
                : Text("a11y.sign_in"));
        AutomationProperties.SetName(
            statusText,
            Format("a11y.status", identityText.Text ?? string.Empty, statusText.Text ?? string.Empty));
    }

    private string Status(SilvortexAccountSnapshot value) => value.Status switch
    {
        SilvortexAccountStatus.ConfigurationInvalid =>
            Format("status.configuration_invalid", StatusDetail(value)),
        SilvortexAccountStatus.OverrideRefused => Text("status.override_refused"),
        SilvortexAccountStatus.OptionalBundle => Text("status.optional_bundle"),
        SilvortexAccountStatus.BundleReady => Text("status.bundle_ready"),
        SilvortexAccountStatus.OptionalBuild => Text("status.optional_build"),
        SilvortexAccountStatus.MissingIssuer => Format(
            "status.missing_issuer",
            SilvortexAccountOptions.IssuerEnvironmentVariable),
        SilvortexAccountStatus.DevelopmentReady => Text("status.development_ready"),
        SilvortexAccountStatus.VerificationDisabled => Text("status.verification_disabled"),
        SilvortexAccountStatus.ProofReady => Text("status.proof_ready"),
        SilvortexAccountStatus.OpeningBrowser => Text("status.opening_browser"),
        SilvortexAccountStatus.AwaitingCallback => Text("status.awaiting_callback"),
        SilvortexAccountStatus.SignInFailed =>
            Format("status.sign_in_failed", StatusDetail(value)),
        SilvortexAccountStatus.SigningOut => Text("status.signing_out"),
        SilvortexAccountStatus.SignedOut => Text("status.signed_out"),
        SilvortexAccountStatus.SignOutFailed =>
            Format("status.sign_out_failed", StatusDetail(value)),
        SilvortexAccountStatus.SignInRequired => Text("status.sign_in_required"),
        SilvortexAccountStatus.Restoring => Text("status.restoring"),
        SilvortexAccountStatus.RestoreFailed =>
            Format("status.restore_failed", StatusDetail(value)),
        SilvortexAccountStatus.Authenticated => Text("status.authenticated"),
        SilvortexAccountStatus.Raw => Format("status.raw", Safe(value.Message)),
        _ => throw new InvalidDataException(
            "unsupported Team Silvortex account presentation status"),
    };

    private static string StatusDetail(SilvortexAccountSnapshot value) =>
        Safe(value.StatusDetail ?? value.Message);

    private string Text(string key) => DesktopAccountCatalogs.Resolve(localization, key);

    private string Format(string key, params object[] values) =>
        DesktopAccountCatalogs.Format(localization, key, values);

    private static string Safe(string value) =>
        new(value.Where(character => !char.IsControl(character)).Take(512).ToArray());
}
