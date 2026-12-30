using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;
using Avalonia.VisualTree;

// Only these fields cross the process boundary. No daemon name, endpoint,
// runtime identifiers, filter text, or credentials are serialized.
internal sealed record HubRuleInput(
    int SchemaVersion, string Phase, ulong? SnapshotRevision, int? RuntimeCount,
    int VisibleRuntimeCount, bool RefreshEnabled, string Source = "");

internal sealed record HubRuleResult(
    string Status, int? Effects = null, int? Observations = null, int? FuelRemaining = null);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(HubRuleInput))]
[JsonSerializable(typeof(HubRuleResult))]
internal partial class HubRuleJson : JsonSerializerContext;

internal sealed partial class HubRuleWindow : Window
{
    private readonly DesktopLocalization locale;
    private readonly TextBlock fields = Label("", LeserpentTheme.Body);
    private readonly TextBlock result = Label("", LeserpentTheme.Primary);
    private readonly Button run;
    private readonly Button reset;
    private readonly Button close;
    private readonly TextBox editor;
    private readonly string example;
    private string? observedSource;
    private HubRuleInput? current;
    private CancellationTokenSource? pending;
    private Task execution = Task.CompletedTask;
    private bool closed;

    private string Text(string key) => DesktopHubCatalogs.Resolve(locale, key);

    public HubRuleWindow(DesktopLocalization locale, string name)
    {
        this.locale = locale;
        Title = $"{Text("lese.open")}   /   {name}";
        Width = 720;
        Height = 620;
        MinWidth = 390;
        MinHeight = 420;
        Background = LeserpentTheme.Canvas;
        FontFamily = DesktopReadingVisuals.Font;
        FlowDirection = locale.FlowDirection;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;
        DesktopReadingNavigation.GuardSpaceRelease(this);

        using var stream = typeof(HubRuleWindow).Assembly.GetManifestResourceStream("Leserpent.HubLive.lese")
            ?? throw new InvalidDataException("Missing built-in Hub rule");
        using var reader = new StreamReader(stream);
        example = reader.ReadToEnd();
        var mono = new FontFamily("JetBrains Mono, Menlo, monospace");
        fields.FontFamily = mono;
        fields.FlowDirection = FlowDirection.LeftToRight;
        editor = new TextBox
        {
            Text = example, AcceptsReturn = true, TextWrapping = TextWrapping.Wrap,
            FontFamily = mono, FontSize = 13, FlowDirection = FlowDirection.LeftToRight,
            VerticalAlignment = VerticalAlignment.Stretch,
        };
        Identify(editor, "source", Text("lese.open"));
        // TextChanged is posted. Retire even A -> B -> A synchronously, and
        // don't let a late notification cancel a run on the new text.
        observedSource = editor.Text;
        editor.PropertyChanged += (_, change) =>
        {
            if (change.Property == TextBox.TextProperty) InvalidateResult(false);
        };
        editor.TextChanged += (_, _) => InvalidateResult(false);
        run = ActionButton("run", Text("lese.run"));
        run.Background = LeserpentTheme.Accent;
        run.Foreground = Brushes.Black;
        run.Click += async (_, _) => await (execution = RunAsync());
        reset = ActionButton("reset", Text("lese.reset"));
        reset.Click += (_, _) => ReplaceSource(example);
        close = ActionButton("close", locale.Text(DesktopTextKey.Close));
        close.Click += (_, _) => Close();
        AutomationProperties.SetAutomationId(result, "hub-lese-result");
        AutomationProperties.SetLiveSetting(result, AutomationLiveSetting.Off);
        var context = Reader(new StackPanel
        {
            Margin = new Thickness(8, 4), Spacing = 12,
            Children =
            {
                Label(name, LeserpentTheme.Primary, 20),
                Label(Text("lese.intro"), LeserpentTheme.Body),
                new Border
                {
                    Background = LeserpentTheme.Panel, Padding = new Thickness(12),
                    CornerRadius = new CornerRadius(8), Child = fields,
                },
            },
        }, name);
        var feedback = Reader(result, null);
        feedback.MaxHeight = 88;
        AutomationProperties.SetLabeledBy(feedback, result);
        result.PropertyChanged += (_, e) =>
        {
            if (e.Property == TextBlock.TextProperty) feedback.ScrollToHome();
        };

        // Long diagnostics and wrapped actions must leave room to edit the rule.
        var actions = new WrapPanel { ItemSpacing = 8, LineSpacing = 6, Children = { run, reset, close } };
        var layout = new Grid
        {
            Margin = new Thickness(16, 12), RowSpacing = 8,
            RowDefinitions = RowDefinitions.Parse("3*,4*,Auto,Auto"),
            Children = { context, editor, feedback, actions },
        };
        layout.RowDefinitions[0].MaxHeight = 208;
        Grid.SetRow(editor, 1);
        Grid.SetRow(feedback, 2);
        Grid.SetRow(actions, 3);
        Content = layout;
        Closed += (_, _) =>
        {
            closed = true;
            LeseRevision++;
            LastResult = null;
            current = null;
            pending?.Cancel();
            pending = null;
        };
    }

    private ScrollViewer Reader(Control content, string? name)
    {
        var area = new ScrollViewer
        {
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Focusable = false, IsTabStop = true, FocusAdorner = DesktopReadingVisuals.FocusRing,
            Content = content,
        };
        if (name != null) AutomationProperties.SetName(area, name);
        area.ScrollChanged += (_, _) =>
        {
            var overflow = area.ScrollBarMaximum.Y > 0;
            if (!overflow && area.IsFocused) editor.Focus(NavigationMethod.Tab);
            area.Focusable = overflow;
        };
        area.AddHandler(KeyDownEvent, (_, args) =>
        {
            if (area.IsFocused && args.KeyModifiers == KeyModifiers.None
                && DesktopReadingNavigation.Move(area, args.Key, content.GetValue(TextBlock.FontSizeProperty)))
                args.Handled = true;
        }, RoutingStrategies.Tunnel);
        return area;
    }

    private static TextBlock Label(string text, IBrush color, int size = 14)
    {
        var label = new TextBlock
        {
            Text = text, Foreground = color, FontSize = size, TextWrapping = TextWrapping.Wrap,
        };
        // At 125% a mixed-script line can measure 21.000000000000004 DIP.
        // Two such lines lose the last line when arranged into exactly 42 DIP.
        void SetLineHeight() => label.LineHeight = Math.Ceiling(label.FontSize * 1.45);
        SetLineHeight();
        label.PropertyChanged += (_, e) =>
        {
            if (e.Property == TextBlock.FontSizeProperty) SetLineHeight();
        };
        return label;
    }

    private static void Identify(Control control, string id, string name)
    {
        AutomationProperties.SetAutomationId(control, $"hub-lese-{id}");
        AutomationProperties.SetName(control, name);
    }

    private static Button ActionButton(string id, string text)
    {
        var button = new Button
        {
            Content = text, MinHeight = 38, Padding = new Thickness(12, 6),
            ContentTemplate = DesktopReadingVisuals.WrappingText,
            FocusAdorner = DesktopReadingVisuals.FocusRing,
        };
        Identify(button, id, text);
        return button;
    }

    // A replacement is a new observation even if its numeric revision is unchanged.
    public void Bind(HubRuleInput? input)
    {
        if (closed) return;
        current = input;
        InvalidateResult(true);
        fields.Text = input == null ? Text("lese.changed") :
            $"topology_phase   {input.Phase}\n" +
            $"snapshot_revision   {input.SnapshotRevision?.ToString(CultureInfo.InvariantCulture) ?? "unknown"}\n" +
            $"runtime_count   {input.RuntimeCount?.ToString(CultureInfo.InvariantCulture) ?? "unknown"}\n" +
            $"visible_runtime_count   {input.VisibleRuntimeCount.ToString(CultureInfo.InvariantCulture)}\n" +
            $"refresh.enabled   {(input.RefreshEnabled ? "true" : "false")}";
    }

    private void ReplaceSource(string source)
    {
        var revision = LeseRevision;
        editor.Text = source;
        // An explicit reset still supersedes a check of the same example.
        if (LeseRevision == revision) InvalidateResult(false, force: true);
    }

    private void InvalidateResult(bool changed, bool force = false)
    {
        if (closed || (!changed && !force && observedSource == editor.Text)) return;
        observedSource = editor.Text;
        LeseRevision++;
        LastResult = null;
        pending?.Cancel();
        run.IsEnabled = CanRun;
        Feedback(changed && !string.IsNullOrEmpty(result.Text) ? Text("lese.changed") : "");
    }

    // An empty announcement crashes the native macOS accessibility bridge.
    // Disable the live region before clearing, not after the text notification.
    private void Feedback(string value)
    {
        AutomationProperties.SetLiveSetting(result,
            string.IsNullOrEmpty(value) ? AutomationLiveSetting.Off : AutomationLiveSetting.Polite);
        result.Text = value;
    }

    private bool CanRun => !closed && current != null && pending == null && !string.IsNullOrEmpty(editor.Text);

    private static bool ValidSource(string source) =>
        !source.Contains('\0') && Encoding.UTF8.GetByteCount(source) <= 16 * 1024;

    private async Task RunAsync()
    {
        if (!CanRun || current is not { } view) return;
        var source = editor.Text ?? "";
        using var attempt = new CancellationTokenSource();
        pending = attempt;
        var revision = ++LeseRevision;
        bool Current() => !closed && revision == LeseRevision && !attempt.IsCancellationRequested
            && ReferenceEquals(view, current) && (editor.Text ?? "") == source;
        LastResult = null;
        run.IsEnabled = false;
        try
        {
            if (!ValidSource(source))
            {
                Feedback(Text("evidence.rule_unreadable"));
                return;
            }
            Feedback(Text("lese.busy"));
            var request = JsonSerializer.SerializeToUtf8Bytes(
                view with { Source = source }, HubRuleJson.Default.HubRuleInput);
            var reply = await LocalReader.RunAsync(
                LocalOrchestraServiceSupervisor.ResolveLeseExecutable(), "hub-check-v1",
                request, 1024, 3, attempt.Token);
            if (!Current()) return;
            var check = JsonSerializer.Deserialize(reply.Span, HubRuleJson.Default.HubRuleResult)
                ?? throw new InvalidDataException("Empty Lese report");
            if (check.Status is "passed" or "rejected")
            {
                if (check is not { Effects: >= 2 and <= 64, Observations: >= 1, FuelRemaining: >= 0 and < 10_000 }
                    || check.Observations >= check.Effects)
                    throw new InvalidDataException("Invalid Lese report");
                Feedback(Text($"evidence.rule_{check.Status}") +
                    $"   /   gui.observe × {check.Observations}");
            }
            else Feedback(check.Status switch
            {
                "denied" => Text("lese.read_only"),
                "read_failed" => Text("evidence.rule_no_data"),
                "compile_error" or "execution_error" or "not_boolean" or "no_reads" =>
                    $"{Text("lese.rule_error")} ({check.Status})",
                _ => throw new InvalidDataException("Unknown Lese result"),
            });
            if (Current()) LastResult = check;
        }
        catch (Exception)
        {
            if (Current()) Feedback(Text("evidence.rule_unavailable"));
        }
        finally
        {
            if (!closed)
            {
                pending = null;
                LeseRevision++;
                run.IsEnabled = CanRun;
            }
        }
    }

    internal HubRuleResult? LastResult { get; private set; }
    internal HubRuleInput? Observation => current;

    internal async Task ProbeEditorAsync()
    {
        Height = MinHeight;
        await Dispatcher.Yield(DispatcherPriority.Background);
        UpdateLayout();
        if (editor.Bounds.Width <= 0 || editor.Bounds.Width > Bounds.Width
            || fields.Bounds.Width <= 0 || fields.Bounds.Width > Bounds.Width)
            throw new InvalidDataException("Hub rule content overflowed the narrow window");
        editor.Text = """
            fn main() = bind(row: gui.find(name: "visible_runtime_count"),
              body: bind(state: gui.observe(target: row, field: "value"),
                body: eq(left: state, right: "1")))
            """;
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (LastResult != null) throw new InvalidDataException("Edit preserved a stale result");
        await ProbeRun();
        if (LastResult is not { Status: "passed", Observations: 1 })
            throw new InvalidDataException("The rule did not read the filtered count");
        editor.Text = """
            fn main() = bind(button: gui.find(name: "refresh"),
              body: gui.click(target: button, expected_revision: 0))
            """;
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        await ProbeRun();
        if (LastResult?.Status != "denied" || result.Text != Text("lese.read_only"))
            throw new InvalidDataException("Hub writes were not explicitly denied");
        ProbeCompactEditor();
        await ProbeRuleLayoutsAsync();
        reset.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (LastResult != null || editor.Text != example)
            throw new InvalidDataException("Reset failed to restore the example");
    }

    private void ProbeCompactEditor()
    {
        UpdateLayout();
        foreach (var control in new Control[] { editor, result.FindAncestorOfType<ScrollViewer>()!, run, reset, close })
        {
            if (!control.IsEffectivelyVisible || control.Bounds.Width <= 0 || control.Bounds.Height <= 0
                || control.TransformToVisual(this) is not { } transform
                || !new Rect(ClientSize).Contains(new Rect(control.Bounds.Size).TransformToAABB(transform)))
                throw new InvalidDataException($"Hub rule control outside {ClientSize}: "
                    + AutomationProperties.GetAutomationId(control));
        }

        var context = fields.FindAncestorOfType<ScrollViewer>()
            ?? throw new InvalidDataException("Missing rule context viewport");
        if (context.Viewport.Height <= 0 || context.Focusable != (context.ScrollBarMaximum.Y > 0))
            throw new InvalidDataException("Rule context has no viewport or an incorrect tab stop");
        if (context.ScrollBarMaximum.Y > 0)
        {
            context.Focus(NavigationMethod.Tab);
            DesktopReadingWindowProbe.VerifyFocus(context);
            DesktopReadingWindowProbe.Press(context, Key.End);
        }
        if (fields.TranslatePoint(new Point(0, fields.Bounds.Height), context) is not { } bottom
            || bottom.Y <= 0 || bottom.Y > context.Viewport.Height + 1)
            throw new InvalidDataException("Keyboard could not reach the last rule field");

        var draft = editor.Text;
        editor.Focus(NavigationMethod.Tab);
        DesktopReadingWindowProbe.TabTo(run);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.TabTo(reset);
        DesktopReadingWindowProbe.ReleaseSpace(reset);
        if (editor.Text != draft || LastResult?.Status != "denied")
            throw new InvalidDataException("Space across buttons changed the draft or result");
    }

    private async Task ProbeRuleLayoutsAsync()
    {
        var count = 0;
        foreach (var language in DesktopLocalization.OfficialLocales.Where(entry => entry.BuiltIn))
        {
            var sample = new HubRuleWindow(DesktopLocalization.ForVerification(language.Locale), "Local")
            {
                Width = MinWidth, Height = MinHeight, ShowActivated = false, ShowInTaskbar = false,
            };
            try
            {
                sample.Bind(current);
                sample.Show(this);
                await Dispatcher.Yield(DispatcherPriority.Background);
                // A long diagnostic and the smallest editor must be usable together.
                sample.Feedback($"{sample.Text("lese.rule_error")} (execution_error)");
                sample.UpdateLayout();
                var scale = DesktopReadingWindowProbe.TextScaler(sample);
                foreach (var percent in DesktopReadabilityProbe.TextScales)
                {
                    scale(percent);
                    var label = $"{language.Locale} rule {percent}%";
                    foreach (var target in new Control[] { sample.editor, sample.run, sample.reset, sample.close })
                    {
                        var origin = target.TranslatePoint(default, sample);
                        if (origin == null || target.Bounds.Height < (target == sample.editor ? 64 : 38)
                            || !new Rect(sample.ClientSize).Contains(new Rect(origin.Value, target.Bounds.Size)))
                            throw new InvalidDataException($"{label}: {AutomationProperties.GetAutomationId(target)} "
                                + $"at {origin} + {target.Bounds.Size} outside {sample.ClientSize}");
                        foreach (var caption in target.GetVisualDescendants().OfType<TextBlock>())
                            if (caption.IsEffectivelyVisible && !string.IsNullOrEmpty(caption.Text))
                                DesktopReadabilityProbe.CheckText(caption, label);
                    }
                    foreach (var text in sample.GetVisualDescendants().OfType<TextBlock>()
                        .Where(text => text.TemplatedParent == null && text.IsEffectivelyVisible
                            && text.FindAncestorOfType<Button>() == null && !string.IsNullOrEmpty(text.Text)))
                        DesktopReadabilityProbe.CheckText(text, label);
                    var feedback = sample.result.FindAncestorOfType<ScrollViewer>()!;
                    if (feedback.Viewport.Height <= 0 || feedback.Focusable != (feedback.ScrollBarMaximum.Y > 0))
                        throw new InvalidDataException($"{label}: feedback cannot be read");
                    feedback.ScrollToEnd();
                    sample.UpdateLayout();
                    if (sample.result.TranslatePoint(new Point(0, sample.result.Bounds.Height), feedback)
                        is not { } bottom || bottom.Y <= 0 || bottom.Y > feedback.Viewport.Height + 1)
                        throw new InvalidDataException($"{label}: unreachable diagnostic");
                    count++;
                }
            }
            finally { sample.Close(); }
        }
        Console.WriteLine($"Hub rule layout: samples={count} width={MinWidth} height={MinHeight} keyboard=true");
    }

    internal Task ProbeRun()
    {
        if (!run.IsEnabled) throw new InvalidDataException("Hub rule button unavailable");
        run.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return execution;
    }
}
