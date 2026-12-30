using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;

internal sealed record DesktopTutorialStep(
    string Label,
    string Title,
    string Summary,
    IReadOnlyList<string> Points,
    string Model);

internal sealed class DesktopTutorialWindow : Window
{
    internal DesktopTutorialView Lesson { get; }

    public DesktopTutorialWindow(DesktopLocalization? localization = null)
    {
        var locale = localization ?? DesktopLocalization.ForVerification();
        DesktopTutorialView.VerifyContentContract();
        Width = DesktopTutorialView.DefaultSize.Width;
        Height = DesktopTutorialView.DefaultSize.Height;
        MinWidth = DesktopTutorialView.Compact.Width;
        MinHeight = DesktopTutorialView.Compact.Height;
        SizeToContent = SizeToContent.Manual;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        CanResize = true;
        Background = LeserpentTheme.Canvas;
        FontFamily = DesktopReadingVisuals.Font;
        Lesson = new DesktopTutorialView(locale, Close);
        Content = Lesson;
        DesktopReadingNavigation.GuardSpaceRelease(this);

        void UpdateTitle()
        {
            Title = $"Leserpent / {locale.Text(DesktopTextKey.LearningCenter).TrimEnd('.')}";
            FlowDirection = locale.FlowDirection;
        }
        void LanguageChanged(object? sender, EventArgs args)
        {
            UpdateTitle();
            Lesson.ApplyLocalization();
        }
        UpdateTitle();
        Opened += (_, _) => Lesson.FocusStep();
        locale.Changed += LanguageChanged;
        Closed += (_, _) =>
        {
            locale.Changed -= LanguageChanged;
            Lesson.Retire();
        };
    }
}

internal sealed partial class DesktopTutorialView : Grid
{
    internal static readonly Size DefaultSize = new(820, 620);
    internal static readonly Size Compact = new(520, 460);
    private Action? requestClose;
    private readonly DesktopLocalization localization;
    private readonly List<Control> auditedControls = [];
    private readonly List<Button> stepButtons = [];
    private readonly TextBlock progressText = new()
    {
        Foreground = LeserpentTheme.Muted,
        FontSize = 12,
        FontWeight = FontWeight.SemiBold,
        TextWrapping = TextWrapping.Wrap,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly TextBlock lessonLabel = new()
    {
        Foreground = LeserpentTheme.Accent,
        FontSize = 12,
        FontWeight = FontWeight.Bold,
        LetterSpacing = 1.8,
        TextWrapping = TextWrapping.Wrap,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly TextBlock lessonTitle = new()
    {
        Foreground = LeserpentTheme.Primary,
        FontSize = 28,
        FontWeight = FontWeight.Bold,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock lessonSummary = new()
    {
        Foreground = LeserpentTheme.Body,
        FontSize = 15,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly StackPanel lessonPoints = new() { Spacing = 11 };
    private readonly StackPanel article = new() { Spacing = 16 };
    private readonly StackPanel guide = new() { Spacing = 5 };
    private readonly ScrollViewer lessonScroll = new()
    {
        VerticalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Auto,
        HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled,
    };
    private readonly TextBlock modelText = new()
    {
        Foreground = LeserpentTheme.Primary,
        FontFamily = new FontFamily("Menlo, Cascadia Mono, monospace"),
        FontSize = 13,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock tutorialKicker = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock tutorialHeading = new() { TextWrapping = TextWrapping.Wrap };
    private readonly TextBlock tutorialBody = new() { TextWrapping = TextWrapping.Wrap };
    private readonly Button previousButton = new()
    {
        Content = string.Empty,
        Padding = new Thickness(10, 8),
    };
    private readonly Button nextButton = new()
    {
        Content = string.Empty,
        Background = LeserpentTheme.Accent,
        Foreground = Brushes.Black,
        FontWeight = FontWeight.SemiBold,
        Padding = new Thickness(14, 8),
    };
    private readonly Button closeButton = new()
    {
        Content = string.Empty,
        Padding = new Thickness(10, 8),
    };
    private int selectedStep;
    private DesktopTutorialStep[] CurrentSteps { get; set; }
    private (string Language, FlowDirection Direction)? displayedCatalog;

    internal DesktopTutorialView(DesktopLocalization localization, Action close)
    {
        this.localization = localization;
        requestClose = close;
        CurrentSteps = DesktopTutorialCatalogs.Steps(localization);

        ConfigureNavigationControl(
            progressText,
            "desktop-tutorial-progress",
            TutorialText("a11y.progress"),
            TutorialText("help.progress"));
        AutomationProperties.SetLiveSetting(progressText, AutomationLiveSetting.Polite);
        ConfigureNavigationControl(
            previousButton,
            "desktop-tutorial-previous",
            TutorialText("a11y.previous"),
            ArrowHelp(next: false));
        ConfigureNavigationControl(
            nextButton,
            "desktop-tutorial-next",
            TutorialText("a11y.next"),
            ArrowHelp(next: true));
        ConfigureNavigationControl(
            closeButton,
            "desktop-tutorial-close",
            TutorialText("a11y.close"),
            TutorialText("help.close"));
        previousButton.Click += (_, _) => ShowStep(selectedStep - 1);
        nextButton.Click += (_, _) =>
        {
            if (selectedStep == CurrentSteps.Length - 1)
            {
                requestClose?.Invoke();
                return;
            }
            ShowStep(selectedStep + 1);
        };
        closeButton.Click += (_, _) => requestClose?.Invoke();

        var stepGrid = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("*,*,*,*,*,*"),
            ColumnSpacing = 8,
        };
        for (var index = 0; index < CurrentSteps.Length; index++)
        {
            var capturedIndex = index;
            var button = new Button
            {
                Content = new TextBlock { Text = $"{index + 1:00}" },
                HorizontalAlignment = HorizontalAlignment.Stretch,
                HorizontalContentAlignment = HorizontalAlignment.Center,
                Padding = new Thickness(10, 7),
            };
            ConfigureNavigationControl(
                button,
                $"desktop-tutorial-step-{index + 1}",
                TutorialFormat(
                    "a11y.step.open",
                    index + 1,
                    CurrentSteps[index].Title),
                TutorialFormat(
                    "help.step.jump",
                    CurrentSteps[index].Label));
            ToolTip.SetTip(button, CurrentSteps[index].Title);
            button.Click += (_, _) => ShowStep(capturedIndex);
            Grid.SetColumn(button, index);
            stepGrid.Children.Add(button);
            stepButtons.Add(button);
        }

        var lesson = new StackPanel
        {
            Spacing = 16,
            Children =
            {
                lessonTitle,
                lessonSummary,
                new Border
                {
                    Height = 1,
                    Background = LeserpentTheme.PanelBorder,
                    Margin = new Thickness(0, 2),
                },
                lessonPoints,
                new Border
                {
                    Background = Brush.Parse("#2A2113"),
                    BorderBrush = LeserpentTheme.PanelBorder,
                    BorderThickness = new Thickness(1),
                    CornerRadius = new CornerRadius(8),
                    Padding = new Thickness(14, 11),
                    Child = modelText,
                },
            },
        };
        var lessonCard = new Border
        {
            Background = LeserpentTheme.Panel,
            BorderBrush = LeserpentTheme.PanelBorder,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(12),
            Padding = new Thickness(24, 22),
            Child = lesson,
        };
        tutorialKicker.Foreground = LeserpentTheme.Accent;
        tutorialKicker.FontSize = 13;
        tutorialKicker.FontWeight = FontWeight.Bold;
        tutorialKicker.LetterSpacing = 2;
        tutorialHeading.Foreground = LeserpentTheme.Primary;
        tutorialHeading.FontSize = 25;
        tutorialHeading.FontWeight = FontWeight.Bold;
        tutorialBody.Foreground = LeserpentTheme.Muted;
        tutorialBody.FontSize = 13;
        guide.Children.Add(tutorialKicker);
        guide.Children.Add(tutorialHeading);
        guide.Children.Add(tutorialBody);
        article.Children.Add(guide);
        article.Children.Add(lessonCard);
        lessonScroll.Content = article;
        var status = new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("*,Auto"),
            ColumnSpacing = 12,
            Children = { lessonLabel, progressText },
        };
        Grid.SetColumn(progressText, 1);
        var footer = new WrapPanel
        {
            HorizontalAlignment = HorizontalAlignment.Right,
            ItemSpacing = 10,
            LineSpacing = 8,
            Children = { previousButton, closeButton, nextButton },
        };
        RowDefinitions = RowDefinitions.Parse("Auto,Auto,*,Auto");
        RowSpacing = 12;
        Margin = new Thickness(22, 18);
        Children.Add(status);
        Children.Add(stepGrid);
        Children.Add(lessonScroll);
        Children.Add(footer);
        Grid.SetRow(stepGrid, 1);
        Grid.SetRow(lessonScroll, 2);
        Grid.SetRow(footer, 3);
        AddHandler(KeyDownEvent, OnKeyDown, RoutingStrategies.Tunnel);
        ApplyLocalization();
    }

    public static void VerifyContentContract()
    {
        DesktopTutorialCatalogs.VerifyContract();
        foreach (var locale in DesktopLocalization.OfficialLocales.Where(
            locale => locale.BuiltIn))
        {
            var steps = DesktopTutorialCatalogs.Steps(
                DesktopLocalization.ForVerification(locale.Locale));
            var titles = new HashSet<string>(StringComparer.Ordinal);
            if (steps.Length != 6
                || steps.Any(step => !ValidText(step.Label, 40)
                    || !ValidText(step.Title, 80)
                    || !titles.Add(step.Title)
                    || !ValidText(step.Summary, 500)
                    || step.Points.Count is < 3 or > 5
                    || step.Points.Any(point => !ValidText(point, 240))
                    || !ValidText(step.Model, 160)))
            {
                throw new InvalidDataException("desktop tutorial content contract drifted");
            }
        }
        var completeText = string.Join(
            '\n',
            DesktopTutorialCatalogs.Steps(DesktopLocalization.ForVerification())
                .SelectMany(step => step.Points.Prepend(step.Summary)));
        foreach (var required in new[]
        {
            "leserpentd",
            "Gewyvern",
            "authenticated capability",
            "Leselang",
            "Automation IDs",
        })
        {
            if (!completeText.Contains(required, StringComparison.Ordinal))
            {
                throw new InvalidDataException(
                    $"desktop tutorial omitted required concept {required}");
            }
        }
    }

    private void ConfigureNavigationControl(
        Control control,
        string automationId,
        string name,
        string helpText)
    {
        AutomationProperties.SetAutomationId(control, automationId);
        AutomationProperties.SetName(control, name);
        AutomationProperties.SetHelpText(control, helpText);
        if (control is Button) control.FocusAdorner = DesktopReadingVisuals.FocusRing;
        auditedControls.Add(control);
    }

    internal void FocusStep() => stepButtons[selectedStep].Focus(NavigationMethod.Tab);
    internal void Retire() => requestClose = null;

    internal void ApplyLocalization()
    {
        // Shell-only packs do not translate the tour. Pinning the already displayed
        // language still changes the preference, but must not restart the lesson.
        var catalog = (localization.Active.BuiltIn ? localization.Active.Locale : "en",
            localization.FlowDirection);
        if (displayedCatalog == catalog) return;
        if (displayedCatalog != null) CurrentSteps = DesktopTutorialCatalogs.Steps(localization);
        displayedCatalog = catalog;
        FlowDirection = localization.FlowDirection;
        tutorialKicker.Text = localization.Text(DesktopTextKey.TutorialKicker);
        tutorialHeading.Text = localization.Text(DesktopTextKey.TutorialHeading);
        tutorialBody.Text = localization.Text(DesktopTextKey.TutorialBody);
        previousButton.Content = localization.Text(DesktopTextKey.Previous);
        closeButton.Content = localization.Text(DesktopTextKey.Close);
        AutomationProperties.SetHelpText(progressText, TutorialText("help.progress"));
        AutomationProperties.SetName(previousButton, TutorialText("a11y.previous"));
        AutomationProperties.SetHelpText(previousButton, ArrowHelp(next: false));
        AutomationProperties.SetName(closeButton, TutorialText("a11y.close"));
        AutomationProperties.SetHelpText(closeButton, TutorialText("help.close"));
        for (var index = 0; index < stepButtons.Count; index++)
        {
            ToolTip.SetTip(stepButtons[index], CurrentSteps[index].Title);
            AutomationProperties.SetHelpText(
                stepButtons[index],
                TutorialFormat("help.step.jump", CurrentSteps[index].Label));
        }
        RenderStep();
    }

    private void ShowStep(int index)
    {
        if (requestClose is null || index < 0 || index >= CurrentSteps.Length || selectedStep == index) return;
        selectedStep = index;
        RenderStep();
    }

    private void RenderStep()
    {
        LeseRevision++;
        lessonScroll.Offset = default;
        var index = selectedStep;
        // Introduce the tour once. On later pages the lesson comes first, including for readers.
        var guideIndex = index == 0 ? 0 : 1;
        if (article.Children[guideIndex] != guide)
            article.Children.Move(1 - guideIndex, guideIndex);
        var step = CurrentSteps[index];
        lessonLabel.Text = step.Label;
        lessonTitle.Text = step.Title;
        lessonSummary.Text = step.Summary;
        modelText.Text = step.Model;
        lessonPoints.Children.Clear();
        foreach (var point in step.Points)
        {
            lessonPoints.Children.Add(Point(point));
        }
        for (var stepIndex = 0; stepIndex < stepButtons.Count; stepIndex++)
        {
            var selected = stepIndex == index;
            var button = stepButtons[stepIndex];
            button.Background = selected ? LeserpentTheme.Accent : LeserpentTheme.Panel;
            button.Foreground = selected ? Brushes.Black : LeserpentTheme.Primary;
            button.BorderBrush = selected ? LeserpentTheme.Accent : LeserpentTheme.PanelBorder;
            button.FontWeight = selected ? FontWeight.Bold : FontWeight.SemiBold;
            ((TextBlock)button.Content!).TextDecorations = selected ? TextDecorations.Underline : null;
            AutomationProperties.SetName(
                button,
                selected
                    ? TutorialFormat(
                        "a11y.step.current",
                        stepIndex + 1,
                        CurrentSteps[stepIndex].Title)
                    : TutorialFormat(
                        "a11y.step.open",
                        stepIndex + 1,
                        CurrentSteps[stepIndex].Title));
        }
        if (index == 0 && previousButton.IsFocused)
            stepButtons[0].Focus(NavigationMethod.Tab);
        previousButton.IsEnabled = index > 0;
        var finalStep = index == CurrentSteps.Length - 1;
        nextButton.Content = finalStep
            ? localization.Text(DesktopTextKey.Finish)
            : localization.Text(DesktopTextKey.Next);
        AutomationProperties.SetName(
            nextButton,
            finalStep
                ? TutorialText("a11y.next.finish")
                : TutorialText("a11y.next"));
        AutomationProperties.SetHelpText(
            nextButton,
            finalStep
                ? TutorialText("help.next.finish")
                : ArrowHelp(next: true));
        progressText.Text = localization.Format(
            DesktopTextKey.StepProgress,
            index + 1,
            CurrentSteps.Length);
        AutomationProperties.SetName(
            progressText,
            TutorialFormat(
                "a11y.progress.current",
                index + 1,
                CurrentSteps.Length,
                step.Title));
    }

    private string TutorialText(string key) =>
        DesktopTutorialCatalogs.Resolve(localization, key);

    private string TutorialFormat(string key, params object[] values) =>
        DesktopTutorialCatalogs.Format(localization, key, values);

    private static Key ForwardArrow(FlowDirection direction) =>
        direction == FlowDirection.RightToLeft ? Key.Left : Key.Right;

    private string ArrowHelp(bool next) =>
        TutorialText(next == (ForwardArrow(localization.FlowDirection) == Key.Right)
            ? "help.next" : "help.previous");

    private static int? StepForKey(Key key, KeyModifiers modifiers, FlowDirection direction, int step, int count)
    {
        if (modifiers != KeyModifiers.None) return null;
        var target = key switch
        {
            Key.Left or Key.Right => step + (key == ForwardArrow(direction) ? 1 : -1),
            Key.Home => 0,
            Key.End => count - 1,
            >= Key.D1 and <= Key.D6 => key - Key.D1,
            >= Key.NumPad1 and <= Key.NumPad6 => key - Key.NumPad1,
            _ => (int?)null,
        };
        return target is { } index ? Math.Clamp(index, 0, count - 1) : null;
    }

    private void OnKeyDown(object? sender, KeyEventArgs eventArgs)
    {
        if (eventArgs.Handled || requestClose is null) return;
        if (StepForKey(eventArgs.Key, eventArgs.KeyModifiers, FlowDirection,
                selectedStep, CurrentSteps.Length) is { } step)
        {
            eventArgs.Handled = true;
            if (step != selectedStep) ShowStep(step);
            FocusStep();
            return;
        }
        if (eventArgs.KeyModifiers != KeyModifiers.None) return;
        if (eventArgs.Key == Key.Escape)
        {
            eventArgs.Handled = true;
            requestClose();
            return;
        }
        if (eventArgs.Key is Key.Up or Key.Down or Key.PageUp or Key.PageDown)
            eventArgs.Handled = DesktopReadingNavigation.Move(lessonScroll, eventArgs.Key, lessonSummary.FontSize);
    }

    private static Control Point(string text)
    {
        var body = new TextBlock
        {
            Text = text,
            Foreground = LeserpentTheme.Body,
            FontSize = 14,
            TextWrapping = TextWrapping.Wrap,
        };
        Grid.SetColumn(body, 1);
        return new Grid
        {
            ColumnDefinitions = ColumnDefinitions.Parse("Auto,*"),
            ColumnSpacing = 10,
            Children =
            {
                new TextBlock
                {
                    Text = "+",
                    Foreground = LeserpentTheme.Accent,
                    FontSize = 15,
                    FontWeight = FontWeight.Bold,
                },
                body,
            },
        };
    }

    private static bool ValidText(string value, int maxLength) =>
        value.Length is > 0
        && value.Length <= maxLength
        && value == value.Trim()
        && !value.Any(char.IsControl);
}
