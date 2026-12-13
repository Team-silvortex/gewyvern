using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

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

internal sealed class HubRuleWindow : Window
{
    private readonly DesktopLocalization locale;
    private readonly TextBlock fields = Label("", LeserpentTheme.Body);
    private readonly TextBlock result = Label("", LeserpentTheme.Primary);
    private readonly Button run;
    private readonly Button reset;
    private readonly TextBox editor;
    private readonly string example;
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
        FlowDirection = locale.FlowDirection;
        WindowStartupLocation = WindowStartupLocation.CenterOwner;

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
            Height = 220,
        };
        Identify(editor, "source", Text("lese.open"));
        editor.TextChanged += (_, _) => InvalidateResult(false);
        run = ActionButton("run", Text("lese.run"));
        run.Background = LeserpentTheme.Accent;
        run.Foreground = Brushes.Black;
        run.Click += async (_, _) => await (execution = RunAsync());
        reset = ActionButton("reset", Text("lese.reset"));
        reset.Click += (_, _) => editor.Text = example;
        var close = ActionButton("close", locale.Text(DesktopTextKey.Close));
        close.Click += (_, _) => Close();
        AutomationProperties.SetAutomationId(result, "hub-lese-result");
        AutomationProperties.SetLiveSetting(result, AutomationLiveSetting.Polite);
        Content = new ScrollViewer
        {
            Content = new StackPanel
            {
                Margin = new Thickness(20), Spacing = 12,
                Children =
                {
                    Label(name, LeserpentTheme.Primary, 20),
                    Label(Text("lese.intro"), LeserpentTheme.Body),
                    new Border
                    {
                        Background = LeserpentTheme.Panel, Padding = new Thickness(12),
                        CornerRadius = new CornerRadius(8), Child = fields,
                    },
                    editor,
                    new WrapPanel { Children = { run, reset, close } },
                    result,
                },
            },
        };
        Closed += (_, _) =>
        {
            closed = true;
            pending?.Cancel();
        };
    }

    private static TextBlock Label(string text, IBrush color, int size = 14) => new()
    {
        Text = text, Foreground = color, FontSize = size, TextWrapping = TextWrapping.Wrap,
    };

    private static void Identify(Control control, string id, string name)
    {
        AutomationProperties.SetAutomationId(control, $"hub-lese-{id}");
        AutomationProperties.SetName(control, name);
    }

    private static Button ActionButton(string id, string text)
    {
        var button = new Button { Content = text, Margin = new Thickness(0, 0, 8, 6) };
        Identify(button, id, text);
        return button;
    }

    // A replacement is a new observation even if its numeric revision is unchanged.
    public void Bind(HubRuleInput? input)
    {
        if (closed) return;
        InvalidateResult(true);
        current = input;
        run.IsEnabled = input != null && pending == null;
        fields.Text = input == null ? Text("lese.changed") :
            $"topology_phase   {input.Phase}\n" +
            $"snapshot_revision   {input.SnapshotRevision?.ToString(CultureInfo.InvariantCulture) ?? "unknown"}\n" +
            $"runtime_count   {input.RuntimeCount?.ToString(CultureInfo.InvariantCulture) ?? "unknown"}\n" +
            $"visible_runtime_count   {input.VisibleRuntimeCount.ToString(CultureInfo.InvariantCulture)}\n" +
            $"refresh.enabled   {(input.RefreshEnabled ? "true" : "false")}";
    }

    private void InvalidateResult(bool changed)
    {
        pending?.Cancel();
        LastResult = null;
        result.Text = changed && !string.IsNullOrEmpty(result.Text) ? Text("lese.changed") : "";
    }

    private async Task RunAsync()
    {
        if (closed || current is not { } view || pending != null) return;
        var source = editor.Text ?? "";
        InvalidateResult(false);
        if (source.Contains('\0') || Encoding.UTF8.GetByteCount(source) > 16 * 1024)
        {
            result.Text = Text("evidence.rule_unreadable");
            return;
        }
        using var attempt = new CancellationTokenSource();
        pending = attempt;
        run.IsEnabled = false;
        result.Text = Text("lese.busy");
        try
        {
            var request = JsonSerializer.SerializeToUtf8Bytes(
                view with { Source = source }, HubRuleJson.Default.HubRuleInput);
            var reply = await LocalReader.RunAsync(
                LocalOrchestraServiceSupervisor.ResolveLeseExecutable(), "hub-check-v1",
                request, 1024, 3, attempt.Token);
            if (attempt.IsCancellationRequested || !ReferenceEquals(view, current) || editor.Text != source)
                return;
            var check = JsonSerializer.Deserialize(reply.Span, HubRuleJson.Default.HubRuleResult)
                ?? throw new InvalidDataException("Empty Lese report");
            if (check.Status is "passed" or "rejected")
            {
                if (check is not { Effects: >= 2 and <= 64, Observations: >= 1, FuelRemaining: >= 0 and < 10_000 }
                    || check.Observations >= check.Effects)
                    throw new InvalidDataException("Invalid Lese report");
                result.Text = Text($"evidence.rule_{check.Status}") +
                    $"   /   gui.observe × {check.Observations}";
            }
            else result.Text = check.Status switch
            {
                "denied" => Text("lese.read_only"),
                "read_failed" => Text("evidence.rule_no_data"),
                "compile_error" or "execution_error" or "not_boolean" or "no_reads" =>
                    $"{Text("lese.rule_error")} ({check.Status})",
                _ => throw new InvalidDataException("Unknown Lese result"),
            };
            LastResult = check;
        }
        catch (Exception)
        {
            if (!attempt.IsCancellationRequested) result.Text = Text("evidence.rule_unavailable");
        }
        finally
        {
            pending = null;
            if (!closed) run.IsEnabled = current != null;
        }
    }

    internal HubRuleResult? LastResult { get; private set; }
    internal HubRuleInput? Observation => current;

    internal async Task ProbeEditorAsync()
    {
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
        reset.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
        if (LastResult != null || editor.Text != example)
            throw new InvalidDataException("Reset failed to restore the example");
    }

    internal Task ProbeRun()
    {
        if (!run.IsEnabled) throw new InvalidDataException("Hub rule button unavailable");
        run.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        return execution;
    }
}
