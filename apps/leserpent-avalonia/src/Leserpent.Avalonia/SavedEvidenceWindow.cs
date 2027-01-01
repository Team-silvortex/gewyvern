using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;

internal sealed partial class SavedEvidenceWindow : Window
{
    private readonly DesktopLocalization locale;
    private readonly CancellationTokenSource lifetime = new();
    private readonly TextBlock summary = Label("", LeserpentTheme.Primary, 17);
    private readonly TextBlock ruleFile = Label("", LeserpentTheme.Muted);
    private readonly TextBlock ruleResult = Label("", LeserpentTheme.Body);
    private string? rulePath;
    // Allow overlong numbers to be rejected, not silently truncated to a valid value.
    private readonly TextBox since = new() { MaxLength = 64 };
    private readonly CheckBox live = new();
    private readonly CheckBox verifyRecords = new();
    private readonly StackPanel form = new() { Spacing = 10, Margin = new Thickness(18, 14, 18, 18) };
    private readonly Side left = new("A");
    private readonly Side right = new("B");
    private enum PickerState { Idle, Waiting, Applying, Superseded }
    private PickerState picker;
    private bool busy => picker != PickerState.Idle || pendingComparison != null || pendingProtocol != null;

    private sealed class Side(string name)
    {
        // A choice is an occurrence, not a path. A -> B -> A retires two selections.
        public object Selection { get; private set; } = new();
        public void Replace() => Selection = new();
        public string Name { get; } = name;
        public StackPanel Offline { get; } = new() { Spacing = 8 };
        public StackPanel Online { get; } = new() { Spacing = 8 };
        public ComboBox Daemons { get; } = SelectorBox();
        public ComboBox Choices { get; } = SelectorBox();
        private static ComboBox SelectorBox() => new()
        {
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
        };
        public string? Path { get; set; }
        public TextBox Alias { get; } = new() { Text = $"{name}/runtime", MaxLength = 257 };
        public TextBlock File { get; } = Label("", LeserpentTheme.Muted);
        public string? RecordPath { get; set; }
        public StackPanel RecordFields { get; } = new() { Spacing = 8, IsVisible = false };
        public TextBox Revision { get; } = new() { MaxLength = 64 };
        public TextBlock RevisionHint { get; } = Label("", LeserpentTheme.ErrorText);
        public Button PickFile { get; } = new();
        public Button ClearFile { get; } = new();
        public Button PickRecord { get; } = new();
        public Button ClearRecord { get; } = new();
        public TextBlock RecordFile { get; } = Label("", LeserpentTheme.Muted);
        public StackPanel Result { get; } = new() { Spacing = 6 };

        public string Selector(bool bound) =>
            (Alias.Text?.Trim() ?? "") + (bound ? $"@{Revision.Text?.Trim()}" : "");

        public bool HasRevision => Revision.Text?.Trim() is { Length: > 0 } value
            && value[0] != '0' && ulong.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out _);
    }

    public SavedEvidenceWindow(DesktopLocalization localization, IReadOnlyList<HubCaptureGroup> choices,
        TimelineReviewStore? reviews = null)
    {
        locale = localization;
        BindLabels(() =>
        {
            Title = Text("open");
            FlowDirection = locale.FlowDirection;
        });
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Width = 900;
        Height = 720;
        FontFamily = DesktopReadingVisuals.Font;
        MinWidth = 420;
        MinHeight = 420;
        Background = LeserpentTheme.Canvas;
        form.Children.Add(liveTitle = LocalLabel(() => Text("open"), LeserpentTheme.Primary, 22));
        var intro = Label("", LeserpentTheme.Body);
        live.Content = LocalLabel(() => Text("live"), LeserpentTheme.Body);
        live.IsEnabled = live.IsVisible = choices.Count > 0;
        live.IsChecked = choices.Count >= 2 || choices.Count == 1
            && choices[0].Runtimes.Count(item => item.Revision > 0) >= 2;
        form.Children.Add(live);
        form.Children.Add(intro);
        var note = LocalLabel(() => Text("record_note"), LeserpentTheme.Muted);
        note.IsVisible = false;
        verifyRecords.Content = LocalLabel(() => Text("records"), LeserpentTheme.Body);
        void RefreshIntro() => intro.Text = Text(live.IsChecked == true ? "live_note" : "offline_note");
        BindLabels(() =>
        {
            Identify(live, "live", Text("live"));
            Identify(verifyRecords, "verify-records", Text("records"));
            RefreshIntro();
        });
        void UpdateMode()
        {
            left.Replace();
            right.Replace();
            var online = live.IsChecked == true;
            if (online && ProtocolActive) protocolMode.SelectedIndex = 0;
            left.Online.IsVisible = right.Online.IsVisible = online;
            left.Offline.IsVisible = right.Offline.IsVisible = verifyRecords.IsVisible = !online;
            RefreshIntro();
            note.IsVisible = left.RecordFields.IsVisible = right.RecordFields.IsVisible =
                !online && verifyRecords.IsChecked == true;
            InvalidateComparison();
        }
        live.IsCheckedChanged += (_, _) =>
        {
            DetachReview();
            UpdateMode();
            ClearPrevious();
        };
        verifyRecords.IsCheckedChanged += (_, _) => UpdateMode();
        form.Children.Add(verifyRecords);
        form.Children.Add(note);
        form.Children.Add(Pair(Card(left), Card(right)));
        left.Daemons.ItemsSource = right.Daemons.ItemsSource = choices;
        if (choices.Count > 0)
        {
            left.Daemons.SelectedIndex = 0;
            right.Daemons.SelectedIndex = choices.Count >= 2 ? 1 : 0;
            if (choices.Count == 1 && right.Choices.ItemCount >= 2)
                right.Choices.SelectedIndex = 1;
        }
        AddFilters();
        UpdateMode();
        AddComparisonActions();
        summary.IsVisible = false;
        summary.PropertyChanged += (_, e) =>
        {
            if (e.Property == TextBlock.TextProperty) summary.IsVisible = !string.IsNullOrEmpty(summary.Text);
        };
        form.Children.Add(summary);
        form.Children.Add(ruleResult);
        form.Children.Add(timeline);
        AddContinuation();
        if (reviews != null) AddRestart(reviews);
        form.Children.Add(HarnessPanel());
        results.Child = Pair(ResultCard(left), ResultCard(right));
        form.Children.Add(results);
        Content = WithTakeoverBar();
        ObserveLeseReview();
        locale.Changed += ReviewLanguageChanged;
        Closed += (_, _) =>
        {
            locale.Changed -= ReviewLanguageChanged;
            InvalidateProtocol();
            lifetime.Cancel();
            InvalidateComparison(inputChanged: false);
            ClearPrevious();
        };
    }

    private string Text(string key) => DesktopHubCatalogs.Resolve(locale, $"evidence.{key}");

    private string summaryKey = "";

    private void SetSummary(string key)
    {
        summaryKey = key;
        var value = StatusText(key);
        // AppKit must not receive an empty live announcement, even when the label is hidden.
        AutomationProperties.SetLiveSetting(summary,
            string.IsNullOrEmpty(value) ? AutomationLiveSetting.Off : AutomationLiveSetting.Polite);
        summary.Text = value;
    }

    private static TextBlock Label(string text, IBrush color, int size = 14) => new()
    {
        Text = text, Foreground = color, FontSize = size, TextWrapping = TextWrapping.Wrap,
    };

    private static void Identify(Control control, string id, string name)
    {
        AutomationProperties.SetAutomationId(control, $"evidence-{id}");
        AutomationProperties.SetName(control, name);
    }

    private Border Card(Side side)
    {
        WatchInput(side.Alias, side);
        var pick = side.PickFile;
        var clear = side.ClearFile;
        pick.Click += async (_, e) =>
            await PickConditionAsync(e, side.Name, "file", "json", path => SelectFile(side, path));
        clear.Click += (_, _) => SelectFile(side, null);
        WatchInput(side.Revision, side);
        var record = side.PickRecord;
        pickers.AddRange([pick, record]);
        var remove = side.ClearRecord;
        BindLabels(() =>
        {
            Caption(pick, $"pick-{side.Name}", Text("file"), side.Name);
            Caption(clear, $"clear-{side.Name}", locale.Text(DesktopTextKey.Clear), $"{side.Name}: {Text("file")}");
            Caption(record, $"record-{side.Name}", Text("record"), side.Name);
            Caption(remove, $"remove-record-{side.Name}", locale.Text(DesktopTextKey.Clear), $"{side.Name}: {Text("record")}");
            if (side.Path == null) side.File.Text = Text("unselected");
            if (side.RecordPath == null) side.RecordFile.Text = Text("unselected");
            Identify(side.Alias, $"alias-{side.Name}", $"{side.Name} / {Text("alias")}");
            Identify(side.Revision, $"revision-{side.Name}", $"{side.Name}: {Text("revision")}");
        });
        record.Click += async (_, e) =>
            await PickConditionAsync(e, $"record-{side.Name}", "record", "json", path => SelectRecord(side, path));
        remove.Click += (_, _) => SelectRecord(side, null);
        side.RecordFields.Children.Add(FieldLabel(side.Revision, () => Text("revision")));
        side.RecordFields.Children.Add(side.Revision);
        side.RecordFields.Children.Add(side.RevisionHint);
        side.RecordFields.Children.Add(Actions(record, remove));
        side.RecordFields.Children.Add(side.RecordFile);
        var label = FieldLabel(side.Alias, () => $"{side.Name} / {Text("alias")}", 16);
        label.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(side.Alias, 1);
        side.Offline.Children.Add(new Grid
        {
            ColumnDefinitions = new ColumnDefinitions("*,*"), ColumnSpacing = 8,
            Children = { label, side.Alias },
        });
        side.Offline.Children.Add(Actions(pick, clear));
        side.Offline.Children.Add(side.File);
        side.Offline.Children.Add(side.RecordFields);
        string LiveLabel() => $"{side.Name}   /   {Text("instance")}";
        Identify(side.Daemons, $"daemon-{side.Name}", $"{side.Name} / daemon");
        BindLabels(() => Identify(side.Choices, $"instance-{side.Name}", LiveLabel()));
        side.Online.Children.Add(LocalLabel(LiveLabel, LeserpentTheme.Primary, 17));
        side.Online.Children.Add(side.Daemons);
        side.Online.Children.Add(side.Choices);
        var selected = Label("", LeserpentTheme.Muted);
        void UpdateChoice()
        {
            side.Replace();
            selected.Text = side.Choices.SelectedItem is HubCaptureChoice choice
                ? $"{choice.Group.Label} / {choice}" : "";
            InvalidateComparison();
        }
        side.Daemons.SelectionChanged += (_, _) =>
        {
            side.Choices.SelectedIndex = -1;
            side.Choices.ItemsSource = (side.Daemons.SelectedItem as HubCaptureGroup)?.Choices();
            if (side.Choices.ItemCount > 0) side.Choices.SelectedIndex = 0;
            UpdateChoice();
        };
        side.Choices.SelectionChanged += (_, _) => UpdateChoice();
        UpdateChoice();
        side.Online.Children.Add(selected);
        return PanelFor(new StackPanel { Children = { side.Online, side.Offline } });
    }

    private void WatchInput(TextBox input, Side? side = null)
    {
        // TextChanged is posted. Retire the old read synchronously, before a new one can start.
        input.PropertyChanged += (_, e) =>
        {
            if (e.Property != TextBox.TextProperty) return;
            side?.Replace();
            InvalidateComparison();
        };
    }

    private void InvalidateComparison(bool inputChanged = true)
    {
        if (inputChanged) RetireLeseRead();
        if (inputChanged && picker == PickerState.Waiting) picker = PickerState.Superseded;
        RetireComparison(inputChanged);
        BindHarness(null);
        SetSummary("");
        timeline.Children.Clear();
        timeline.IsVisible = false;
        ruleResult.Text = "";
        ruleResult.IsVisible = false;
        left.Result.Children.Clear();
        right.Result.Children.Clear();
        results.IsVisible = false;
        RefreshInputs();
        if (inputChanged) UpdateDraft();
        LeseChanged();
    }

    private void SelectFile(Side side, string? path)
    {
        side.Replace();
        side.Path = path;
        InvalidateComparison();
        side.File.Text = path is null ? Text("unselected") : Path.GetFileName(path);
    }

    private void SelectRule(string? path)
    {
        rulePath = path;
        InvalidateComparison();
        ruleFile.Text = Path.GetFileName(path);
        ruleFile.IsVisible = path != null;
    }

    private void SelectRecord(Side side, string? path)
    {
        side.Replace();
        side.RecordPath = path;
        InvalidateComparison();
        side.RecordFile.Text = path is null ? Text("unselected") : Path.GetFileName(path);
    }

    private Task<string> PickAsync(string title, string extension, Action<string> select) =>
        PickAsync(async () =>
        {
            var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
            {
                Title = Text(title),
                AllowMultiple = false,
                FileTypeFilter = [new FilePickerFileType(extension) { Patterns = [$"*.{extension}"] }],
            });
            if (files.Count == 0) return null;
            return files[0].TryGetLocalPath() ?? throw new InvalidDataException("Local files only");
        }, select);

    private async Task<string> PickAsync(Func<Task<string?>> choose, Action<string> select)
    {
        if (!CanPick) return "disabled";
        picker = PickerState.Waiting;
        bool Current() => picker != PickerState.Superseded && !lifetime.IsCancellationRequested;
        try
        {
            RefreshPlanner();
            LeseChanged();
            var path = await choose();
            if (!Current()) return "superseded";
            if (string.IsNullOrEmpty(path)) return "cancelled";
            // Selecting the file invalidates the comparison, not the pick that produced it.
            picker = PickerState.Applying;
            select(path);
            return "applied";
        }
        catch (OperationCanceledException) when (picker != PickerState.Applying)
        {
            return Current() ? "cancelled" : "superseded";
        }
        catch (Exception)
        {
            if (!Current()) return "superseded";
            if (ProtocolActive)
            {
                InvalidateProtocol();
                ShowProtocolStatus("failed");
                return "failed";
            }
            InvalidateComparison(inputChanged: false);
            SetSummary("error");
            return "failed";
        }
        finally
        {
            picker = PickerState.Idle;
            RefreshPlanner();
            LeseChanged();
        }
    }

    private async Task<SavedComparison?> CompareAsync(
        Func<string[], CancellationToken, Task<SavedComparison>>? readSaved = null,
        bool handingBack = false, object? reveal = null)
    {
        if (!CanCompare || (reviewOwner == ReviewOwner.Returning) != handingBack) return null;
        deferredRead = null;
        InvalidateComparison(inputChanged: false);
        revealRequest = reveal;
        var followUp = priorChecks != null || handingBack;
        previous.IsExpanded = false;
        using var read = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingComparison = read;
        RefreshPlanner();
        SetSummary("busy");
        try
        {
            SavedComparison result;
            if (InputError() is { } issue)
            {
                SetSummary(issue.Key);
                return null;
            }
            var cutoff = ReadCutoff()?.ToString(CultureInfo.InvariantCulture);
            if (live.IsChecked == true)
            {
                if (left.Choices.SelectedItem is not HubCaptureChoice a
                    || right.Choices.SelectedItem is not HubCaptureChoice b
                    || !ReferenceEquals(a.Group, left.Daemons.SelectedItem)
                    || !ReferenceEquals(b.Group, right.Daemons.SelectedItem))
                {
                    SetSummary("no_live");
                    return null;
                }
                result = await SavedEvidenceClient.CompareLiveAsync(
                    a, b, cutoff, rulePath, read.Token);
            }
            else
            {
                var bound = verifyRecords.IsChecked == true;
                string[] args = [left.Selector(bound), left.Path ?? "-",
                    right.Selector(bound), right.Path ?? "-"];
                if (cutoff != null)
                    args = [.. args, "--since-ms", cutoff];
                if (bound)
                    args = [.. args, "--bindings", left.RecordPath ?? "-", right.RecordPath ?? "-"];
                if (rulePath != null) args = [.. args, "--lese-check", rulePath];
                result = await (readSaved ?? SavedEvidenceClient.CompareAsync)(args, read.Token);
            }
            // Process a queued takeover or edit before the result can be displayed or saved.
            await Avalonia.Threading.Dispatcher.Yield(Avalonia.Threading.DispatcherPriority.Background);
            if (read.IsCancellationRequested) return null;
            SetSummary(result.Assessment);
            RenderComparison(result);
            var next = new TimelineChecks(result, left.Selection, right.Selection, priorChecks, followUp);
            renderedComparison = result;
            BindHarness(result.Timeline, next);
            currentAnswer = SavedMode ? DesktopLeseAnswer.From(result) : null;
            SaveConfirmedProgress();
            return result;
        }
        catch (Exception error)
        {
            if (read.IsCancellationRequested) return null;
            InvalidateComparison(inputChanged: false);
            SetSummary(error is TimeoutException ? "timed_out" : "error");
            return null;
        }
        finally
        {
            pendingComparison = null;
            RefreshPlanner();
        }
    }

    internal async Task ProbeLiveAsync(string rule, string primary, Action invalidate)
    {
        var groups = left.Daemons.Items.OfType<HubCaptureGroup>().ToArray();
        if (live.IsChecked != true || left.Offline.IsVisible || !left.Online.IsVisible
            || verifyRecords.IsVisible || groups.Length != 2
            || groups.SelectMany(c => c.Runtimes).Any(c => c.Id == "cached"))
            throw new InvalidDataException("Hub selection was not scoped to live runtime identities");
        var first = groups.Single(c => c.DaemonId == primary);
        left.Daemons.SelectedItem = right.Daemons.SelectedItem = first;
        left.Choices.SelectedItem = left.Choices.Items.OfType<HubCaptureChoice>().Single(c => c.RuntimeId == "a");
        right.Choices.SelectedItem = right.Choices.Items.OfType<HubCaptureChoice>().Single(c => c.RuntimeId == "b");
        Width = MinWidth;
        Height = MinHeight;
        SelectRule(rule);
        await CompareAsync();
        await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
            () => { }, Avalonia.Threading.DispatcherPriority.Background);
        if (summary.Text != Text("overlapping_facts") || ruleResult.Text != Text("rule_passed")
            || left.Result.Children.OfType<TextBlock>().FirstOrDefault()?.Text?.Contains("/ a@") != true
            || right.Result.Children.OfType<TextBlock>().FirstOrDefault()?.Text?.Contains("/ b@") != true
            || left.Choices.Bounds.Width <= 0 || left.Choices.Bounds.Width > form.Bounds.Width
            || left.Result.Bounds.Width < form.Bounds.Width / 2)
            throw new InvalidDataException($"Live comparison did not match the selected sources: {summary.Text}");
        CheckTrackLayout();
        since.Text = "1900000000000";
        await CompareAsync();
        if (summary.Text != Text("gaps") || !left.Result.Children.OfType<TextBlock>().Any(x => x.Text == Text("stale")))
            throw new InvalidDataException("Live cutoff was ignored");
        since.Text = "";
        right.Choices.SelectedItem = right.Choices.Items.OfType<HubCaptureChoice>().Single(c => c.RuntimeId == "change");
        if (summary.Text != "" || timeline.IsVisible || timeline.Children.Count != 0 || ruleResult.IsVisible || left.Result.Children.Count != 0)
            throw new InvalidDataException("Changed selection retained old evidence");
        await CompareAsync();
        if (summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || right.Result.Children.OfType<TextBlock>().Single().Text != Text("generation_mismatch")
            || ruleResult.Text != Text("rule_rejected"))
            throw new InvalidDataException("Crossed publication did not preserve its peer");
        right.Daemons.SelectedItem = groups.Single(c => c.DaemonId != primary);
        if (summary.Text != "" || ruleResult.IsVisible || right.Choices.ItemCount != 2
            || right.Choices.Items.OfType<HubCaptureChoice>().Any(c => c.Group.DaemonId == primary))
            throw new InvalidDataException("Changing daemons retained the old runtime list");
        right.Choices.SelectedItem = right.Choices.Items.OfType<HubCaptureChoice>().Single(c => c.RuntimeId == "a");
        await CompareAsync();
        if (summary.Text != Text("overlapping_facts") || ruleResult.Text != Text("rule_passed"))
            throw new InvalidDataException("Same-named peer instances were conflated");
        right.Choices.SelectedItem = right.Choices.Items.OfType<HubCaptureChoice>().Single(c => c.RuntimeId == "disconnect");
        await CompareAsync();
        if (summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || right.Result.Children.OfType<TextBlock>().Single().Text != Text("unavailable")
            || ruleResult.Text != Text("rule_rejected"))
            throw new InvalidDataException("Disconnected peer replaced the available observation");
        invalidate();
        await CompareAsync();
        if (summary.Text != Text("gaps")
            || left.Result.Children.OfType<TextBlock>().Single().Text != Text("session_changed"))
            throw new InvalidDataException("Changed registration retained the live comparison");
        if (!previous.IsVisible) throw new InvalidDataException("Missing previous comparison");
        live.IsChecked = false;
        CheckPreviousCleared();
        if (left.Online.IsVisible || !left.Offline.IsVisible || summary.Text != ""
            || left.Result.Children.Count != 0 || ruleResult.IsVisible)
            throw new InvalidDataException("Offline mode retained daemon evidence");
    }

    internal Task<SavedComparison?> OpenSavedAsync(string first, string second, string? rule = null)
    {
        live.IsChecked = false;
        SelectFile(left, first == "-" ? null : first);
        SelectFile(right, second == "-" ? null : second);
        SelectRule(rule);
        return CompareFromFormAsync(false);
    }

    internal async Task ProbeAsync(string first, string second, string? rule = null)
    {
        var comparison = await OpenSavedAsync(first, second, rule);
        if (comparison == null || summary.Text != Text("overlapping_facts") || !timeline.IsVisible
            || (rule != null && ruleResult.Text != Text("rule_passed"))
            || left.Result.Children.Count == 0 || right.Result.Children.Count == 0)
            throw new InvalidDataException("Saved sources were not rendered");
        Width = MinWidth;
        Height = MinHeight;
        await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
            () => { }, Avalonia.Threading.DispatcherPriority.Background);
        if (form.Bounds.Width <= 0 || form.Bounds.Width > MinWidth
            || left.Result.Bounds.Width <= 0 || left.Result.Bounds.Width > form.Bounds.Width
            || left.Result.Bounds.Width < form.Bounds.Width / 2)
            throw new InvalidDataException("Saved comparison did not stack in a narrow window");
        CheckTimeline(comparison.Timeline);
        CheckTrackLayout();
        if (rule != null)
        {
            await ProbeHandoffAsync(comparison, second);
            await ProbeInputFeedbackAsync();
            await ProbeReviewOwnershipAsync(comparison);
            if ((await CompareAsync())?.Timeline != comparison.Timeline)
                throw new InvalidDataException("The repeat did not display the same comparison");
            CheckNoReview();
            await ProbePlannerAsync("timeline.recorded");
        }
        SelectFile(right, null);
        if (harness.IsVisible || reviewResult.IsVisible || reviewTask != null || displayed != null)
            throw new InvalidDataException("Changing the source retained a timeline visit");
        if (summary.Text != "" || timeline.IsVisible || timeline.Children.Count != 0 || ruleResult.IsVisible || left.Result.Children.Count != 0 || right.Result.Children.Count != 0)
            throw new InvalidDataException("Saved comparison retained an old selection");
        var gap = await CompareAsync();
        if (gap == null || summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || (rule != null && ruleResult.Text != Text("rule_rejected"))
            || right.Result.Children.Count != 1)
            throw new InvalidDataException("Missing source obscured peer evidence");
        CheckTimeline(gap.Timeline);
        if (rule is null) return;
        await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
            () => { }, Avalonia.Threading.DispatcherPriority.Background);
        await ProbeHarnessAsync();
        await ProbePlannerAsync("timeline.gap_b");
        SelectRule(null);
        await CompareAsync();
        if (ruleResult.IsVisible || ruleFile.IsVisible || summary.Text != Text("gaps"))
            throw new InvalidDataException("Removing a rule left a stale check");
    }

    internal async Task ProbeRecordsAsync(string export, string first, string second, string? rule)
    {
        // ProbeAsync left the narrow window open with the right export cleared.
        SelectFile(right, export);
        SelectRule(rule);
        left.Alias.Text = "east/dns";
        right.Alias.Text = "west/dns";
        verifyRecords.IsChecked = true;
        await CompareAsync();
        if (summary.Text != Text("revision_required") || !left.RecordFields.IsVisible)
            throw new InvalidDataException("Missing revisions silently disabled record checking");
        left.Revision.Text = "7";
        right.Revision.Text = "11";
        SelectRecord(left, first);
        SelectRecord(right, second);
        await CompareAsync();
        await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
            () => { }, Avalonia.Threading.DispatcherPriority.Background);
        if (summary.Text != Text("overlapping_facts") || !timeline.IsVisible
            || left.Result.Children.OfType<TextBlock>().First().Text?.Contains(Text("consistent")) != true
            || right.RecordFields.Bounds.Width <= 0 || right.RecordFields.Bounds.Width > form.Bounds.Width
            || (rule != null && ruleResult.Text != Text("rule_passed")))
            throw new InvalidDataException("Bound sources did not render in the narrow window");
        if (rule != null)
        {
            await ProbeBoundRestartAsync();
            await ProbeContinuationAsync(export, rule);
            await ProbePlannerTakeoverAsync();
            await ProbeReviewNavigationAsync();
            await ProbeHandBackAsync();
        }
        right.Revision.Text = "12";
        await CompareAsync();
        if (summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || right.Result.Children.OfType<TextBlock>().Single().Text != Text("revision_mismatch")
            || (rule != null && ruleResult.Text != Text("rule_rejected")))
            throw new InvalidDataException("A revision mismatch lost its explanation or peer");
        SelectRecord(right, null);
        if (summary.Text != "" || left.Result.Children.Count != 0 || ruleResult.IsVisible)
            throw new InvalidDataException("Clearing a record left a stale comparison");
        await ProbeMissingRecordAsync();
        verifyRecords.IsChecked = false;
        if (summary.Text != "" || left.RecordFields.IsVisible || left.Result.Children.Count != 0)
            throw new InvalidDataException("Unbound mode retained a bound comparison");
    }

    private void RenderComparison(SavedComparison result)
    {
        timeline.Children.Clear();
        left.Result.Children.Clear();
        right.Result.Children.Clear();
        ShowTimeline(result);
        if (result.LeseCheck is { } check)
        {
            ruleResult.Text = check.Status switch
            {
                "passed" => Text("rule_passed"),
                "rejected" => Text("rule_rejected"),
                "unavailable" => Text("rule_unavailable"),
                "unreadable" => Text("rule_unreadable"),
                "read_failed" => Text("rule_no_data"),
                "compile_error" when check.Line != null && check.Column != null =>
                    $"{Text("rule_error")} ({check.Line}:{check.Column})",
                _ => $"{Text("rule_error")} ({check.Status})",
            };
            ruleResult.IsVisible = true;
        }
        ShowSide(left, result.Left);
        ShowSide(right, result.Right);
        results.IsVisible = true;
        CheckTimeline(result.Timeline);
    }

    private static string? SourceProblemKey(SavedSource source)
    {
        if (source.Session is { } session and not "observed")
            return session switch
            {
                "busy" => "live_busy",
                "unavailable" or "denied" or "unsupported" or "not_registered"
                    or "timed_out" or "session_changed" or "revision_mismatch" or "run_mismatch"
                    or "generation_mismatch" or "export_mismatch" => session,
                _ => "invalid",
            };
        return source.Binding is { Generation: null } binding
            && (binding.Status != "export_required" || source.Status == "invalid")
            ? binding.Status : null;
    }

    private static string Utc(long ms) => DateTimeOffset.FromUnixTimeMilliseconds(ms)
        .ToString("yyyy-MM-dd HH:mm:ss.fff", CultureInfo.InvariantCulture);

    private void ShowSide(Side side, SavedSource source)
    {
        var rows = side.Result.Children;
        if (source.Session == "observed")
            rows.Add(Label($"{source.Authority} / {source.Runtime}@{source.Binding?.ExpectedRevision}",
                LeserpentTheme.Muted));
        if (SourceProblemKey(source) is { } problem)
        {
            rows.Add(Label(Text(problem), LeserpentTheme.Accent, 16));
            return;
        }
        if (source.Binding?.Generation is { } generation)
            rows.Add(Label($"{Text("consistent")}\n{Text("generation")}   {generation}", LeserpentTheme.Body));
        rows.Add(Label(Text(source.Status), LeserpentTheme.Primary, 16));
        if (source.Capture is not { } c) return;
        if (c.BeforeCutoff == true)
            rows.Add(Label(Text("stale"), LeserpentTheme.Accent));
        rows.Add(Label($"run_id   {c.RunId}\nUDP   {c.UdpPort}     {Text("scope")}   {c.ScopeSha256[..12]}",
            LeserpentTheme.Body));
        if (c.Facts is { FirstMs: { } start, LastMs: { } end } facts)
        {
            rows.Add(Label($"{Text("span")}   ·   {facts.Count}", LeserpentTheme.Muted));
            rows.Add(Label($"{Utc(start)}\n{Utc(end)}", LeserpentTheme.Body));
        }
        else rows.Add(Label(Text("unknown_span"), LeserpentTheme.Muted));
        rows.Add(Label(Text("counts"), LeserpentTheme.Muted));
        rows.Add(Label($"matched   {c.Kernel.Matched}     received   {c.Received}\nretained   {c.Retained}\n" +
            $"ring_dropped   {c.Kernel.RingDropped}\nuserspace_dropped   {c.UserspaceDropped}\n" +
            $"decode_rejected   {c.DecodeRejected}\nunsupported   {c.Kernel.Unsupported}\n" +
            $"malformed   {c.Kernel.Malformed}     no_cookie   {c.Kernel.NoCookie}\n" +
            $"final_accounted   {c.FinalAccounted}     incomplete   {c.Incomplete}", LeserpentTheme.Body));
    }
}
