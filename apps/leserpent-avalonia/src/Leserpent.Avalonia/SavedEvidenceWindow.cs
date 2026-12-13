using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Platform.Storage;

internal sealed class SavedEvidenceWindow : Window
{
    private readonly DesktopLocalization locale;
    private readonly CancellationTokenSource lifetime = new();
    private readonly TextBlock summary = Label("", LeserpentTheme.Primary, 17);
    private readonly TextBlock ruleFile = Label("", LeserpentTheme.Muted);
    private readonly TextBlock ruleResult = Label("", LeserpentTheme.Body);
    private string? rulePath;
    private readonly TextBox since = new() { MaxLength = 15 };
    private readonly StackPanel form = new() { Spacing = 12, Margin = new Thickness(20) };
    private readonly Side left = new("A");
    private readonly Side right = new("B");
    private bool busy;

    private sealed class Side(string name)
    {
        public string Name { get; } = name;
        public string? Path { get; set; }
        public TextBox Alias { get; } = new() { Text = $"{name}/runtime", MaxLength = 193 };
        public TextBlock File { get; } = Label("", LeserpentTheme.Muted);
        public StackPanel Result { get; } = new() { Spacing = 6 };
    }

    public SavedEvidenceWindow(DesktopLocalization localization)
    {
        locale = localization;
        Title = Text("open");
        FlowDirection = locale.FlowDirection;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        Width = 900;
        Height = 720;
        MinWidth = 420;
        MinHeight = 420;
        Background = LeserpentTheme.Canvas;
        form.Children.Add(Label(Title, LeserpentTheme.Primary, 22));
        form.Children.Add(Label(Text("intro"), LeserpentTheme.Body));
        var cards = new Grid
        {
            ColumnDefinitions = new ColumnDefinitions("*,*"),
            RowDefinitions = new RowDefinitions("Auto,Auto"),
        };
        var first = Card(left);
        var second = Card(right);
        cards.Children.Add(first);
        cards.Children.Add(second);
        void ArrangeCards(bool stacked)
        {
            Grid.SetColumnSpan(first, stacked ? 2 : 1);
            Grid.SetColumnSpan(second, stacked ? 2 : 1);
            Grid.SetColumn(second, stacked ? 0 : 1);
            Grid.SetRow(second, stacked ? 1 : 0);
        }
        ArrangeCards(false);
        cards.SizeChanged += (_, e) => ArrangeCards(e.NewSize.Width < 680);
        since.PlaceholderText = Text("since");
        Identify(since, "since", Text("since"));
        since.TextChanged += (_, _) => InvalidateComparison();
        var rule = new Button { Content = Text("rule"), Margin = new Thickness(0, 0, 8, 0) };
        var clearRule = new Button { Content = locale.Text(DesktopTextKey.Clear) };
        Identify(rule, "rule", Text("rule"));
        Identify(clearRule, "rule-clear", $"{Text("rule")}: {clearRule.Content}");
        rule.Click += async (_, _) => await PickAsync("rule", "lese", SelectRule);
        clearRule.Click += (_, _) => SelectRule(null);
        form.Children.Add(new WrapPanel { Children = { rule, clearRule } });
        form.Children.Add(ruleFile);
        ruleFile.IsVisible = false;
        ruleResult.IsVisible = false;
        var compare = new Button
        {
            Content = Text("open"),
            Background = LeserpentTheme.Accent,
            Foreground = Brushes.Black,
            FontWeight = FontWeight.SemiBold,
            Padding = new Thickness(16, 8),
        };
        Identify(compare, "submit", Text("open"));
        compare.Click += async (_, _) => await CompareAsync();
        var controls = new Grid { ColumnDefinitions = new ColumnDefinitions("*,Auto") };
        since.Margin = new Thickness(0, 0, 10, 0);
        Grid.SetColumn(compare, 1);
        controls.Children.Add(since);
        controls.Children.Add(compare);
        form.Children.Add(controls);
        form.Children.Add(summary);
        form.Children.Add(ruleResult);
        form.Children.Add(cards);
        Content = new ScrollViewer { Content = form };
        Closed += (_, _) => lifetime.Cancel();
    }

    private string Text(string key) => DesktopHubCatalogs.Resolve(locale, $"evidence.{key}");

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
        var name = $"{side.Name}   /   {Text("alias")}";
        Identify(side.Alias, $"alias-{side.Name}", name);
        side.Alias.TextChanged += (_, _) => InvalidateComparison();
        var pick = new Button { Content = Text("file"), Margin = new Thickness(0, 0, 8, 0) };
        var clear = new Button { Content = locale.Text(DesktopTextKey.Clear) };
        Identify(pick, $"pick-{side.Name}", $"{side.Name}: {pick.Content}");
        Identify(clear, $"clear-{side.Name}", $"{side.Name}: {clear.Content}");
        pick.Click += async (_, _) => await PickAsync("file", "json", path => SelectFile(side, path));
        clear.Click += (_, _) => SelectFile(side, null);
        side.File.Text = Text("missing");
        return new Border
        {
            Background = LeserpentTheme.Panel, BorderBrush = LeserpentTheme.PanelBorder,
            BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(12),
            Padding = new Thickness(16), Margin = new Thickness(4),
            Child = new StackPanel
            {
                Spacing = 10,
                Children =
                {
                    Label(name, LeserpentTheme.Primary, 17), side.Alias,
                    new WrapPanel { Children = { pick, clear } },
                    side.File, side.Result,
                },
            },
        };
    }

    private void InvalidateComparison()
    {
        summary.Text = "";
        ruleResult.Text = "";
        ruleResult.IsVisible = false;
        left.Result.Children.Clear();
        right.Result.Children.Clear();
    }

    private void SelectFile(Side side, string? path)
    {
        InvalidateComparison();
        side.Path = path;
        side.File.Text = path is null ? Text("missing") : Path.GetFileName(path);
    }

    private void SelectRule(string? path)
    {
        InvalidateComparison();
        rulePath = path;
        ruleFile.Text = Path.GetFileName(path);
        ruleFile.IsVisible = path != null;
    }

    private async Task PickAsync(string title, string extension, Action<string> select)
    {
        if (busy || lifetime.IsCancellationRequested) return;
        busy = true;
        try
        {
            var files = await StorageProvider.OpenFilePickerAsync(new FilePickerOpenOptions
            {
                Title = Text(title),
                AllowMultiple = false,
                FileTypeFilter = [new FilePickerFileType(extension) { Patterns = [$"*.{extension}"] }],
            });
            if (files.Count != 0 && !lifetime.IsCancellationRequested)
                select(files[0].TryGetLocalPath() ?? throw new InvalidDataException("Local files only"));
        }
        catch (Exception)
        {
            if (lifetime.IsCancellationRequested) return;
            InvalidateComparison();
            summary.Text = Text("error");
        }
        finally
        {
            busy = false;
        }
    }

    private async Task CompareAsync()
    {
        if (busy || lifetime.IsCancellationRequested) return;
        busy = true;
        form.IsEnabled = false;
        InvalidateComparison();
        summary.Text = Text("busy");
        try
        {
            string[] args = [left.Alias.Text?.Trim() ?? "", left.Path ?? "-",
                right.Alias.Text?.Trim() ?? "", right.Path ?? "-"];
            if (since.Text?.Trim() is { Length: > 0 } cutoff)
                args = [.. args, "--since-ms", cutoff];
            if (rulePath != null) args = [.. args, "--lese-check", rulePath];
            var result = await SavedEvidenceClient.CompareAsync(args, lifetime.Token);
            if (lifetime.IsCancellationRequested) return;
            summary.Text = Text(result.Assessment);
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
        }
        catch (Exception)
        {
            if (lifetime.IsCancellationRequested) return;
            InvalidateComparison();
            summary.Text = Text("error");
        }
        finally
        {
            if (!lifetime.IsCancellationRequested) form.IsEnabled = true;
            busy = false;
        }
    }

    internal async Task ProbeAsync(string first, string second, string? rule = null)
    {
        SelectFile(left, first);
        SelectFile(right, second);
        SelectRule(rule);
        await CompareAsync();
        if (summary.Text != Text("overlapping_facts")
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
        SelectFile(right, null);
        if (summary.Text != "" || ruleResult.IsVisible || left.Result.Children.Count != 0 || right.Result.Children.Count != 0)
            throw new InvalidDataException("Saved comparison retained an old selection");
        await CompareAsync();
        if (summary.Text != Text("gaps") || left.Result.Children.Count < 2
            || (rule != null && ruleResult.Text != Text("rule_rejected"))
            || right.Result.Children.Count != 1)
            throw new InvalidDataException("Missing source obscured peer evidence");
        if (rule is null) return;
        SelectRule(null);
        await CompareAsync();
        if (ruleResult.IsVisible || ruleFile.IsVisible || summary.Text != Text("gaps"))
            throw new InvalidDataException("Removing a rule left a stale check");
    }

    private void ShowSide(Side side, SavedSource source)
    {
        var rows = side.Result.Children;
        rows.Add(Label(Text(source.Status), LeserpentTheme.Primary, 16));
        if (source.Capture is not { } c) return;
        if (c.BeforeCutoff == true)
            rows.Add(Label(Text("stale"), LeserpentTheme.Accent));
        rows.Add(Label($"run_id   {c.RunId}\nUDP   {c.UdpPort}     {Text("scope")}   {c.ScopeSha256[..12]}",
            LeserpentTheme.Body));
        static string Utc(long ms) => DateTimeOffset.FromUnixTimeMilliseconds(ms)
            .ToString("yyyy-MM-dd HH:mm:ss.fff", CultureInfo.InvariantCulture);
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
