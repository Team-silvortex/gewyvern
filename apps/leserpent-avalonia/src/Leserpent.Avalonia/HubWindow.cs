using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

internal sealed partial class HubWindow : Window
{
    private const int MaxVisibleRuntimesPerDaemon = 6;
    private static readonly IReadOnlyList<ProductCapability> HubOpenSourceCoreCapabilities =
    [
        ProductCapability.FleetTopology,
        ProductCapability.LocalOrchestra,
        ProductCapability.DaemonConnection,
        ProductCapability.ReverseDeployment,
        ProductCapability.DaemonRetirement,
        ProductCapability.GewyvernProvisioning,
        ProductCapability.GewyvernRetirement,
        ProductCapability.RuntimeWorkspace,
        ProductCapability.RuntimeMutation,
        ProductCapability.RuntimeDebugger,
        ProductCapability.LeselangAutomation,
        ProductCapability.DiagnosticExport,
        ProductCapability.LanguageManagement,
        ProductCapability.LearningCenter,
    ];
    private readonly List<Control> auditedControls = [];
    private readonly List<DaemonTopologyCard> topologyCards = [];
    private Action? updateRule;
    private readonly RemoteTopologyRefreshCoordinator topologyRefresh = new();
    private readonly CancellationTokenSource lifetime = new();
    private Task<RemoteTopologyRefreshSummary>? refreshAllPresentationOperation;
    private bool operatorRefreshRequested;
    private long statusRevision;
    private long refreshAllStatusRevision;
    private string projectedFilter = string.Empty;
    private readonly DispatcherTimer topologyRefreshTimer = new()
    {
        Interval = TimeSpan.FromSeconds(30),
    };
    private readonly DispatcherTimer topologyFilterTimer = new()
    {
        Interval = TimeSpan.FromMilliseconds(160),
    };
    private readonly int daemonCardCount;
    private readonly int expectedAuditedControlCount;
    private readonly DesktopLocalization localization;
    private readonly List<Action> labelBindings = [];
    private DesktopHubText? statusPresentation;
    private readonly SilvortexAccountControl accountControl;
    private readonly StackPanel topologyRoot = new() { Spacing = 10 };
    private readonly TextBox topologyFilterBox = new()
    {
        MaxLength = RemoteRuntimeSearch.MaxFilterLength,
        PlaceholderText = string.Empty,
    };
    private readonly Button clearTopologyFilterButton = new()
    {
        Content = string.Empty,
        IsVisible = false,
        Padding = new Thickness(12, 7),
    };
    private readonly Button refreshAllTopologyButton = new()
    {
        Content = string.Empty,
        Padding = new Thickness(12, 7),
    };
    private static Button HomeAction() => new()
    {
        MinHeight = 40,
        Padding = new Thickness(10, 8),
        HorizontalAlignment = HorizontalAlignment.Stretch,
        VerticalAlignment = VerticalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Center,
        VerticalContentAlignment = VerticalAlignment.Center,
        ContentTemplate = DesktopReadingVisuals.WrappingText,
        FocusAdorner = DesktopReadingVisuals.FocusRing,
    };
    private readonly Button tutorialButton = HomeAction();
    private readonly Button languageButton = HomeAction();
    private readonly Button compare = HomeAction();
    private readonly Button addButton = HomeAction();
    private readonly Button deployButton = HomeAction();
    private readonly Button retireDaemonButton;
    private readonly Button provisionButton;
    private readonly Button retireButton;
    private readonly TextBlock gettingStartedTitle = new()
    {
        Foreground = LeserpentTheme.Primary,
        FontSize = 20,
        FontWeight = FontWeight.Bold,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock gettingStartedBody = new()
    {
        Foreground = LeserpentTheme.Body,
        FontSize = 13,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly Expander advancedLifecycleActions = new()
    {
        IsExpanded = false,
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Left,
    };
    private readonly Border gettingStartedCard;
    private Button? localStartButton;
    private readonly TextBlock topologyFilterSummary = new()
    {
        Foreground = LeserpentTheme.Muted,
        FontSize = 12,
        FontWeight = FontWeight.SemiBold,
        TextWrapping = TextWrapping.Wrap,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly Border topologyFilterEmpty = new()
    {
        Background = LeserpentTheme.Panel,
        BorderBrush = LeserpentTheme.PanelBorder,
        BorderThickness = new Thickness(1),
        CornerRadius = new CornerRadius(10),
        IsVisible = false,
        Padding = new Thickness(18, 15),
        Child = new TextBlock
        {
            Text = string.Empty,
            Foreground = LeserpentTheme.Muted,
            TextWrapping = TextWrapping.Wrap,
        },
    };
    private readonly TextBlock statusText = new()
    {
        FontSize = 13,
        FontWeight = FontWeight.SemiBold,
        TextWrapping = TextWrapping.Wrap,
        IsVisible = false,
    };
    private readonly ScrollViewer statusArea = new()
    {
        MaxHeight = 112,
        Focusable = false,
        IsTabStop = true,
        FocusAdorner = DesktopReadingVisuals.FocusRing,
        HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled,
    };

    public HubWindow(
        IReadOnlyList<DesktopDaemonConnection> connections,
        bool localSupported,
        string? initialError,
        Func<string?> openLocal,
        Func<DesktopDaemonConnection, string?> openRemote,
        Func<RemoteRuntimeProjection, ulong, string?> openLocalRuntime,
        Func<DesktopDaemonConnection, RemoteRuntimeProjection, ulong, string?>
            openRemoteRuntime,
        Func<CancellationToken, Task<RemoteTopologySnapshot>> loadLocalTopology,
        Func<DesktopDaemonConnection, CancellationToken, Task<RemoteTopologySnapshot>>
            loadRemoteTopology,
        Action deployDaemon,
        Action retireDaemon,
        Action provisionRuntime,
        Action retireRuntime,
        Action addConnection,
        Action<DesktopDaemonConnection> manageConnection,
        Action openTutorial,
        Action openLanguage,
        DesktopLocalization localization,
        ISilvortexAccountActions accountSession,
        HubCaptureReader? captureReader = null,
        TimelineReviewStore? reviews = null)
    {
        this.localization = localization;
        ProductAccessPolicy.RequireCompleteOpenSourceCore(HubOpenSourceCoreCapabilities);
        daemonCardCount = connections.Count + (localSupported ? 1 : 0);
        expectedAuditedControlCount = 18 + daemonCardCount + connections.Count * 3 + (localSupported ? 3 : 0);
        refreshAllTopologyButton.IsEnabled = daemonCardCount > 0;
        Title = "Leserpent / Hub";
        Width = 900;
        Height = 680;
        MinWidth = 680;
        MinHeight = 520;
        SizeToContent = SizeToContent.Manual;
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        CanResize = true;
        Background = LeserpentTheme.Canvas;
        FontFamily = new FontFamily("Avenir Next, Segoe UI, sans-serif");
        FlowDirection = localization.FlowDirection;

        AutomationProperties.SetAutomationId(addButton, "hub-add-daemon");
        BindAction(addButton, DesktopTextKey.AddDaemon, "a11y.add_daemon");
        auditedControls.Add(addButton);
        BindClick(addButton, addConnection);

        AutomationProperties.SetAutomationId(deployButton, "hub-deploy-daemon");
        BindAction(deployButton, DesktopTextKey.DeployDaemon, "a11y.deploy_daemon");
        auditedControls.Add(deployButton);
        BindClick(deployButton, deployDaemon);

        retireDaemonButton = new Button
        {
            Background = LeserpentTheme.Destructive,
            Foreground = Brushes.White,
            FontWeight = FontWeight.SemiBold,
            Padding = new Thickness(17, 9),
            Margin = new Thickness(0, 0, 8, 8),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(retireDaemonButton, "hub-retire-daemon");
        BindAction(retireDaemonButton, DesktopTextKey.RetireDaemon, "a11y.retire_daemon");
        auditedControls.Add(retireDaemonButton);
        BindClick(retireDaemonButton, retireDaemon);

        provisionButton = new Button
        {
            Padding = new Thickness(17, 9),
            Margin = new Thickness(0, 0, 8, 8),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(provisionButton, "hub-provision-gewyvern");
        BindAction(provisionButton, DesktopTextKey.ProvisionGewyvern, "a11y.provision_runtime");
        auditedControls.Add(provisionButton);
        BindClick(provisionButton, provisionRuntime);

        retireButton = new Button
        {
            Background = LeserpentTheme.Destructive,
            Foreground = Brushes.White,
            FontWeight = FontWeight.SemiBold,
            Padding = new Thickness(17, 9),
            Margin = new Thickness(0, 0, 8, 8),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(retireButton, "hub-retire-gewyvern");
        BindAction(retireButton, DesktopTextKey.RetireGewyvern, "a11y.retire_runtime");
        auditedControls.Add(retireButton);
        BindClick(retireButton, retireRuntime);

        AutomationProperties.SetAutomationId(tutorialButton, "hub-open-tutorial");
        BindLabels(() =>
        {
            tutorialButton.Content = localization.Text(DesktopTextKey.QuickTour);
            AutomationProperties.SetName(tutorialButton, HubText("a11y.tutorial"));
            AutomationProperties.SetHelpText(tutorialButton, HubText("help.tutorial"));
            ToolTip.SetTip(tutorialButton, HubText("tooltip.tutorial"));
            languageButton.Content = localization.Text(DesktopTextKey.Language);
            AutomationProperties.SetName(languageButton, localization.Text(DesktopTextKey.LanguagePreference));
            AutomationProperties.SetHelpText(languageButton, localization.Text(DesktopTextKey.AppliesImmediately));
        });
        auditedControls.Add(tutorialButton);
        BindClick(tutorialButton, openTutorial);

        AutomationProperties.SetAutomationId(languageButton, "hub-open-language");
        auditedControls.Add(languageButton);
        BindClick(languageButton, openLanguage);

        // Keep the two entry points together even when their captions wrap.
        var gettingStartedActions = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("*,*"),
            ColumnSpacing = 8,
        };
        if (localSupported)
        {
            var startLocalButton = HomeAction();
            localStartButton = startLocalButton;
            AutomationProperties.SetAutomationId(
                startLocalButton,
                "hub-start-local-orchestra");
            auditedControls.Add(startLocalButton);
            BindClick(startLocalButton, () => OpenDaemon(openLocal, startLocalButton, null));
            gettingStartedActions.Children.Add(startLocalButton);
        }
        else
        {
            gettingStartedActions.Children.Add(addButton);
        }
        var primary = localStartButton ?? addButton;
        primary.Background = LeserpentTheme.Accent;
        primary.Foreground = Brushes.Black;
        primary.FontWeight = FontWeight.SemiBold;

        compare.Background = LeserpentTheme.Panel;
        compare.Foreground = LeserpentTheme.Primary;
        compare.BorderBrush = LeserpentTheme.Accent;
        compare.BorderThickness = new Thickness(1);
        compare.FontWeight = FontWeight.SemiBold;
        AutomationProperties.SetAutomationId(compare, "hub-compare-saved");
        BindLabels(() =>
        {
            compare.Content = HubText("evidence.open");
            AutomationProperties.SetName(compare, HubText("evidence.open"));
            SetActionGuidance(compare, HubText("evidence.intro"));
        });
        auditedControls.Add(compare);
        compare.Click += async (_, _) =>
        {
            if (!CanInvoke(compare)) return;
            // A scheduled refresh would invalidate the selected transports
            // while their owner is blocked by this modal dialog.
            topologyRefreshTimer.Stop();
            try
            {
                LeseReview = new SavedEvidenceWindow(localization, CaptureChoices(captureReader), reviews);
                await LeseReview.ShowDialog(this);
            }
            finally
            {
                LeseReview = null;
                if (!lifetime.IsCancellationRequested) topologyRefreshTimer.Start();
            }
        };
        Grid.SetColumn(compare, 1);
        gettingStartedActions.Children.Add(compare);

        var setupActions = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse(localSupported ? "*,*,*" : "*,*"),
            ColumnSpacing = 8,
            Children = { tutorialButton },
        };
        if (localSupported)
        {
            Grid.SetColumn(addButton, 1);
            setupActions.Children.Add(addButton);
        }
        Grid.SetColumn(deployButton, setupActions.Children.Count);
        setupActions.Children.Add(deployButton);

        advancedLifecycleActions.Content = new WrapPanel
        {
            Orientation = Orientation.Horizontal,
            HorizontalAlignment = HorizontalAlignment.Left,
            Children = { provisionButton, retireButton, retireDaemonButton },
        };
        AutomationProperties.SetAutomationId(
            advancedLifecycleActions,
            "hub-advanced-lifecycle");
        auditedControls.Add(advancedLifecycleActions);

        gettingStartedCard = new Border
        {
            Background = Brush.Parse("#2A2113"),
            BorderBrush = LeserpentTheme.Accent,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(12),
            Padding = new Thickness(14, 12),
            Child = new StackPanel
            {
                Spacing = 8,
                Children =
                {
                    gettingStartedTitle,
                    gettingStartedActions,
                    setupActions,
                    gettingStartedBody,
                    advancedLifecycleActions,
                },
            },
        };
        AutomationProperties.SetAutomationId(gettingStartedCard, "hub-getting-started");
        auditedControls.Add(gettingStartedCard);
        BindLabels(ApplyGettingStartedLocalization);

        var masthead = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("*,Auto"),
            ColumnSpacing = 12,
            Children =
            {
                new TextBlock
                {
                    Text = "LESERPENT",
                    Foreground = LeserpentTheme.Accent,
                    FontSize = 13,
                    FontWeight = FontWeight.Bold,
                    LetterSpacing = 2.2,
                    VerticalAlignment = VerticalAlignment.Center,
                },
                languageButton,
            },
        };
        Grid.SetColumn(languageButton, 1);

        accountControl = new SilvortexAccountControl(accountSession, localization);
        auditedControls.AddRange(accountControl.AuditedControls);
        ConfigureTopologyFilter();
        var headingIdentity = new StackPanel
        {
            Spacing = 5,
            Children =
            {
                BindText(DesktopTextKey.ControlTopology, new TextBlock
                {
                    Foreground = LeserpentTheme.Primary,
                    FontSize = 31,
                    FontWeight = FontWeight.Bold,
                    TextWrapping = TextWrapping.Wrap,
                }),
                BindText(DesktopTextKey.HubSubcopy, new TextBlock
                {
                    Foreground = LeserpentTheme.Muted,
                    FontSize = 13,
                    TextWrapping = TextWrapping.Wrap,
                }),
            },
        };
        var topologyHeading = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("*,Auto"),
            ColumnSpacing = 20,
            Children = { headingIdentity, accountControl },
        };
        Grid.SetColumn(accountControl, 1);

        var client = new Border();
        BindLabels(() => client.Child = CreateClientRoot(connections.Count, localSupported));
        topologyRoot.Children.Add(client);

        var branch = new Border
        {
            Width = 2,
            Height = 18,
            Background = LeserpentTheme.PanelBorder,
            HorizontalAlignment = HorizontalAlignment.Left,
            Margin = new Thickness(27, 0, 0, 0),
        };
        topologyRoot.Children.Add(branch);
        topologyRoot.Children.Add(topologyFilterEmpty);

        if (localSupported)
        {
            topologyRoot.Children.Add(CreateDaemonCard(
                null,
                openLocal,
                openLocalRuntime,
                loadLocalTopology,
                null));
        }

        foreach (var connection in connections)
        {
            var captured = connection;
            topologyRoot.Children.Add(CreateDaemonCard(
                connection,
                () => openRemote(captured),
                (runtime, revision) => openRemoteRuntime(captured, runtime, revision),
                cancellationToken => loadRemoteTopology(captured, cancellationToken),
                () => manageConnection(captured)));
        }

        if (!localSupported && connections.Count == 0)
        {
            topologyRoot.Children.Add(new Border
            {
                Background = LeserpentTheme.Panel,
                BorderBrush = LeserpentTheme.PanelBorder,
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(10),
                Padding = new Thickness(20),
                Child = BindText(DesktopTextKey.NoAuthorities, new TextBlock
                {
                    Foreground = LeserpentTheme.Muted,
                    TextWrapping = TextWrapping.Wrap,
                }),
            });
        }

        AutomationProperties.SetAutomationId(statusText, "hub-status");
        AutomationProperties.SetLiveSetting(statusText, AutomationLiveSetting.Polite);
        if (string.IsNullOrWhiteSpace(initialError))
        {
            SetStatus(
                DesktopHubPresentation.Text("status.ready", daemonCardCount),
                LeserpentTheme.Muted);
        }
        else
        {
            SetOpaqueStatus(initialError, LeserpentTheme.ErrorText);
        }
        auditedControls.Add(statusText);

        var topologyFilterActions = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = 8,
            Children = { clearTopologyFilterButton, new RefreshSlot(refreshAllTopologyButton) },
        };
        var topologyFilter = new Grid
        {
            RowDefinitions = RowDefinitions.Parse("Auto,Auto"),
            ColumnDefinitions = ColumnDefinitions.Parse("*,Auto"),
            RowSpacing = 6,
            ColumnSpacing = 10,
            Children =
            {
                topologyFilterBox,
                topologyFilterActions,
                topologyFilterSummary,
            },
        };
        Grid.SetColumn(topologyFilterActions, 1);
        Grid.SetRow(topologyFilterSummary, 1);
        Grid.SetColumnSpan(topologyFilterSummary, 2);

        // Keep a single scroll path from the first action to the last card.
        // A fixed header plus a wrapped onboarding panel can exceed the window.
        body = new ScrollViewer
        {
            Focusable = true,
            IsTabStop = false,
            FocusAdorner = DesktopReadingVisuals.FocusRing,
            HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled,
            Content = new StackPanel
            {
                Spacing = 12,
                Children = { masthead, gettingStartedCard, topologyHeading, topologyFilter, topologyRoot },
            },
        };
        statusArea.Background = LeserpentTheme.Panel;
        statusArea.Content = new Border { Margin = new Thickness(12, 8), Child = statusText };
        BindLabels(() =>
        {
            AutomationProperties.SetName(body, localization.Text(DesktopTextKey.ControlTopology));
            AutomationProperties.SetName(statusArea, HubText("a11y.status"));
        });
        DesktopReadingNavigation.ObserveViewport(body, reading =>
        {
            if (lifetime.IsCancellationRequested) return;
            if (reading) KeepReadingPosition();
            DesktopReadingNavigation.KeepFocusVisible(body, reading);
        });
        statusArea.ScrollChanged += (_, _) =>
        {
            if (lifetime.IsCancellationRequested) return;
            var overflow = statusArea.ScrollBarMaximum.Y > 0;
            if (!overflow && statusArea.IsFocused) body.Focus(NavigationMethod.Tab);
            statusArea.Focusable = overflow;
        };
        AddHandler(KeyDownEvent, OnReadingKeyDown, RoutingStrategies.Tunnel);
        Grid.SetRow(statusArea, 1);
        Content = new Grid
        {
            RowDefinitions = RowDefinitions.Parse("*,Auto"),
            RowSpacing = 10,
            Margin = new Thickness(20, 16),
            Children = { body, statusArea },
        };
        ApplyTopologyFilter();

        topologyFilterBox.PropertyChanged += (_, change) =>
        {
            if (change.Property == TextBox.TextProperty) LeseRevision++;
        };
        advancedLifecycleActions.PropertyChanged += (_, change) =>
        {
            if (change.Property == Expander.IsExpandedProperty) LeseRevision++;
        };
        localization.Changed += OnLanguageChanged;
        TrackTopologyFocus();
        DesktopReadingNavigation.GuardSpaceRelease(this);
        KeyDown += OnHubKeyDown;
        topologyRefreshTimer.Tick += (_, _) => ObserveTopologyOperation(
            RefreshAllTopologiesAsync(TopologyRefreshTrigger.Periodic));
        topologyFilterTimer.Tick += (_, _) => ApplyTopologyFilter();
        Opened += (_, _) =>
        {
            topologyRefreshTimer.Start();
            ObserveTopologyOperation(
                RefreshAllTopologiesAsync(TopologyRefreshTrigger.Startup));
        };
        Closed += (_, _) =>
        {
            localization.Changed -= OnLanguageChanged;
            KeyDown -= OnHubKeyDown;
            topologyFilterBox.TextChanged -= OnTopologyFilterChanged;
            topologyFilterBox.KeyDown -= OnTopologyFilterKeyDown;
            topologyRefreshTimer.Stop();
            topologyFilterTimer.Stop();
            lifetime.Cancel();
            accountControl.Dispose();
        };
    }

    public void VerifyLayoutEnvelope()
    {
        if (Content is not Control root)
        {
            throw new InvalidDataException("Hub window has no control root");
        }
        root.Measure(new Size(MinWidth, MinHeight));
        var desired = root.DesiredSize;
        if (!double.IsFinite(desired.Width)
            || !double.IsFinite(desired.Height)
            || desired.Width <= 0
            || desired.Height <= 0
            || desired.Width > MinWidth
            || desired.Height > MinHeight)
        {
            throw new InvalidDataException("Hub controls exceeded their minimum layout envelope");
        }
        accountControl.VerifyLayoutEnvelope();
    }

    public void ProbeLocalizedAccountPresentation(
        string expectedLabel,
        string expectedIdentity,
        string expectedAction,
        string expectedStatus) => accountControl.ProbeLocalizedPresentation(
            expectedLabel,
            expectedIdentity,
            expectedAction,
            expectedStatus);

    public void ProbeLocalizedDynamicPresentation(
        RemoteTopologySnapshot snapshot)
    {
        ArgumentNullException.ThrowIfNull(snapshot);
        foreach (var card in topologyCards)
        {
            card.State.Accept(snapshot);
        }
        ApplyTopologyFilter();
        SetStatus(
            DesktopHubPresentation.Text("status.ready", daemonCardCount),
            LeserpentTheme.Muted);

        var expectedFilter = HubFormat(
            "filter.all",
            daemonCardCount,
            daemonCardCount * snapshot.Runtimes.Count);
        var expectedAuthority = snapshot.Health is { } health
            ? DesktopHubPresentation.AuthorityHealth(health).Resolve(localization)
            : throw new InvalidDataException(
                "localized Hub probe requires authority health proof");
        if (topologyFilterSummary.Text != expectedFilter
            || statusText.Text != HubFormat("status.ready", daemonCardCount))
        {
            throw new InvalidDataException(
                "localized Hub summary presentation drifted");
        }

        foreach (var card in topologyCards)
        {
            var state = card.State.State;
            var expectedSummary = DesktopHubPresentation.TopologySummary(
                state,
                snapshot.Runtimes.Count,
                automationName: false,
                card.Name).Resolve(localization);
            var expectedSummaryName = DesktopHubPresentation.TopologySummary(
                state,
                snapshot.Runtimes.Count,
                automationName: true,
                Safe(card.Name)).Resolve(localization);
            var expectedAuthorityName = HubFormat(
                "a11y.authority",
                Safe(card.Name),
                expectedAuthority);
            var rows = card.RuntimeList.Children.OfType<Button>().ToArray();
            if (card.Summary.Text != expectedSummary
                || AutomationProperties.GetName(card.Summary) != expectedSummaryName
                || card.AuthoritySummary.Text != expectedAuthority
                || AutomationProperties.GetName(card.AuthoritySummary)
                    != expectedAuthorityName
                || rows.Length != snapshot.Runtimes.Count)
            {
                throw new InvalidDataException(
                    "localized Hub daemon-card presentation drifted");
            }

            for (var index = 0; index < rows.Length; index++)
            {
                var runtime = snapshot.Runtimes[index];
                var expectedStatus = DesktopHubPresentation.RuntimeStatus(runtime)
                    .Resolve(localization);
                var status = (rows[index].Content as Grid)?.Children
                    .OfType<TextBlock>()
                    .SingleOrDefault();
                if (status?.Text != expectedStatus
                    || AutomationProperties.GetName(rows[index]) != HubFormat(
                        "a11y.open_runtime",
                        Safe(runtime.Name),
                        Safe(runtime.Id),
                        expectedStatus))
                {
                    throw new InvalidDataException(
                        "localized Hub runtime-row presentation drifted");
                }
            }
        }
    }

    public void ProbeDynamicTextBounds(RemoteTopologySnapshot baseline)
    {
        ArgumentNullException.ThrowIfNull(baseline);
        var longName = new string('W', 4096);
        var longId = new string('r', 128);
        var stress = new RemoteTopologySnapshot(
            baseline.Revision,
            [
                new RemoteRuntimeProjection
                {
                    Id = longId,
                    Name = longName,
                    Revision = baseline.Revision,
                    RefreshStatus = RefreshStatus.Ready,
                    Tags = new RuntimeTags { Environment = "stress" },
                    Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
                },
            ],
            Health: baseline.Health);
        try
        {
            foreach (var card in topologyCards)
            {
                card.State.Accept(stress);
            }
            ApplyTopologyFilter();
            VerifyLayoutEnvelope();
            foreach (var row in topologyCards.SelectMany(card =>
                         card.RuntimeList.Children.OfType<Button>()))
            {
                if (row.Content is not Grid content
                    || content.Children.OfType<StackPanel>().SingleOrDefault() is not
                    { } identity
                    || identity.Children.OfType<TextBlock>().ToArray() is not
                        [var name, var id]
                    || name.TextTrimming != TextTrimming.CharacterEllipsis
                    || id.TextTrimming != TextTrimming.CharacterEllipsis
                    || ToolTip.GetTip(name) as string != Safe(longName)
                    || ToolTip.GetTip(id) as string != longId)
                {
                    throw new InvalidDataException(
                        "Hub runtime identity text lost its bounded presentation");
                }
            }

            var node = NodeText(longName, longName, longName);
            node.Measure(new Size(360, 240));
            var nodeText = node.Children.OfType<TextBlock>().ToArray();
            if (nodeText is not [var title, var subtitle, var detail]
                || title.TextTrimming != TextTrimming.CharacterEllipsis
                || subtitle.TextWrapping != TextWrapping.Wrap
                || detail.TextWrapping != TextWrapping.Wrap
                || node.DesiredSize.Width > 360
                || node.DesiredSize.Height > 240)
            {
                throw new InvalidDataException(
                    "Hub daemon identity text exceeded its bounded presentation");
            }
        }
        finally
        {
            foreach (var card in topologyCards)
            {
                card.State.Accept(baseline);
            }
            ApplyTopologyFilter();
        }
    }

    private void ConfigureTopologyFilter()
    {
        AutomationProperties.SetAutomationId(topologyFilterBox, "hub-topology-filter");
        AutomationProperties.SetAutomationId(
            clearTopologyFilterButton,
            "hub-topology-filter-clear");
        AutomationProperties.SetAutomationId(topologyFilterSummary, "hub-topology-filter-summary");
        AutomationProperties.SetName(
            topologyFilterSummary,
            HubText("a11y.filter_summary"));
        AutomationProperties.SetLiveSetting(
            topologyFilterSummary,
            AutomationLiveSetting.Polite);
        AutomationProperties.SetAutomationId(refreshAllTopologyButton, "hub-refresh-all");
        BindLabels(() =>
        {
            topologyFilterBox.PlaceholderText = localization.Text(DesktopTextKey.FindDaemonOrRuntime);
            AutomationProperties.SetName(topologyFilterBox, topologyFilterBox.PlaceholderText);
            AutomationProperties.SetHelpText(topologyFilterBox, HubText("help.filter"));
            var clear = localization.Text(DesktopTextKey.Clear);
            clearTopologyFilterButton.Content = clear;
            AutomationProperties.SetName(clearTopologyFilterButton, clear);
            ((TextBlock)topologyFilterEmpty.Child!).Text = localization.Text(DesktopTextKey.NoTopologyMatches);
            SetRefreshCaption(refreshAllPresentationOperation is { IsCompleted: false });
            AutomationProperties.SetHelpText(refreshAllTopologyButton, HubText("help.refresh_all"));
            ToolTip.SetTip(refreshAllTopologyButton, HubText("tooltip.refresh_all"));
        });
        auditedControls.Add(topologyFilterBox);
        auditedControls.Add(clearTopologyFilterButton);
        auditedControls.Add(topologyFilterSummary);
        auditedControls.Add(refreshAllTopologyButton);
        topologyFilterBox.TextChanged += OnTopologyFilterChanged;
        topologyFilterBox.KeyDown += OnTopologyFilterKeyDown;
        BindClick(clearTopologyFilterButton, ClearTopologyFilter);
        refreshAllTopologyButton.Click += (_, _) => ObserveTopologyOperation(
            RefreshAllTopologiesAsync(TopologyRefreshTrigger.Operator));
    }

    private void OnHubKeyDown(object? sender, KeyEventArgs eventArgs)
    {
        _ = sender;
        if (eventArgs.Key == Key.F && eventArgs.KeyModifiers is KeyModifiers.Control or KeyModifiers.Meta)
        {
            eventArgs.Handled = true;
            FocusTopologyFilter();
            topologyFilterBox.SelectAll();
        }
        else if (eventArgs.KeyModifiers != KeyModifiers.None)
        {
            return;
        }
        else if (eventArgs.Key == Key.F5)
        {
            eventArgs.Handled = true;
            ObserveTopologyOperation(
                RefreshAllTopologiesAsync(TopologyRefreshTrigger.Operator));
        }
        else if (eventArgs.Key == Key.F1)
        {
            eventArgs.Handled = true;
            tutorialButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        else if (eventArgs.Key == Key.Escape)
        {
            eventArgs.Handled = true;
            if (!string.IsNullOrEmpty(topologyFilterBox.Text))
            {
                ClearTopologyFilter();
            }
            else
            {
                Close();
            }
        }
    }

    private void OnTopologyFilterChanged(object? sender, TextChangedEventArgs eventArgs)
    {
        _ = sender;
        _ = eventArgs;
        var raw = topologyFilterBox.Text ?? string.Empty;
        var sanitized = RemoteRuntimeSearch.SanitizeInput(raw);
        if (!string.Equals(raw, sanitized, StringComparison.Ordinal))
        {
            topologyFilterBox.Text = sanitized;
            topologyFilterBox.CaretIndex = sanitized.Length;
            return;
        }
        clearTopologyFilterButton.IsVisible = sanitized.Length > 0;
        topologyFilterTimer.Stop();
        // TextChanged is posted. Clear, refresh or localization may already
        // have rendered this input before the notification reaches the Hub.
        if (RemoteRuntimeSearch.Normalize(sanitized) != projectedFilter)
            topologyFilterTimer.Start();
        updateRule?.Invoke();
    }

    private void OnTopologyFilterKeyDown(object? sender, KeyEventArgs eventArgs)
    {
        _ = sender;
        if (eventArgs.Key == Key.Escape && eventArgs.KeyModifiers == KeyModifiers.None
            && !string.IsNullOrEmpty(topologyFilterBox.Text))
        {
            eventArgs.Handled = true;
            ClearTopologyFilter();
        }
    }

    private void ClearTopologyFilter()
    {
        topologyFilterTimer.Stop();
        topologyFilterBox.Text = string.Empty;
        clearTopologyFilterButton.IsVisible = false;
        ApplyTopologyFilter();
        FocusTopologyFilter();
    }

    private void FocusTopologyFilter()
    {
        // New focus already scrolls automatically. Repeated Find does not.
        if (topologyFilterBox.IsFocused) topologyFilterBox.BringIntoView();
        else topologyFilterBox.Focus(NavigationMethod.Tab);
    }

    private void ApplyTopologyFilter(DaemonTopologyCard? refreshed = null)
    {
        topologyFilterTimer.Stop();
        var result = RemoteRuntimeSearch.FilterTopology(
            topologyCards.Select(card => new RemoteTopologySearchItem(
                card.DaemonId,
                card.Name,
                card.Kind,
                card.Detail,
                card.State.State.Snapshot?.Runtimes
                    ?? Array.Empty<RemoteRuntimeProjection>())),
            topologyFilterBox.Text);
        // A peer refresh does not replace another card's revision-bound
        // controls. A pending search still needs a full projection.
        var onlyRefreshed = refreshed != null && projectedFilter == result.Filter;
        projectedFilter = result.Filter;
        var filterActive = result.Filter.Length > 0;
        var action = lastHubTarget as Button;
        var focusedList = action?.Parent as StackPanel;
        var hadFocus = action?.IsFocused == true || action?.Parent is RefreshSlot { IsFocused: true };
        foreach (var card in topologyCards)
        {
            if (onlyRefreshed && card != refreshed) continue;
            card.Root.IsVisible = !filterActive
                || result.VisibleAuthorityIds.Contains(card.DaemonId);
            if (card.State.State.Snapshot is not null)
            {
                RenderTopology(
                    card,
                    card.State.State,
                    result.RuntimesByAuthority[card.DaemonId]);
                if (card.State.State.Phase == RemoteTopologyPhase.Retained)
                {
                    card.RuntimeList.Children.Insert(0, RuntimeMessage(
                        HubFormat(
                            "retained.message",
                            card.State.State.ConsecutiveFailures)));
                }
            }
            else if (card.State.State.Phase == RemoteTopologyPhase.Unavailable)
            {
                RenderTopologyFailure(card, card.State.State);
            }
        }

        topologyFilterEmpty.IsVisible = filterActive
            && result.TotalAuthorityCount > 0
            && result.VisibleAuthorityCount == 0;
        var topologyLoading = topologyCards.Any(card =>
            card.State.State.Phase is RemoteTopologyPhase.Awaiting
                or RemoteTopologyPhase.Loading);
        topologyFilterSummary.Text = DesktopHubPresentation.FilterSummary(
            result,
            automationName: false,
            topologyLoading: topologyLoading).Resolve(localization);
        AutomationProperties.SetName(
            topologyFilterSummary,
            DesktopHubPresentation.FilterSummary(
                result,
                automationName: true,
                topologyLoading: topologyLoading).Resolve(localization));
        ReconcileTopologyFocus(action, focusedList, hadFocus);
        updateRule?.Invoke();
    }

    public void VerifyTopologyContract()
    {
        var ids = new HashSet<string>(StringComparer.Ordinal);
        if (daemonCardCount <= 0
            || auditedControls.Count != expectedAuditedControlCount
            || topologyCards.Count != daemonCardCount
            || auditedControls.Any(control =>
                string.IsNullOrWhiteSpace(AutomationProperties.GetAutomationId(control))
                || string.IsNullOrWhiteSpace(AutomationProperties.GetName(control))
                || !ids.Add(AutomationProperties.GetAutomationId(control)!))
            || !ids.Contains("hub-open-tutorial")
            || !ids.Contains("hub-compare-saved")
            || !ids.Contains("hub-open-language")
            || !ids.Contains("hub-getting-started")
            || !ids.Contains("hub-advanced-lifecycle")
            || (localStartButton is not null
                && !ids.Contains("hub-start-local-orchestra"))
            || ids.Contains("hub-open-remote"))
        {
            throw new InvalidDataException("Hub topology control contract drifted");
        }
    }

    public void VerifyOpenSourceCoreAccess()
    {
        ProductAccessPolicy.RequireCompleteOpenSourceCore(HubOpenSourceCoreCapabilities);
        if (HubOpenSourceCoreCapabilities.Any(capability =>
        {
            var decision = ProductAccessPolicy.Evaluate(
                capability,
                accountAuthenticated: false);
            return !decision.Allowed
                || decision.RequiresPayment
                || decision.LicenseSpdx != ProductAccessPolicy.OpenSourceLicenseSpdx;
        }))
        {
            throw new InvalidDataException(
                "The Leserpent Hub gated or monetized an open-source core capability.");
        }
    }

    public int RenderedRuntimeCount => topologyCards.Sum(card => card.RenderedRuntimeCount);
    public int LiveTopologyCount => topologyCards.Count(card =>
        card.State.State.Phase == RemoteTopologyPhase.Live);
    public int VerifiedAuthorityCount => topologyCards.Count(card =>
        card.State.State is
        {
            Phase: RemoteTopologyPhase.Live,
            Snapshot.Health: not null,
        });
    public int RenderedRuntimeActionCount => topologyCards.Sum(card =>
        card.RuntimeList.Children.OfType<Button>().Count(button =>
            !string.IsNullOrWhiteSpace(AutomationProperties.GetAutomationId(button))
            && !string.IsNullOrWhiteSpace(AutomationProperties.GetName(button))));
    public int VisibleDaemonCardCount => topologyCards.Count(card => card.Root.IsVisible);

    public void ProbeTopologyFilter()
    {
        topologyFilterBox.Text = "alpha.example";
        ApplyTopologyFilter();
        if (VisibleDaemonCardCount != 1 || RenderedRuntimeCount != 2)
        {
            throw new InvalidDataException(
                "Hub authority filter did not retain the matching daemon topology");
        }
        topologyFilterBox.Text = "runtime-b";
        ApplyTopologyFilter();
        if (VisibleDaemonCardCount != daemonCardCount
            || RenderedRuntimeCount != daemonCardCount)
        {
            throw new InvalidDataException(
                $"Hub runtime filter did not project matching children across authorities: visible_daemons={VisibleDaemonCardCount}, rendered_runtimes={RenderedRuntimeCount}, expected={daemonCardCount}");
        }
        topologyFilterBox.Text = "does-not-exist";
        ApplyTopologyFilter();
        if (VisibleDaemonCardCount != 0 || !topologyFilterEmpty.IsVisible)
        {
            throw new InvalidDataException("Hub topology filter omitted its empty state");
        }
        ClearTopologyFilter();
        if (VisibleDaemonCardCount != daemonCardCount
            || RenderedRuntimeCount != daemonCardCount * 2
            || topologyFilterEmpty.IsVisible
            || !topologyFilterBox.IsFocused)
        {
            throw new InvalidDataException(
                "Hub topology filter did not restore the complete keyboard workflow");
        }
    }

    public async Task ProbeRefreshAllControlAsync()
    {
        var card = topologyCards.FirstOrDefault()
            ?? throw new InvalidDataException("Hub topology has no daemon card to refresh");
        var cardRefresh = RefreshTopologyAsync(card);
        var cardJoin = RefreshTopologyAsync(card);
        if (!ReferenceEquals(cardRefresh, cardJoin))
        {
            throw new InvalidDataException(
                "Hub daemon refresh did not join its active operation");
        }

        var generation = topologyRefresh.Generation;
        var refreshAll = RefreshAllTopologiesAsync(TopologyRefreshTrigger.Periodic);
        refreshAllTopologyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (!ReferenceEquals(refreshAll, refreshAllPresentationOperation)
            || !topologyRefresh.IsRefreshingAll
            || refreshAllTopologyButton.IsEnabled
            || refreshAllTopologyButton.Content as string
                != HubText("action.refreshing")
            || statusText.Text
                != HubFormat("status.refreshing_all", topologyCards.Count))
        {
            throw new InvalidDataException(
                "Hub refresh-all control did not expose its single-flight busy state");
        }

        await Task.WhenAll(cardRefresh, refreshAll);
        var completedSummary = await refreshAll;
        if (topologyRefresh.Generation != generation + 1
            || refreshAllPresentationOperation is not null
            || topologyRefresh.IsRefreshingAll
            || topologyRefresh.IsAuthorityRefreshing(card.DaemonId)
            || !refreshAllTopologyButton.IsEnabled
            || refreshAllTopologyButton.Content as string
                != localization.Text(DesktopTextKey.RefreshAll)
            || statusText.Text
                != DesktopHubPresentation.RefreshSummary(completedSummary)
                    .Resolve(localization))
        {
            throw new InvalidDataException(
                "Hub refresh-all control did not restore its completed state");
        }
    }

    public void ProbeFirstRuntimeAction()
    {
        var action = topologyCards
            .SelectMany(card => card.RuntimeList.Children.OfType<Button>())
            .FirstOrDefault()
            ?? throw new InvalidDataException("Hub topology has no runtime action to probe");
        action.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
    }

    // A routed click isn't an acknowledgement that the native dialog has opened.
    // Subscribe first, then accept only a fresh window owned by this Hub.
    private async Task<T> ProbeDialogAsync<T>(Button button) where T : Window
    {
        if (OwnedWindows.OfType<T>().Any() || !button.IsEffectivelyEnabled)
            throw new InvalidDataException($"Cannot start a fresh {typeof(T).Name} probe");
        var opened = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        using var listener = WindowOpenedEvent.AddClassHandler<T>((dialog, _) =>
        {
            // On macOS the event can precede ownership registration.
            Dispatcher.UIThread.Post(() =>
            {
                if (dialog.IsVisible && OwnedWindows.Any(child => ReferenceEquals(child, dialog)))
                    opened.TrySetResult(dialog);
            }, DispatcherPriority.Background);
        }, RoutingStrategies.Direct | RoutingStrategies.Bubble, handledEventsToo: true);
        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        T result;
        try
        {
            result = await opened.Task.WaitAsync(TimeSpan.FromSeconds(5), lifetime.Token);
        }
        catch (TimeoutException)
        {
            throw new InvalidDataException($"{typeof(T).Name} did not open for this Hub");
        }
        if (!result.IsVisible || !OwnedWindows.OfType<T>().SequenceEqual([result]))
            throw new InvalidDataException($"Expected one visible {typeof(T).Name} owned by this Hub");
        return result;
    }

    internal async Task ProbeHubRuleAsync()
    {
        var card = topologyCards[1];
        var peer = topologyCards[0];
        var previousPeer = peer.State.State.Snapshot ?? throw new InvalidDataException("Missing peer");
        var snapshot = card.State.State.Snapshot ?? throw new InvalidDataException("Missing topology");
        topologyFilterBox.Text = "runtime-b";
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        ApplyTopologyFilter();
        if (!card.Root.IsVisible || updateRule != null || card.RenderedRuntimeCount != 1)
            throw new InvalidDataException("Filtered topology was not ready to open a fresh rule dialog");
        var dialog = await ProbeDialogAsync<HubRuleWindow>(auditedControls.OfType<Button>()
            .Single(button => AutomationProperties.GetAutomationId(button) == $"hub-rule-{card.DaemonId}"));
        try
        {
            dialog.Width = dialog.MinWidth;
            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
            if (dialog.Observation is not { Phase: "live", RuntimeCount: 2, VisibleRuntimeCount: 1 })
                throw new InvalidDataException("Filtered rows replaced the full snapshot");
            await dialog.ProbeRun();
            if (dialog.LastResult is not { Status: "passed", Observations: 2 })
                throw new InvalidDataException("Live Hub rule did not observe the refresh control");
            peer.State.Reject();
            ApplyTopologyFilter();
            if (dialog.LastResult?.Status != "passed")
                throw new InvalidDataException("A different daemon invalidated this check");
            await dialog.ProbeEditorAsync();
            var late = dialog.ProbeRun();
            card.State.Accept(snapshot);
            ApplyTopologyFilter();
            await late;
            if (dialog.LastResult != null)
                throw new InvalidDataException("An earlier check survived same-revision replacement");
            card.State.Reject();
            ApplyTopologyFilter();
            await dialog.ProbeRun();
            if (dialog.Observation?.Phase != "retained"
                || dialog.LastResult is not { Status: "rejected", Observations: 1 })
                throw new InvalidDataException("A retained view looked live to Lese");
            await RefreshTopologyAsync(card);
            if (dialog.LastResult != null || dialog.Observation is not { Phase: "live", RefreshEnabled: true })
                throw new InvalidDataException("Refresh failed to invalidate the prior rule result");
            await dialog.ProbeRun();
            if (dialog.LastResult?.Status != "passed")
                throw new InvalidDataException("Restored topology did not recover");
        }
        finally
        {
            dialog.Close();
            peer.State.Accept(previousPeer);
            ClearTopologyFilter();
        }
    }

    internal Task AwaitStartupTopologyAsync() =>
        refreshAllPresentationOperation ?? Task.CompletedTask;

    private Button ProbeEntry(string id) => auditedControls.OfType<Button>()
        .Single(button => AutomationProperties.GetAutomationId(button) == id);

    internal Task<SavedEvidenceWindow> ProbeSavedEvidenceEntry() =>
        ProbeDialogAsync<SavedEvidenceWindow>(ProbeEntry("hub-compare-saved"));

    public void ProbeTutorialEntry() =>
        tutorialButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

    public void ProbeLanguageEntry() =>
        languageButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));

    public void ProbeGettingStartedEntry()
    {
        if (localStartButton is null
            || localStartButton.Background != LeserpentTheme.Accent
            || advancedLifecycleActions.IsExpanded
            || advancedLifecycleActions.Content is not WrapPanel lifecycleActions
            || lifecycleActions.Children.Count != 3)
        {
            throw new InvalidDataException(
                "Hub getting-started hierarchy lost its recommended local path");
        }
        foreach (var automationId in new[]
        {
            "hub-start-local-orchestra",
            "hub-open-tutorial",
            "hub-compare-saved",
            "hub-add-daemon",
            "hub-deploy-daemon",
            "hub-provision-gewyvern",
            "hub-retire-gewyvern",
            "hub-retire-daemon",
        })
        {
            var action = auditedControls.SingleOrDefault(control =>
                AutomationProperties.GetAutomationId(control) == automationId);
            if (action is null
                || string.IsNullOrWhiteSpace(AutomationProperties.GetHelpText(action))
                || ToolTip.GetTip(action) is not string { Length: > 0 })
            {
                throw new InvalidDataException(
                    $"Hub getting-started action lacks guidance: {automationId}");
            }
        }
        advancedLifecycleActions.IsExpanded = true;
        try
        {
            VerifyLayoutEnvelope();
        }
        finally
        {
            advancedLifecycleActions.IsExpanded = false;
        }
        localStartButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
    }

    public void ProbeLocalizedGettingStartedPresentation()
    {
        if (gettingStartedTitle.Text != HubText("onboarding.title")
            || gettingStartedBody.Text != HubText("onboarding.body")
            || advancedLifecycleActions.Header as string
                != HubText("onboarding.advanced")
            || AutomationProperties.GetName(gettingStartedCard)
                != HubText("onboarding.title"))
        {
            throw new InvalidDataException(
                "Hub getting-started localization drifted");
        }
        advancedLifecycleActions.IsExpanded = true;
        try
        {
            VerifyLayoutEnvelope();
        }
        finally
        {
            advancedLifecycleActions.IsExpanded = false;
        }
    }

    private Border CreateClientRoot(int remoteCount, bool localSupported)
    {
        var count = remoteCount + (localSupported ? 1 : 0);
        var client = NodeText(HubText("client.title"), HubText("client.subtitle"));
        var daemonCount = CountBadge(HubFormat("client.daemon_count", count));
        Grid.SetColumn(client, 1);
        Grid.SetColumn(daemonCount, 2);
        return new Border
        {
            Background = Brush.Parse("#2A2113"),
            BorderBrush = LeserpentTheme.Accent,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(18, 15),
            Child = new Grid
            {
                ColumnDefinitions = ColumnDefinitions.Parse("Auto,*,Auto"),
                ColumnSpacing = 14,
                Children =
                {
                    NodeGlyph("L", LeserpentTheme.Accent, Brushes.Black),
                    client,
                    daemonCount,
                },
            },
        };
    }

    private Border CreateDaemonCard(
        DesktopDaemonConnection? connection,
        Func<string?> open,
        Func<RemoteRuntimeProjection, ulong, string?> openRuntime,
        Func<CancellationToken, Task<RemoteTopologySnapshot>> loadTopology,
        Action? manage)
    {
        var daemonId = connection?.DaemonId ?? "local-orchestra";
        var openButton = new Button
        {
            Background = LeserpentTheme.Primary,
            Foreground = Brushes.Black,
            FontWeight = FontWeight.SemiBold,
            Padding = new Thickness(16, 8),
        };
        AutomationProperties.SetAutomationId(openButton, $"hub-open-{daemonId}");
        auditedControls.Add(openButton);

        var refreshButton = new Button
        {
            Padding = new Thickness(14, 8),
        };
        AutomationProperties.SetAutomationId(refreshButton, $"hub-refresh-{daemonId}");
        auditedControls.Add(refreshButton);

        var actions = new WrapPanel
        {
            Orientation = Orientation.Horizontal,
            ItemSpacing = 8,
            LineSpacing = 8,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center,
            Children = { new RefreshSlot(refreshButton), openButton },
        };
        Button? manageButton = null;
        if (manage is not null)
        {
            manageButton = new Button
            {
                Padding = new Thickness(14, 8),
            };
            AutomationProperties.SetAutomationId(manageButton, $"hub-manage-{daemonId}");
            auditedControls.Add(manageButton);
            BindClick(manageButton, manage);
            actions.Children.Add(manageButton);
        }

        var identity = new Border();
        var body = new Grid
        {
            // Do not let translated actions measure the identity column down to zero.
            ColumnDefinitions = ColumnDefinitions.Parse("Auto,2*,3*"),
            ColumnSpacing = 14,
            Children =
            {
                NodeGlyph("D", LeserpentTheme.PanelBorder, LeserpentTheme.Primary),
                identity,
                actions,
            },
        };
        Grid.SetColumn(identity, 1);
        Grid.SetColumn(actions, 2);

        var topologySummary = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Foreground = LeserpentTheme.Muted,
            FontSize = 11,
            FontWeight = FontWeight.Bold,
            LetterSpacing = 0.8,
        };
        var authoritySummary = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Foreground = LeserpentTheme.Muted,
            FontSize = 11,
            FontWeight = FontWeight.Bold,
            LetterSpacing = 0.8,
        };
        var runtimeList = new StackPanel { Spacing = 7 };
        var ruleButton = new Button
        {
            Padding = new Thickness(10, 4),
            FontSize = 12,
        };
        AutomationProperties.SetAutomationId(ruleButton, $"hub-rule-{daemonId}");
        auditedControls.Add(ruleButton);
        Grid.SetColumn(ruleButton, 1);
        var kind = new TextBlock
        {
            Foreground = LeserpentTheme.Accent,
            FontSize = 10,
            FontWeight = FontWeight.Bold,
            LetterSpacing = 1.5,
            VerticalAlignment = VerticalAlignment.Center,
            TextWrapping = TextWrapping.Wrap,
        };
        var root = new Border
        {
            Background = LeserpentTheme.Panel,
            BorderBrush = LeserpentTheme.PanelBorder,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(18, 15),
            Margin = new Thickness(18, 0, 0, 0),
            Child = new StackPanel
            {
                Spacing = 10,
                Children =
                {
                    new Grid
                    {
                        ColumnDefinitions = ColumnDefinitions.Parse("*,Auto"),
                        Children = { kind, ruleButton },
                    },
                    body,
                    new Border
                    {
                        BorderBrush = LeserpentTheme.PanelBorder,
                        BorderThickness = new Thickness(2, 0, 0, 0),
                        Margin = new Thickness(20, 2, 0, 0),
                        Padding = new Thickness(18, 4, 0, 2),
                        Child = new StackPanel
                        {
                            Spacing = 9,
                            Children = { topologySummary, authoritySummary, runtimeList },
                        },
                    },
                },
            },
        };
        var topologyCard = new DaemonTopologyCard(
            daemonId,
            openRuntime,
            loadTopology,
            topologySummary,
            authoritySummary,
            runtimeList,
            refreshButton,
            openButton,
            ruleButton,
            manageButton,
            root);
        BindLabels(() =>
        {
            topologyCard.Name = connection?.DisplayName ?? localization.Text(DesktopTextKey.LocalOrchestra);
            topologyCard.Kind = connection is null ? localization.Text(DesktopTextKey.Local) : HubText("kind.remote");
            topologyCard.Detail = connection is null
                ? localization.Text(DesktopTextKey.EphemeralSessionAuthority)
                : connection.Profile.BootstrapTrustHandle is { } trustHandle
                    ? $"TRUST  {trustHandle}"
                    : $"CA  {Path.GetFileName(connection.Profile.CertificateAuthorityPath)}";
            var endpoint = connection?.Profile.Endpoint ?? localization.Text(DesktopTextKey.ManagedOnDevice);
            identity.Child = NodeText(topologyCard.Name, endpoint, topologyCard.Detail);
            kind.Text = topologyCard.Kind;
            var name = Safe(topologyCard.Name);
            openButton.Content = localization.Text(DesktopTextKey.Open);
            AutomationProperties.SetName(openButton, HubFormat("a11y.open_daemon", name));
            refreshButton.Content = localization.Text(DesktopTextKey.Refresh);
            AutomationProperties.SetName(refreshButton, HubFormat("a11y.refresh_daemon", name));
            if (manageButton is not null)
            {
                manageButton.Content = localization.Text(DesktopTextKey.Manage);
                AutomationProperties.SetName(manageButton, HubFormat("a11y.manage_daemon", name));
            }
            ruleButton.Content = HubText("lese.open");
            AutomationProperties.SetName(ruleButton, $"{ruleButton.Content}: {name}");
            SetActionGuidance(ruleButton, HubText("lese.intro"));

            // After the first result ApplyTopologyFilter renders the current state.
            var state = topologyCard.State.State;
            if (state.Snapshot != null || state.Phase == RemoteTopologyPhase.Unavailable) return;
            var loading = state.Phase == RemoteTopologyPhase.Loading;
            topologySummary.Text = loading
                ? DesktopHubPresentation.LoadingSummary(state).Resolve(localization)
                : HubText("summary.awaiting");
            AutomationProperties.SetName(topologySummary,
                HubFormat(loading ? "a11y.summary.loading" : "a11y.summary.awaiting", name));
            authoritySummary.Text = HubText("authority.awaiting");
            AutomationProperties.SetName(authoritySummary, HubFormat("a11y.authority.awaiting", name));
            runtimeList.Children.Clear();
            runtimeList.Children.Add(RuntimeMessage(HubText("runtime.loading")));
        });
        BindClick(openButton, () => OpenDaemon(open, openButton, connection));
        topologyCard.ReportWorkspaceResult = (runtime, error) =>
            ReportWorkspaceOpen(connection, runtime, error);
        topologyCards.Add(topologyCard);
        ruleButton.Click += async (_, _) =>
        {
            if (CanInvoke(ruleButton)) await ShowRuleAsync(topologyCard);
        };
        BindClick(refreshButton, () => ObserveTopologyOperation(RefreshTopologyAsync(topologyCard)));
        return root;
    }

    private IReadOnlyList<HubCaptureGroup> CaptureChoices(HubCaptureReader? reader)
    {
        var choices = new List<HubCaptureGroup>();
        if (reader is null) return choices;
        foreach (var card in topologyCards)
        {
            var state = card.State.State;
            if (state.Phase != RemoteTopologyPhase.Live
                || state.Snapshot is not { IsStale: false,
                    Health: { Status: "ready", AuthorityOwned: true, ProtocolSchemaVersion: 1 } } snapshot)
                continue;
            if (!snapshot.Runtimes.Any(runtime => runtime.Revision > 0)) continue;
            bool Current() => !lifetime.IsCancellationRequested && ReferenceEquals(state, card.State.State);
            choices.Add(new HubCaptureGroup(card.DaemonId, Safe(card.Name), snapshot.Runtimes,
                async (id, revision, cancellation) =>
                {
                    RemoteCaptureSide Changed() => new(id, revision, null, "session_changed");
                    if (!Current()) return Changed();
                    var side = await reader(card.DaemonId, snapshot, id, revision, cancellation);
                    return Current() && side.RuntimeId == id && side.ExpectedRevision == revision
                        ? side : Changed();
                }));
        }
        return choices;
    }

    private async Task ShowRuleAsync(DaemonTopologyCard card)
    {
        if (updateRule != null || lifetime.IsCancellationRequested || !card.Root.IsVisible) return;
        try
        {
            var dialog = new HubRuleWindow(localization, Safe(card.Name));
            RemoteTopologyState? boundState = null;
            void Update()
            {
                var state = card.State.State;
                HubRuleInput? input = !card.Root.IsVisible || topologyFilterTimer.IsEnabled
                    ? null
                    : new(1, state.Phase.ToString().ToLowerInvariant(), state.Snapshot?.Revision,
                        state.Snapshot?.Runtimes.Count, card.RenderedRuntimeCount, card.RefreshButton.IsEnabled);
                // A different card's periodic refresh must not cancel this check.
                if (!ReferenceEquals(state, boundState) || input != dialog.Observation)
                {
                    boundState = state;
                    dialog.Bind(input);
                }
            }
            LeseRule = dialog;
            updateRule = Update;
            Update();
            await dialog.ShowDialog(this);
        }
        catch (Exception)
        {
            if (!lifetime.IsCancellationRequested)
                SetStatus(DesktopHubPresentation.Text("evidence.rule_unavailable"), LeserpentTheme.ErrorText);
        }
        finally
        {
            updateRule = null;
            LeseRule = null;
        }
    }

    private Task<RemoteTopologyRefreshSummary> RefreshAllTopologiesAsync(
        TopologyRefreshTrigger trigger)
    {
        if (lifetime.IsCancellationRequested || topologyCards.Count == 0)
        {
            return Task.FromResult(new RemoteTopologyRefreshSummary(
                topologyRefresh.Generation,
                0,
                0,
                0,
                0));
        }
        if (trigger == TopologyRefreshTrigger.Operator)
        {
            LeseRevision++;
            operatorRefreshRequested = true;
            SetStatus(
                DesktopHubPresentation.Text(
                    "status.refreshing_all",
                    topologyCards.Count),
                LeserpentTheme.Primary);
            refreshAllStatusRevision = statusRevision;
        }
        else if (refreshAllPresentationOperation == null)
        {
            // A timer may join a single card started before the current message.
            // Only an explicit Refresh All can claim that message for the batch.
            refreshAllStatusRevision = statusRevision;
            foreach (var card in topologyCards)
                if (topologyRefresh.IsAuthorityRefreshing(card.DaemonId))
                    refreshAllStatusRevision = Math.Min(refreshAllStatusRevision, card.StandaloneRefreshRevision);
        }
        var coordinated = topologyRefresh.RefreshAllAsync(
            topologyCards.Select(RefreshAuthority),
            lifetime.Token);
        if (refreshAllPresentationOperation is { IsCompleted: false } active)
        {
            return active;
        }
        refreshAllPresentationOperation = PresentRefreshAllAsync(coordinated);
        return refreshAllPresentationOperation;
    }

    private void SetRefreshCaption(bool busy)
    {
        var caption = busy ? HubText("action.refreshing") : localization.Text(DesktopTextKey.RefreshAll);
        refreshAllTopologyButton.Content = caption;
        AutomationProperties.SetName(refreshAllTopologyButton, busy ? HubText("a11y.refreshing_all") : caption);
    }

    private async Task<RemoteTopologyRefreshSummary> PresentRefreshAllAsync(
        Task<RemoteTopologyRefreshSummary> coordinated)
    {
        SetRefreshCaption(busy: true);
        SuspendHubAction(refreshAllTopologyButton);
        await Task.Yield();
        try
        {
            var summary = await coordinated;
            if (operatorRefreshRequested && refreshAllStatusRevision == statusRevision
                && !lifetime.IsCancellationRequested)
            {
                SetStatus(
                    DesktopHubPresentation.RefreshSummary(summary),
                    summary.RequiresAttention
                        ? LeserpentTheme.ErrorText
                        : LeserpentTheme.Accent);
            }
            return summary;
        }
        finally
        {
            operatorRefreshRequested = false;
            refreshAllPresentationOperation = null;
            if (!lifetime.IsCancellationRequested)
            {
                SetRefreshCaption(busy: false);
                if (daemonCardCount > 0) ResumeHubAction(refreshAllTopologyButton);
            }
        }
    }

    private Task<RemoteTopologyPhase> RefreshTopologyAsync(DaemonTopologyCard card)
    {
        if (lifetime.IsCancellationRequested)
        {
            return Task.FromResult(card.State.State.Phase);
        }
        LeseRevision++;
        if (!topologyRefresh.IsAuthorityRefreshing(card.DaemonId))
            card.StandaloneRefreshRevision = statusRevision;
        return topologyRefresh.RefreshAuthorityAsync(
            RefreshAuthority(card),
            lifetime.Token);
    }

    private RemoteTopologyRefreshAuthority RefreshAuthority(
        DaemonTopologyCard card) => new(
            card.DaemonId,
            cancellationToken => RefreshTopologyCoreAsync(card, cancellationToken));

    private async Task<RemoteTopologyPhase> RefreshTopologyCoreAsync(
        DaemonTopologyCard card,
        CancellationToken cancellationToken)
    {
        SuspendHubAction(card.RefreshButton);
        var loading = card.State.BeginRefresh();
        updateRule?.Invoke();
        card.Summary.Text = DesktopHubPresentation.LoadingSummary(loading)
            .Resolve(localization);
        card.Summary.Foreground = LeserpentTheme.Primary;
        AutomationProperties.SetName(
            card.Summary,
            HubFormat("a11y.summary.loading", Safe(card.Name)));
        await Task.Yield();
        cancellationToken.ThrowIfCancellationRequested();
        try
        {
            var snapshot = await card.Load(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
            card.State.Accept(snapshot);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is OperationCanceledException or TimeoutException)
        {
            // An expired loader can be retried. A closed Hub has no UI to commit to.
            cancellationToken.ThrowIfCancellationRequested();
        }
        finally
        {
            if (!lifetime.IsCancellationRequested)
            {
                // Settle even unexpected failures before the observer reports
                // them. Only this refresh's unchanged loading state can fail.
                if (ReferenceEquals(card.State.State, loading)) card.State.Reject();
                ResumeHubAction(card.RefreshButton);
                ApplyTopologyFilter(card);
            }
        }
        return card.State.State.Phase;
    }

    private async void ObserveTopologyOperation(Task operation)
    {
        var observedRevision = operation == refreshAllPresentationOperation ? refreshAllStatusRevision : statusRevision;
        try
        {
            await operation;
        }
        catch (OperationCanceledException) when (lifetime.IsCancellationRequested)
        {
        }
        catch (Exception)
        {
            if (lifetime.IsCancellationRequested || observedRevision != statusRevision)
            {
                return;
            }
            SetStatus(
                DesktopHubPresentation.Text("status.refresh_unexpected"),
                LeserpentTheme.ErrorText);
        }
    }

    private void RenderTopology(
        DaemonTopologyCard card,
        RemoteTopologyState state,
        IReadOnlyList<RemoteRuntimeProjection> runtimes)
    {
        var snapshot = state.Snapshot
            ?? throw new InvalidDataException("renderable topology state has no snapshot");
        card.RuntimeList.Children.Clear();
        card.RenderedRuntimeCount = 0;
        if (state.Phase == RemoteTopologyPhase.Loading)
        {
            card.Summary.Text = DesktopHubPresentation.LoadingSummary(state)
                .Resolve(localization);
            AutomationProperties.SetName(
                card.Summary,
                HubFormat("a11y.summary.loading", Safe(card.Name)));
        }
        else
        {
            card.Summary.Text = DesktopHubPresentation.TopologySummary(
                state,
                runtimes.Count,
                automationName: false,
                card.Name).Resolve(localization);
            AutomationProperties.SetName(
                card.Summary,
                DesktopHubPresentation.TopologySummary(
                    state,
                    runtimes.Count,
                    automationName: true,
                    Safe(card.Name)).Resolve(localization));
        }
        card.Summary.Foreground = state.Phase is RemoteTopologyPhase.Cached
            or RemoteTopologyPhase.Retained
            ? LeserpentTheme.Muted
            : LeserpentTheme.Accent;
        RenderAuthority(card, state);
        if (runtimes.Count == 0)
        {
            card.RuntimeList.Children.Add(RuntimeMessage(
                HubText("runtime.empty")));
            return;
        }
        foreach (var runtime in runtimes.Take(MaxVisibleRuntimesPerDaemon))
        {
            card.RuntimeList.Children.Add(RuntimeRow(card, runtime, snapshot.Revision));
            card.RenderedRuntimeCount++;
        }
        var hidden = runtimes.Count - MaxVisibleRuntimesPerDaemon;
        if (hidden > 0)
        {
            card.RuntimeList.Children.Add(RuntimeMessage(
                HubFormat("runtime.more", hidden)));
        }
    }

    private void RenderAuthority(
        DaemonTopologyCard card,
        RemoteTopologyState state)
    {
        if (state.Snapshot?.Health is not { } health)
        {
            card.AuthoritySummary.Text = HubText("authority.unverified");
            card.AuthoritySummary.Foreground = LeserpentTheme.Muted;
            AutomationProperties.SetName(
                card.AuthoritySummary,
                HubFormat("a11y.authority.unverified", Safe(card.Name)));
            return;
        }
        var presentation = DesktopHubPresentation.AuthorityHealth(health);
        var healthText = presentation.Resolve(localization);
        var stale = state.Phase is RemoteTopologyPhase.Cached or RemoteTopologyPhase.Retained;
        card.AuthoritySummary.Text = stale
            ? HubFormat("authority.stale", healthText)
            : healthText;
        card.AuthoritySummary.Foreground = presentation.RequiresAttention
            ? LeserpentTheme.Destructive
            : stale
                ? LeserpentTheme.Muted
                : LeserpentTheme.Primary;
        AutomationProperties.SetName(
            card.AuthoritySummary,
            stale
                ? HubFormat(
                    "a11y.authority.stale",
                    Safe(card.Name),
                    healthText)
                : HubFormat(
                    "a11y.authority",
                    Safe(card.Name),
                    healthText));
        AutomationProperties.SetLiveSetting(
            card.AuthoritySummary,
            presentation.RequiresAttention
                ? AutomationLiveSetting.Assertive
                : AutomationLiveSetting.Polite);
    }

    private void RenderTopologyFailure(
        DaemonTopologyCard card,
        RemoteTopologyState state)
    {
        card.RuntimeList.Children.Clear();
        card.RenderedRuntimeCount = 0;
        card.RuntimeList.Children.Add(RuntimeMessage(
            HubText("runtime.topology_unavailable")));
        card.Summary.Text = HubFormat(
            "summary.unavailable",
            state.ConsecutiveFailures);
        card.Summary.Foreground = LeserpentTheme.Destructive;
        card.AuthoritySummary.Text = HubText("authority.unavailable");
        card.AuthoritySummary.Foreground = LeserpentTheme.Destructive;
        AutomationProperties.SetName(
            card.AuthoritySummary,
            HubFormat("a11y.authority.unavailable", Safe(card.Name)));
        AutomationProperties.SetName(
            card.Summary,
            HubFormat(
                "a11y.summary.unavailable",
                Safe(card.Name),
                state.ConsecutiveFailures));
    }

    private Button RuntimeRow(
        DaemonTopologyCard card,
        RemoteRuntimeProjection runtime,
        ulong topologyRevision)
    {
        var runtimeName = Safe(runtime.Name);
        var runtimeId = Safe(runtime.Id);
        var failed = runtime.Status.StatusFetchError is { Length: > 0 }
            || runtime.RefreshStatus == RefreshStatus.Failed;
        var state = DesktopHubPresentation.RuntimeStatus(runtime)
            .Resolve(localization);
        var status = new TextBlock
        {
            Text = state,
            Foreground = failed
                ? LeserpentTheme.Destructive
                : runtime.RefreshStatus == RefreshStatus.Pending
                    ? LeserpentTheme.Accent
                    : LeserpentTheme.Primary,
            FontSize = 10,
            FontWeight = FontWeight.Bold,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(status, 2);
        var runtimeNameText = new TextBlock
        {
            Text = runtimeName,
            Foreground = LeserpentTheme.Body,
            FontSize = 12,
            FontWeight = FontWeight.SemiBold,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        var runtimeIdText = new TextBlock
        {
            Text = runtimeId,
            Foreground = LeserpentTheme.Muted,
            FontFamily = new FontFamily("JetBrains Mono, Menlo, monospace"),
            FontSize = 10,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        ToolTip.SetTip(runtimeNameText, runtimeName);
        ToolTip.SetTip(runtimeIdText, runtimeId);
        var identity = new StackPanel
        {
            Spacing = 2,
            Children = { runtimeNameText, runtimeIdText },
        };
        Grid.SetColumn(identity, 1);
        var row = new Button
        {
            Tag = runtime.Id,
            Background = Brush.Parse("#16140F"),
            Padding = new Thickness(10, 8),
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = new Grid
            {
                ColumnDefinitions = ColumnDefinitions.Parse("Auto,*,Auto"),
                ColumnSpacing = 10,
                Children =
                {
                    NodeGlyph("G", LeserpentTheme.PanelBorder, LeserpentTheme.Body, 26),
                    identity,
                    status,
                },
            },
        };
        AutomationProperties.SetAutomationId(
            row,
            $"hub-runtime-{card.DaemonId}-{runtime.Id}");
        AutomationProperties.SetName(
            row,
            HubFormat(
                "a11y.open_runtime",
                runtimeName,
                runtimeId,
                state));
        AutomationProperties.SetHelpText(
            row,
            HubText("help.open_runtime"));
        row.Click += (_, _) =>
        {
            if (!CanInvoke(row) || row.Parent != card.RuntimeList
                || card.State.State.Snapshot?.Revision != topologyRevision) return;
            var error = card.OpenRuntime(runtime, topologyRevision);
            reportLeseLaunch?.Invoke(row, error is null);
            if (!lifetime.IsCancellationRequested) card.ReportWorkspaceResult(runtime, error);
        };
        return row;
    }

    private static TextBlock RuntimeMessage(string value) => new()
    {
        Text = value,
        Foreground = LeserpentTheme.Muted,
        FontSize = 12,
        TextWrapping = TextWrapping.Wrap,
    };

    private string HubText(string key) =>
        DesktopHubCatalogs.Resolve(localization, key);

    private string HubFormat(string key, params object[] values) =>
        DesktopHubCatalogs.Format(localization, key, values);

    // Bind only controls that live for the whole window. Dynamic rows are
    // projected from the current snapshot, never registered on every refresh.
    private void BindLabels(Action project)
    {
        project();
        labelBindings.Add(project);
    }

    private TextBlock BindText(DesktopTextKey key, TextBlock text)
    {
        BindLabels(() => text.Text = localization.Text(key));
        return text;
    }

    // Automation can retain a peer after row replacement or window closure.
    // Recheck its owner at dispatch, not just when the button is constructed.
    private bool CanInvoke(Button button) =>
        !lifetime.IsCancellationRequested && IsVisible && button.IsEffectivelyVisible
        && button.IsEffectivelyEnabled && TopLevel.GetTopLevel(button) == this;

    private void BindClick(Button button, Action action) =>
        button.Click += (_, _) =>
        {
            if (CanInvoke(button)) action();
        };

    private void BindAction(Button button, DesktopTextKey key, string hint)
    {
        BindLabels(() =>
        {
            button.Content = localization.Text(key);
            var guidance = HubText(hint);
            AutomationProperties.SetName(button, guidance);
            SetActionGuidance(button, guidance);
        });
    }

    private void OnLanguageChanged(object? sender, EventArgs args)
    {
        if (lifetime.IsCancellationRequested) return;
        LeseRevision++;
        FlowDirection = localization.FlowDirection;
        foreach (var project in labelBindings) project();
        ApplyTopologyFilter();
        if (statusPresentation is not null)
            statusText.Text = statusPresentation.Resolve(localization);
        AutomationProperties.SetName(statusText, HubFormat("a11y.status_value", statusText.Text ?? ""));
    }

    private void SetStatus(DesktopHubText presentation, IBrush foreground)
    {
        statusPresentation = presentation;
        SetStatusValue(presentation.Resolve(localization), foreground);
    }

    private void SetOpaqueStatus(string value, IBrush foreground)
    {
        statusPresentation = null;
        SetStatusValue(Safe(value), foreground);
    }

    private void SetStatusValue(string value, IBrush foreground)
    {
        // Re-localizing the current message does not publish a new one.
        statusRevision++;
        statusArea.Offset = default;
        statusText.Text = value;
        statusText.Foreground = foreground;
        statusText.IsVisible = true;
        AutomationProperties.SetName(
            statusText,
            HubFormat("a11y.status_value", value));
    }

    private void ApplyGettingStartedLocalization()
    {
        var title = HubText("onboarding.title");
        var body = HubText("onboarding.body");
        var advanced = HubText("onboarding.advanced");
        gettingStartedTitle.Text = title;
        gettingStartedBody.Text = body;
        advancedLifecycleActions.Header = advanced;
        AutomationProperties.SetName(gettingStartedCard, title);
        AutomationProperties.SetName(advancedLifecycleActions, advanced);
        AutomationProperties.SetHelpText(advancedLifecycleActions, body);
        ToolTip.SetTip(advancedLifecycleActions, body);
        if (localStartButton is { } startLocalButton)
        {
            var localName = localization.Text(DesktopTextKey.LocalOrchestra);
            startLocalButton.Content = $"{localization.Text(DesktopTextKey.Open)} {localName}";
            AutomationProperties.SetName(startLocalButton, HubFormat("a11y.open_daemon", Safe(localName)));
            SetActionGuidance(startLocalButton, body);
        }
    }

    private static void SetActionGuidance(Control control, string guidance)
    {
        AutomationProperties.SetHelpText(control, guidance);
        ToolTip.SetTip(control, guidance);
    }

    // Only the built-in name is a translation key. Operator labels stay literal.
    private static object DaemonCaption(DesktopDaemonConnection? connection) =>
        connection is null ? DesktopTextKey.LocalOrchestra : Safe(connection.DisplayName);

    private void OpenDaemon(Func<string?> open, Button button, DesktopDaemonConnection? connection)
    {
        var name = DaemonCaption(connection);
        SuspendHubAction(button);
        try
        {
            SetStatus(
                DesktopHubPresentation.Text("status.opening_daemon", name),
                LeserpentTheme.Primary);
            var error = open();
            reportLeseLaunch?.Invoke(button, error is null);
            if (lifetime.IsCancellationRequested) return;
            if (error is null)
                SetStatus(DesktopHubPresentation.Text("status.daemon_open", name), LeserpentTheme.Accent);
            else
                SetOpaqueStatus(error, LeserpentTheme.ErrorText);
        }
        finally
        {
            if (!lifetime.IsCancellationRequested) ResumeHubAction(button);
        }
    }

    private void ReportWorkspaceOpen(
        DesktopDaemonConnection? connection,
        RemoteRuntimeProjection runtime,
        string? error)
    {
        if (error is null)
        {
            SetStatus(
                DesktopHubPresentation.Text(
                    "status.runtime_requested",
                    Safe(runtime.Name),
                    DaemonCaption(connection)),
                LeserpentTheme.Primary);
            return;
        }
        SetOpaqueStatus(error, LeserpentTheme.ErrorText);
    }

    private static Border NodeGlyph(
        string text,
        IBrush background,
        IBrush foreground,
        double size = 40) => new()
        {
            Width = size,
            Height = size,
            Background = background,
            CornerRadius = new CornerRadius(size / 2),
            Child = new TextBlock
            {
                Text = text,
                Foreground = foreground,
                FontSize = 14,
                FontWeight = FontWeight.Bold,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            },
        };

    private static StackPanel NodeText(string title, string subtitle, string? detail = null)
    {
        var safeTitle = Safe(title);
        var safeSubtitle = Safe(subtitle);
        var titleText = new TextBlock
        {
            Text = safeTitle,
            Foreground = LeserpentTheme.Body,
            FontSize = 15,
            FontWeight = FontWeight.SemiBold,
            TextWrapping = TextWrapping.Wrap,
            MaxLines = 2,
            TextTrimming = TextTrimming.CharacterEllipsis,
        };
        var subtitleText = new TextBlock
        {
            Text = safeSubtitle,
            Foreground = LeserpentTheme.Muted,
            FontSize = 12,
            TextWrapping = TextWrapping.Wrap,
        };
        ToolTip.SetTip(titleText, safeTitle);
        ToolTip.SetTip(subtitleText, safeSubtitle);
        var panel = new StackPanel
        {
            Spacing = 3,
            VerticalAlignment = VerticalAlignment.Center,
            Children = { titleText, subtitleText },
        };
        if (!string.IsNullOrWhiteSpace(detail))
        {
            var safeDetail = Safe(detail);
            var detailText = new TextBlock
            {
                Text = safeDetail,
                Foreground = LeserpentTheme.Muted,
                FontSize = 11,
                TextWrapping = TextWrapping.Wrap,
            };
            ToolTip.SetTip(detailText, safeDetail);
            panel.Children.Add(detailText);
        }
        Grid.SetColumn(panel, 1);
        return panel;
    }

    private static Border CountBadge(string text) => new()
    {
        Background = LeserpentTheme.Panel,
        CornerRadius = new CornerRadius(12),
        Padding = new Thickness(10, 5),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock
        {
            Text = text,
            Foreground = LeserpentTheme.Primary,
            FontSize = 10,
            FontWeight = FontWeight.Bold,
            LetterSpacing = 1,
        },
    };

    private static string Safe(string value) => new(value
        .Where(character => !char.IsControl(character))
        .Take(512)
        .ToArray());

    private sealed class DaemonTopologyCard(
        string daemonId,
        Func<RemoteRuntimeProjection, ulong, string?> openRuntime,
        Func<CancellationToken, Task<RemoteTopologySnapshot>> load,
        TextBlock summary,
        TextBlock authoritySummary,
        StackPanel runtimeList,
        Button refreshButton,
        Button openButton,
        Button ruleButton,
        Button? manageButton,
        Border root)
    {
        public string DaemonId { get; } = daemonId;
        public string Name { get; set; } = string.Empty;
        public string Kind { get; set; } = string.Empty;
        public string Detail { get; set; } = string.Empty;
        public Func<RemoteRuntimeProjection, ulong, string?> OpenRuntime { get; } = openRuntime;
        public Func<CancellationToken, Task<RemoteTopologySnapshot>> Load { get; } = load;
        public TextBlock Summary { get; } = summary;
        public TextBlock AuthoritySummary { get; } = authoritySummary;
        public StackPanel RuntimeList { get; } = runtimeList;
        public Button RefreshButton { get; } = refreshButton;
        public Button OpenButton { get; } = openButton;
        public Button RuleButton { get; } = ruleButton;
        public Button? ManageButton { get; } = manageButton;
        public Border Root { get; } = root;
        public RemoteTopologyStateMachine State { get; } = new();
        public long StandaloneRefreshRevision { get; set; }
        public int RenderedRuntimeCount { get; set; }
        public Action<RemoteRuntimeProjection, string?> ReportWorkspaceResult { get; set; } =
            (_, _) => { };
    }

    private enum TopologyRefreshTrigger
    {
        Startup,
        Periodic,
        Operator,
    }
}
