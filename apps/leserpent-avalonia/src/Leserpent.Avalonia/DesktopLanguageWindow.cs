using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;
using Shortcut = DesktopLanguageReview.Shortcut;

internal sealed class DesktopLanguageWindow : Window
{
    internal DesktopLanguageForm Form { get; }

    public DesktopLanguageWindow(
        DesktopLocalization localization,
        Action? applied = null,
        IReadOnlyList<DesktopLanguagePackSource>? languagePackSources = null,
        Func<DesktopLanguagePackSource, string, CancellationToken, Task<DesktopLanguagePackDownload>>? downloadLanguagePack = null)
    {
        Title = localization.Text(DesktopTextKey.LanguageSettingsTitle);
        Width = DesktopLanguageForm.DefaultSize.Width;
        MinWidth = DesktopLanguageForm.Compact.Width;
        Height = DesktopLanguageForm.DefaultSize.Height;
        MinHeight = DesktopLanguageForm.Compact.Height;
        SizeToContent = SizeToContent.Manual;
        CanResize = true;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Background = LeserpentTheme.Canvas;
        FontFamily = DesktopReadingVisuals.Font;
        FlowDirection = localization.FlowDirection;
        Form = new DesktopLanguageForm(localization, applied, Close, languagePackSources ?? [], downloadLanguagePack);
        Content = Form;
        DesktopReadingNavigation.GuardSpaceRelease(this);
        Opened += (_, _) => Form.FocusChoice();
        Closed += (_, _) => Form.Retire();
    }
}

internal sealed partial class DesktopLanguageForm : Grid
{
    internal static readonly Size DefaultSize = new(610, 740);
    internal static readonly Size Compact = new(480, 430);
    private readonly Action close;
    private readonly DesktopLocalization localization;
    private readonly Action? applied;
    private readonly IReadOnlyList<DesktopLanguagePackSource> languagePackSources;
    private readonly Func<
        DesktopLanguagePackSource,
        string,
        CancellationToken,
        Task<DesktopLanguagePackDownload>>? downloadLanguagePack;
    private readonly CancellationTokenSource lifetime = new();
    private readonly List<Control> auditedControls = [];
    private readonly ComboBox languageBox = new()
    {
        MinWidth = 310,
        HorizontalAlignment = HorizontalAlignment.Stretch,
    };
    private readonly TextBlock coverageText = new()
    {
        Foreground = LeserpentTheme.Body,
        FontSize = 13,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock reviewText = new()
    {
        Foreground = LeserpentTheme.Primary,
        FontSize = 14,
        FontWeight = FontWeight.SemiBold,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly TextBlock statusText = new()
    {
        Foreground = LeserpentTheme.ErrorText,
        FontSize = 12,
        TextWrapping = TextWrapping.Wrap,
        IsVisible = false,
    };
    private readonly ScrollViewer body = new();
    private readonly ScrollViewer feedback = new() { MaxHeight = 132 };
    private readonly TextBlock languagePackText = new()
    {
        Foreground = LeserpentTheme.Body,
        FontSize = 13,
        TextWrapping = TextWrapping.Wrap,
    };
    private readonly ComboBox languagePackSourceBox = new()
    {
        MinWidth = 310,
        HorizontalAlignment = HorizontalAlignment.Stretch,
    };
    private readonly Button downloadLanguagePackButton = new()
    {
        Padding = new Thickness(16, 8),
        Margin = new Thickness(0, 0, 10, 8),
    };
    private readonly Button installLanguagePackButton = new()
    {
        Padding = new Thickness(16, 8),
        Margin = new Thickness(0, 0, 10, 8),
    };
    private readonly Button removeLanguagePackButton = new()
    {
        Padding = new Thickness(16, 8),
        Margin = new Thickness(0, 0, 0, 8),
    };
    private readonly Button cancelButton = new()
    {
        Padding = new Thickness(18, 8),
    };
    private readonly Button applyButton = new()
    {
        Background = LeserpentTheme.Accent,
        Foreground = Brushes.Black,
        FontWeight = FontWeight.SemiBold,
        Padding = new Thickness(22, 8),
    };
    private readonly DesktopLanguageReview review;
    private bool languagePackOperationInProgress;
    private CancellationTokenSource? pendingPackInput;
    private (Control Origin, Control Waiting)? packFocus;

    internal DesktopLanguageForm(
        DesktopLocalization localization,
        Action? applied,
        Action close,
        IReadOnlyList<DesktopLanguagePackSource> languagePackSources,
        Func<
            DesktopLanguagePackSource,
            string,
            CancellationToken,
            Task<DesktopLanguagePackDownload>>? downloadLanguagePack)
    {
        this.localization = localization;
        this.applied = applied;
        this.close = close;
        this.languagePackSources = languagePackSources.ToArray();
        this.downloadLanguagePack = downloadLanguagePack;
        if ((this.languagePackSources.Count > 0 && downloadLanguagePack is null)
            || this.languagePackSources.Select(source => source.SourceId)
                .Distinct(StringComparer.Ordinal).Count() != this.languagePackSources.Count
            || this.languagePackSources.Select(source => source.Endpoint)
                .Distinct().Count() != this.languagePackSources.Count)
        {
            throw new InvalidDataException(
                "desktop language-pack sources are inconsistent");
        }
        review = new DesktopLanguageReview(localization);

        languageBox.ItemsSource = review.Choices;
        languageBox.SelectedItem = review.Current;
        languagePackSourceBox.ItemsSource = this.languagePackSources;
        languagePackSourceBox.SelectedItem = this.languagePackSources.FirstOrDefault();
        ConfigureControl(
            languageBox,
            "desktop-language-choice",
            localization.Text(DesktopTextKey.LanguagePreference));
        ConfigureControl(
            coverageText,
            "desktop-language-coverage",
            localization.Text(DesktopTextKey.DesktopCoverage));
        ConfigureControl(
            reviewText,
            "desktop-language-review",
            localization.Text(DesktopTextKey.LanguagePreference));
        ConfigureControl(
            statusText,
            "desktop-language-status",
            localization.Text(DesktopTextKey.LanguagePreference));
        ConfigureControl(
            languagePackText,
            "desktop-language-pack-status",
            localization.Text(DesktopTextKey.LanguagePacks));
        ConfigureControl(
            languagePackSourceBox,
            "desktop-language-pack-source",
            localization.Text(DesktopTextKey.LanguagePackSource));
        ConfigureControl(
            downloadLanguagePackButton,
            "desktop-language-pack-download",
            localization.Text(DesktopTextKey.DownloadLanguagePack));
        ConfigureControl(
            installLanguagePackButton,
            "desktop-language-pack-install",
            localization.Text(DesktopTextKey.InstallLanguagePack));
        ConfigureControl(
            removeLanguagePackButton,
            "desktop-language-pack-remove",
            localization.Text(DesktopTextKey.RemoveLanguagePack));
        ConfigureControl(
            cancelButton,
            "desktop-language-cancel",
            localization.Text(DesktopTextKey.Cancel));
        ConfigureControl(
            applyButton,
            "desktop-language-apply",
            localization.Text(DesktopTextKey.Apply));
        AutomationProperties.SetLiveSetting(reviewText, AutomationLiveSetting.Polite);
        cancelButton.Content = localization.Text(DesktopTextKey.Cancel);
        var shortcut = DesktopLanguageReview.ApplyModifier == KeyModifiers.Meta ? "Cmd+Enter" : "Ctrl+Enter";
        applyButton.Content = $"{localization.Text(DesktopTextKey.Apply)}  ({shortcut})";
        AutomationProperties.SetHelpText(applyButton, shortcut);
        installLanguagePackButton.Content = localization.Text(
            DesktopTextKey.InstallLanguagePack);
        removeLanguagePackButton.Content = localization.Text(
            DesktopTextKey.RemoveLanguagePack);
        downloadLanguagePackButton.Content = localization.Text(
            DesktopTextKey.DownloadLanguagePack);
        languageBox.SelectionChanged += (_, _) =>
        {
            LanguageInputChanged();
            ClearStatus();
            UpdateCoverage();
        };
        languagePackSourceBox.SelectionChanged += (_, _) =>
        {
            LanguageInputChanged();
            ClearStatus();
            UpdateActionAvailability();
        };
        cancelButton.Click += (_, _) => CancelSelection();
        applyButton.Click += (_, _) => ApplySelection();
        installLanguagePackButton.Click += async (_, _) => await InstallLanguagePackAsync();
        downloadLanguagePackButton.Click += async (_, _) =>
            await DownloadSelectedLanguagePackAsync();
        removeLanguagePackButton.Click += (_, _) => RemoveSelectedLanguagePack();

        var header = new StackPanel
        {
            Spacing = 6,
            Children =
            {
                new TextBlock
                {
                    Text = localization.Text(DesktopTextKey.LanguageSettingsKicker),
                    Foreground = LeserpentTheme.Accent,
                    FontSize = 12,
                    FontWeight = FontWeight.Bold,
                    LetterSpacing = 1.8,
                    TextWrapping = TextWrapping.Wrap,
                },
                new TextBlock
                {
                    Text = localization.Text(DesktopTextKey.LanguageSettingsHeading),
                    Foreground = LeserpentTheme.Primary,
                    FontSize = 26,
                    FontWeight = FontWeight.Bold,
                    TextWrapping = TextWrapping.Wrap,
                },
                new TextBlock
                {
                    Text = localization.Text(DesktopTextKey.LanguageSettingsBody),
                    Foreground = LeserpentTheme.Muted,
                    FontSize = 13,
                    TextWrapping = TextWrapping.Wrap,
                },
            },
        };
        var picker = new Border
        {
            Background = LeserpentTheme.Panel,
            BorderBrush = LeserpentTheme.PanelBorder,
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(12),
            Padding = new Thickness(20, 18),
            Child = new StackPanel
            {
                Spacing = 9,
                Children =
                {
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.LanguagePreference),
                        TextWrapping = TextWrapping.Wrap,
                        Foreground = LeserpentTheme.Primary,
                        FontWeight = FontWeight.SemiBold,
                    },
                    languageBox,
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.DesktopCoverage),
                        TextWrapping = TextWrapping.Wrap,
                        Foreground = LeserpentTheme.Muted,
                        FontSize = 12,
                        FontWeight = FontWeight.SemiBold,
                        Margin = new Thickness(0, 7, 0, 0),
                    },
                    coverageText,
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.AppliesImmediately),
                        Foreground = LeserpentTheme.Muted,
                        FontSize = 12,
                        TextWrapping = TextWrapping.Wrap,
                    },
                    new Border
                    {
                        Height = 1,
                        Margin = new Thickness(0, 8, 0, 2),
                        Background = LeserpentTheme.PanelBorder,
                    },
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.LanguagePacks),
                        TextWrapping = TextWrapping.Wrap,
                        Foreground = LeserpentTheme.Primary,
                        FontWeight = FontWeight.SemiBold,
                    },
                    languagePackText,
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.LanguagePackSource),
                        TextWrapping = TextWrapping.Wrap,
                        Foreground = LeserpentTheme.Muted,
                        FontSize = 12,
                        FontWeight = FontWeight.SemiBold,
                    },
                    languagePackSourceBox,
                    new TextBlock
                    {
                        Text = localization.Text(DesktopTextKey.LanguagePackSourceHint),
                        Foreground = LeserpentTheme.Muted,
                        FontSize = 12,
                        TextWrapping = TextWrapping.Wrap,
                    },
                    new WrapPanel
                    {
                        Orientation = Orientation.Horizontal,
                        Children =
                        {
                            downloadLanguagePackButton,
                            installLanguagePackButton,
                            removeLanguagePackButton,
                        },
                    },
                },
            },
        };
        var buttons = new WrapPanel
        {
            Orientation = Orientation.Horizontal,
            ItemSpacing = 10,
            LineSpacing = 8,
            HorizontalAlignment = HorizontalAlignment.Right,
            Children = { cancelButton, applyButton },
        };
        ConfigureReadingArea(body, DesktopTextKey.LanguageSettingsHeading,
            new StackPanel { Spacing = 14, Children = { header, picker } });
        ConfigureReadingArea(feedback, DesktopTextKey.LanguagePreference,
            new StackPanel { Spacing = 8, Children = { statusText, reviewText } });
        var footer = new StackPanel
        {
            Spacing = 10,
            Children =
            {
                new Border { Height = 1, Background = LeserpentTheme.PanelBorder },
                feedback, buttons,
            },
        };
        SetRow(footer, 1);
        Margin = new Thickness(22, 18);
        RowDefinitions = RowDefinitions.Parse("*,Auto");
        RowSpacing = 12;
        Children.Add(body);
        Children.Add(footer);
        DetachedFromVisualTree += (_, _) => LanguageInputChanged();
        AddHandler(KeyDownEvent, OnLanguageKeyDown, Avalonia.Interactivity.RoutingStrategies.Tunnel);
        GotFocus += (_, args) =>
        {
            if (packFocus is { } pair && args.Source != pair.Waiting) packFocus = null;
        };
        UpdateCoverage();
    }

    internal void FocusChoice() => languageBox.Focus(NavigationMethod.Tab);
    internal void Retire()
    {
        if (lifetime.IsCancellationRequested) return;
        LeseRevision++;
        lifetime.Cancel();
    }

    private void LanguageInputChanged()
    {
        LeseRevision++;
        // Returning to the same item does not reauthorize an older picker or download.
        if (pendingPackInput is not null)
        {
            packFocus = null;
            pendingPackInput.Cancel();
        }
    }

    private void ConfigureReadingArea(ScrollViewer area, DesktopTextKey name, StackPanel content)
    {
        area.HorizontalScrollBarVisibility = Avalonia.Controls.Primitives.ScrollBarVisibility.Disabled;
        area.FocusAdorner = DesktopReadingVisuals.FocusRing;
        // Count the space for the outline and scrollbar in the scroll extent.
        // Presenter padding alone can clip a one-line message in the Fluent theme.
        content.Margin = new Thickness(8, 4);
        area.Content = content;
        area.IsTabStop = true;
        area.Focusable = false;
        AutomationProperties.SetName(area, localization.Text(name));
        DesktopReadingNavigation.ObserveViewport(area, reading =>
        {
            if (lifetime.IsCancellationRequested) return;
            var overflow = area.ScrollBarMaximum.Y > 0;
            if (!overflow && area.IsFocused && !languageBox.Focus(NavigationMethod.Tab))
                cancelButton.Focus(NavigationMethod.Tab);
            area.Focusable = overflow;

            if (area == body && overflow)
            {
                if (area.IsFocused && reading) packFocus = null;
                if (OpenMenu == null) DesktopReadingNavigation.KeepFocusVisible(body, reading);
            }
        });
    }

    private ComboBox? OpenMenu => languageBox.IsDropDownOpen ? languageBox
        : languagePackSourceBox.IsDropDownOpen ? languagePackSourceBox : null;

    private void OnLanguageKeyDown(object? sender, KeyEventArgs args)
    {
        if (args.Handled || lifetime.IsCancellationRequested) return;
        var menu = OpenMenu;
        if (menu == null && args.KeyModifiers == KeyModifiers.None)
        {
            // A page turn can move the picker completely out of view. Give focus to
            // the visible reading area before scrolling; arrows on a picker still select.
            if (args.Key is Key.PageUp or Key.PageDown && body.IsKeyboardFocusWithin
                && !body.IsFocused && body.Focusable)
                body.Focus(NavigationMethod.Tab);
            if ((args.Source == feedback && DesktopReadingNavigation.Move(feedback, args.Key, reviewText.FontSize))
                || (body.IsFocused && DesktopReadingNavigation.Move(body, args.Key, coverageText.FontSize)))
            {
                // A reading key is intentional even at the first or last line.
                packFocus = null;
                args.Handled = true;
                return;
            }
        }
        var shortcut = DesktopLanguageReview.ResolveShortcut(
            args.Key, args.KeyModifiers, menu != null, CanApply(languageBox.SelectedItem as DesktopLanguageChoice));
        if (shortcut == Shortcut.None) return;
        args.Handled = true;
        if (shortcut == Shortcut.CloseMenu && menu != null) menu.IsDropDownOpen = false;
        else if (shortcut == Shortcut.Cancel) CancelSelection();
        else if (shortcut == Shortcut.Apply) ApplySelection();
    }

    private void UpdateCoverage()
    {
        if (languageBox.SelectedItem is not DesktopLanguageChoice choice)
        {
            coverageText.Text = string.Empty;
            languagePackText.Text = string.Empty;
            removeLanguagePackButton.IsEnabled = false;
            UpdateActionAvailability();
            return;
        }
        var coverage = choice.Locale.Coverage switch
        {
            DesktopLocaleCoverage.Complete => DesktopTextKey.CoverageComplete,
            DesktopLocaleCoverage.Core => DesktopTextKey.CoverageCore,
            _ => DesktopTextKey.CoverageFallback,
        };
        coverageText.Text = $"{choice.Locale.NativeName} ({choice.Locale.Locale}) · {localization.Text(coverage)}";
        UpdateLanguagePackState(choice.Locale);
    }

    private Task<string> InstallLanguagePackAsync() =>
        RunLanguagePackOperationAsync(async token =>
        {
            await using var stream = await PickLanguagePackAsync(token);
            token.ThrowIfCancellationRequested();
            if (stream is null) return null;
            return await localization.InstallLanguagePackAsync(stream, cancellationToken: token);
        });

    private async Task<Stream?> PickLanguagePackAsync(CancellationToken token)
    {
        IReadOnlyList<IStorageFile> files;
        try
        {
            if (LesePicker is { } pick) return await pick(token);
            var storage = TopLevel.GetTopLevel(this)?.StorageProvider
                ?? throw new InvalidOperationException("Language settings are not attached to a desktop");
            files = await storage.OpenFilePickerAsync(new FilePickerOpenOptions
            {
                Title = localization.Text(DesktopTextKey.InstallLanguagePack),
                AllowMultiple = false,
                FileTypeFilter =
                [
                    new FilePickerFileType(
                        localization.Text(DesktopTextKey.LanguagePacks))
                    {
                        Patterns = ["*.json"],
                        AppleUniformTypeIdentifiers = ["public.json"],
                        MimeTypes = ["application/json"],
                    },
                ],
            });
        }
        catch (OperationCanceledException) when (!token.IsCancellationRequested)
        {
            // Dismissing a native picker may cancel the task instead of returning no files.
            return null;
        }
        token.ThrowIfCancellationRequested();
        return files.Count == 1 ? await files[0].OpenReadAsync() : null;
    }

    private Task<string> DownloadSelectedLanguagePackAsync()
    {
        if (languageBox.SelectedItem is not DesktopLanguageChoice choice
            || choice.Locale.BuiltIn
            || languagePackSourceBox.SelectedItem is not DesktopLanguagePackSource source
            || !languagePackSources.Any(item => ReferenceEquals(item, source))
            || downloadLanguagePack is null)
        {
            return Task.FromResult("disabled");
        }
        return RunLanguagePackOperationAsync(async token =>
        {
            SetStatus(localization.Text(DesktopTextKey.LanguagePackDownloading), failed: false);
            var downloaded = await downloadLanguagePack(
                source,
                choice.Locale.Locale,
                token);
            token.ThrowIfCancellationRequested();
            if (downloaded.SourceId != source.SourceId
                || downloaded.Locale != choice.Locale.Locale)
            {
                throw new InvalidDataException(
                    "language-pack download did not match its selected source and locale");
            }
            return localization.InstallCatalogLanguagePack(
                downloaded.Payload,
                downloaded.Sha256,
                downloaded.Locale,
                downloaded.Version,
                token);
        }, source);
    }

    private async Task<string> RunLanguagePackOperationAsync(
        Func<CancellationToken, Task<DesktopInstalledLanguagePack?>> install,
        DesktopLanguagePackSource? source = null)
    {
        if (TopLevel.GetTopLevel(this) is not Window { IsVisible: true } owner) return "stale";
        void OnOwnerChanged(object? sender, AvaloniaPropertyChangedEventArgs change)
        {
            // Hide does not necessarily close or detach the window.
            if (change.Property == Window.IsVisibleProperty && !owner.IsVisible) LanguageInputChanged();
        }

        using var operation = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        if (!BeginLanguagePackOperation(operation)) return "disabled";
        DesktopInstalledLanguagePack? installed = null;
        long completedRevision;
        owner.PropertyChanged += OnOwnerChanged;
        try
        {
            if (!owner.IsVisible || TopLevel.GetTopLevel(this) != owner) return "stale";
            operation.Token.ThrowIfCancellationRequested();
            installed = await install(operation.Token);
            operation.Token.ThrowIfCancellationRequested();
            if (installed is null) return "cancelled";

            // Selecting the installed locale is part of this operation, not a new user draft.
            pendingPackInput = null;
            SelectLocale(installed.Manifest.Locale);
            completedRevision = LeseRevision;
            var message = source is null
                ? localization.Format(DesktopTextKey.LanguagePackInstallSucceeded, installed.Manifest.NativeName)
                : localization.Format(
                    DesktopTextKey.LanguagePackDownloadSucceeded,
                    installed.Manifest.NativeName,
                    source.DisplayName);
            SetStatus(message, failed: false);
            applied?.Invoke();
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is HttpRequestException or OperationCanceledException or TimeoutException)
        {
            if (operation.IsCancellationRequested) return "stale";
            ReportPackFailure(error);
            return installed is null ? "failed" : "unknown";
        }
        finally
        {
            owner.PropertyChanged -= OnOwnerChanged;
            EndLanguagePackOperation();
        }
        // EndLanguagePackOperation advances the revision once. Other changes supersede the receipt.
        if (operation.IsCancellationRequested || !owner.IsVisible || LeseBusy
            || LeseRevision != completedRevision + 1
            || LesePreference != installed.Manifest.Locale
            || (source is not null && !ReferenceEquals(languagePackSourceBox.SelectedItem, source)))
            return "stale";
        return LeseInstalled && removeLanguagePackButton.IsEnabled
            && localization.InstalledLanguagePackVersion(installed.Manifest.Locale) == installed.Manifest.Version
            ? "applied" : "unknown";
    }

    private void ReportPackFailure(Exception error)
    {
        if (lifetime.IsCancellationRequested) return;
        SetStatus(
            localization.Format(
                DesktopTextKey.LanguagePackOperationFailed,
                StartupFailure.Describe(error)),
            failed: true);
    }

    private DesktopInstalledLanguagePack InstallLanguagePack(ReadOnlySpan<byte> payload)
    {
        var installed = localization.InstallLanguagePack(payload);
        SelectLocale(installed.Manifest.Locale);
        SetStatus(
            localization.Format(
                DesktopTextKey.LanguagePackInstallSucceeded,
                installed.Manifest.NativeName),
            failed: false);
        applied?.Invoke();
        return installed;
    }

    private string RemoveSelectedLanguagePack()
    {
        if (lifetime.IsCancellationRequested || languagePackOperationInProgress || OpenMenu != null
            || languageBox.SelectedItem is not DesktopLanguageChoice choice
            || choice.Locale.BuiltIn
            || !localization.IsLanguagePackInstalled(choice.Locale.Locale))
        {
            return "disabled";
        }
        try
        {
            var revision = ++LeseRevision;
            localization.RemoveLanguagePack(choice.Locale.Locale);
            if (LeseRetired || LeseRevision != revision) return "stale";
            SetStatus(
                localization.Format(
                    DesktopTextKey.LanguagePackRemoveSucceeded,
                    choice.Locale.NativeName),
                failed: false);
            if (removeLanguagePackButton.IsFocused) FocusChoice();
            UpdateLanguagePackState(choice.Locale);
            applied?.Invoke();
            if (LeseRetired || LeseRevision != revision) return "stale";
            return !LeseInstalled && !removeLanguagePackButton.IsEnabled ? "applied" : "unknown";
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            ReportPackFailure(error);
            return "failed";
        }
    }

    private void SelectLocale(string locale)
    {
        languageBox.SelectedItem = review.Choices.Single(choice =>
            choice.Preference.Equals(locale, StringComparison.OrdinalIgnoreCase));
        UpdateCoverage();
    }

    private void UpdateLanguagePackState(DesktopLocaleDefinition locale)
    {
        if (locale.BuiltIn)
        {
            languagePackText.Text = localization.Text(DesktopTextKey.BuiltInLanguagePack);
            UpdateActionAvailability();
            return;
        }
        var version = localization.InstalledLanguagePackVersion(locale.Locale);
        languagePackText.Text = version is null
            ? localization.Text(DesktopTextKey.LanguagePackNotInstalled)
            : localization.Format(DesktopTextKey.LanguagePackInstalled, version);
        UpdateActionAvailability();
    }

    private bool BeginLanguagePackOperation(CancellationTokenSource operation)
    {
        if (lifetime.IsCancellationRequested || languagePackOperationInProgress || OpenMenu != null
            || !localization.SupportsLanguagePackInstallation)
        {
            return false;
        }
        languagePackOperationInProgress = true;
        pendingPackInput = operation;
        LeseRevision++;
        if (body.IsKeyboardFocusWithin && !body.IsFocused
            && TopLevel.GetTopLevel(body)?.FocusManager?.GetFocusedElement() is Control origin)
        {
            Control waiting = body.Focusable ? body : cancelButton;
            if (waiting.Focus(NavigationMethod.Tab)) packFocus = (origin, waiting);
        }
        UpdateActionAvailability();
        return true;
    }

    private void EndLanguagePackOperation()
    {
        pendingPackInput = null;
        languagePackOperationInProgress = false;
        LeseRevision++;
        var restore = packFocus;
        packFocus = null;
        if (lifetime.IsCancellationRequested) return;
        UpdateCoverage();
        // Restore only when the user has not navigated or scrolled while waiting.
        if (restore is { } pair && pair.Waiting.IsFocused && !pair.Origin.Focus(NavigationMethod.Tab))
            FocusChoice();
    }

    private void UpdateActionAvailability()
    {
        var selected = languageBox.SelectedItem as DesktopLanguageChoice;
        var selectedLocale = selected?.Locale;
        var installed = selectedLocale is not null
            && !selectedLocale.BuiltIn
            && localization.IsLanguagePackInstalled(selectedLocale.Locale);
        languageBox.IsEnabled = !languagePackOperationInProgress;
        languagePackSourceBox.IsEnabled = !languagePackOperationInProgress
            && languagePackSources.Count > 0;
        installLanguagePackButton.IsEnabled = !languagePackOperationInProgress
            && localization.SupportsLanguagePackInstallation;
        downloadLanguagePackButton.IsEnabled = !languagePackOperationInProgress
            && localization.SupportsLanguagePackInstallation
            && downloadLanguagePack is not null
            && languagePackSourceBox.SelectedItem is DesktopLanguagePackSource
            && selectedLocale is { BuiltIn: false };
        removeLanguagePackButton.IsEnabled = !languagePackOperationInProgress && installed;
        reviewText.Text = review.Describe(selected);
        AutomationProperties.SetName(reviewText, reviewText.Text);
        applyButton.IsEnabled = CanApply(selected);
    }

    private bool CanApply(DesktopLanguageChoice? choice) =>
        !lifetime.IsCancellationRequested && !languagePackOperationInProgress && review.IsPending(choice);

    private void ClearStatus()
    {
        feedback.Offset = default;
        // Clearing a live TextBlock can dispatch an empty announcement to AppKit
        // even after it is hidden. Only non-empty messages are live regions.
        AutomationProperties.SetLiveSetting(statusText, AutomationLiveSetting.Off);
        statusText.IsVisible = false;
        statusText.Text = "";
        ToolTip.SetTip(statusText, null);
        AutomationProperties.SetName(statusText, localization.Text(DesktopTextKey.LanguagePreference));
    }

    private void SetStatus(string value, bool failed)
    {
        if (string.IsNullOrWhiteSpace(value))
        {
            ClearStatus();
            return;
        }
        feedback.Offset = default;
        AutomationProperties.SetLiveSetting(statusText, AutomationLiveSetting.Polite);
        statusText.Text = value;
        ToolTip.SetTip(statusText, value);
        AutomationProperties.SetName(statusText, value);
        statusText.Foreground = failed ? LeserpentTheme.ErrorText : LeserpentTheme.Body;
        statusText.IsVisible = true;
    }

    private void CancelSelection()
    {
        if (!lifetime.IsCancellationRequested && OpenMenu == null) close();
    }

    private void ApplySelection()
    {
        if (lifetime.IsCancellationRequested || languagePackOperationInProgress
            || OpenMenu != null) return;
        if (languageBox.SelectedItem is not DesktopLanguageChoice choice)
        {
            SetStatus(localization.Text(DesktopTextKey.LanguageSelectionRequired), failed: true);
            return;
        }
        if (!CanApply(choice)) return;
        try
        {
            localization.SetPreference(choice.Preference);
            close();
            applied?.Invoke();
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            SetStatus(localization.Format(
                DesktopTextKey.LanguagePreferenceSaveFailed,
                StartupFailure.Describe(error)), failed: true);
        }
    }

    private void ConfigureControl(Control control, string automationId, string name)
    {
        AutomationProperties.SetAutomationId(control, automationId);
        AutomationProperties.SetName(control, name);
        if (control is Button or ComboBox) control.FocusAdorner = DesktopReadingVisuals.FocusRing;
        if (control is Button button) button.ContentTemplate = DesktopReadingVisuals.WrappingText;
        if (control is ComboBox picker)
        {
            picker.PropertyChanged += (_, change) =>
            {
                if (change.Property == ComboBox.IsDropDownOpenProperty) LanguageInputChanged();
            };
            picker.ItemTemplate = DesktopReadingVisuals.WrappingText;
            // Popup dismissal returns focus as Unspecified, even on Enter/Escape.
            // Draw the missing outline without moving focus or selecting an item.
            picker.GotFocus += (_, args) =>
            {
                if (args.Source == picker && args.NavigationMethod == NavigationMethod.Unspecified)
                    AdornerLayer.SetAdorner(picker, DesktopReadingVisuals.FocusRing.Build());
            };
            picker.LostFocus += (_, args) =>
            {
                if (args.Source == picker) AdornerLayer.SetAdorner(picker, null);
            };
        }
        auditedControls.Add(control);
    }
}
