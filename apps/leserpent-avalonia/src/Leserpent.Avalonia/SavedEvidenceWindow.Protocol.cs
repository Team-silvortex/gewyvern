using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Templates;
using Avalonia.Layout;
using Avalonia.Media;

internal sealed partial class SavedEvidenceWindow
{
    private sealed class ReportSlot(string name)
    {
        public string Name { get; } = name;
        public Button Pick { get; } = new();
        public Button Clear { get; } = new();
        public TextBlock File { get; } = Label("", LeserpentTheme.Muted);
        public string? Path { get; set; }
    }

    // The protocol panel owns its inputs. It never borrows a timeline selection,
    // consumes a planner offer or participates in the timeline checkpoint.
    private static readonly string[] ProtocolModes = ["off", "saved", .. ProtocolReviewClient.Protocols];
    private readonly ComboBox protocolMode = new()
    {
        Margin = new Thickness(18, 10, 18, 0),
        HorizontalAlignment = HorizontalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
    };
    private readonly TextBlock liveTitle;
    private readonly StackPanel protocolPanel = new() { Margin = new Thickness(18, 10, 18, 18), Spacing = 12 };
    private readonly StackPanel protocolDns = new() { Spacing = 8 };
    private readonly Border protocolCountPanel = PanelFor(new StackPanel { Spacing = 6 });
    private readonly StackPanel protocolResult = new() { Spacing = 6 };
    private readonly TextBlock protocolNote = Label("", LeserpentTheme.Body);
    private readonly TextBlock protocolMessage = Label("", LeserpentTheme.Body, 17);
    private readonly ReportSlot report = new("report"), tcp = new("tcp"), status = new("status");
    private readonly TextBox protocolCompleted = new(), protocolSecondary = new(),
        protocolTimeouts = new(), protocolRetransmissions = new();
    private readonly Button diagnose = new();
    private string protocol = "off", protocolStatus = "";
    private ProtocolReadback? protocolAnswer;
    private CancellationTokenSource? pendingProtocol;
    private bool ProtocolActive => protocol != "off";
    private string P(string key) => Text("review_" + key);

    private static string ProtocolName(string id) => id switch
    {
        "http" => "HTTP/1.1", "http2" => "HTTP/2", "grpc" => "gRPC", "redis" => "Redis RESP",
        "postgres" => "PostgreSQL", "mysql" => "MySQL", "memcached" => "Memcached", "kafka" => "Kafka",
        _ => id.ToUpperInvariant(),
    };

    private Control WithProtocolReview()
    {
        // In saved mode the selector doubles as the heading. Do not push
        // either timeline file picker below the minimum-height viewport.
        protocolMode.ItemsSource = ProtocolModes;
        BindLabels(() =>
        {
            Identify(protocolMode, "protocol", P("mode"));
            // Use a wrapping presenter in the closed selector too. Replacing
            // a label on locale changes must not change the selected ID.
            protocolMode.ItemTemplate = new FuncDataTemplate<string>((id, _) => new TextBlock
            {
                TextWrapping = TextWrapping.Wrap,
                Text = id switch
                {
                    "off" => Text("open"),
                    "saved" => P("saved"),
                    null => "",
                    _ => $"{P("protocol")}  /  {ProtocolName(id)}",
                },
            });
        });
        protocolMode.SelectedIndex = 0;
        protocolMode.SelectionChanged += (_, _) =>
        {
            var i = protocolMode.SelectedIndex;
            if (i < 0 || i >= ProtocolModes.Length) return;
            var next = ProtocolModes[i];
            if (protocol == next) return;
            protocol = next;
            InvalidateProtocol();
            foreach (var slot in new[] { report, tcp, status }) slot.Path = null;
            foreach (var field in CountFields()) field.Text = "";
            form.IsVisible = !ProtocolActive;
            RefreshPlanner();
            reviewBody.ScrollToHome();
        };
        protocolPanel.Children.Add(protocolNote);
        protocolPanel.Children.Add(ReportField(report));
        protocolDns.Children.Add(Pair(ReportField(tcp), ReportField(status)));
        protocolPanel.Children.Add(protocolDns);
        WatchCount(protocolCompleted);
        WatchCount(protocolSecondary);
        WatchCount(protocolTimeouts);
        WatchCount(protocolRetransmissions);
        var counts = (StackPanel)protocolCountPanel.Child!;
        counts.Children.Add(LocalLabel(() => P("counts"), LeserpentTheme.Muted));
        foreach (var input in CountFields()) counts.Children.Add(CountField(input));
        protocolPanel.Children.Add(protocolCountPanel);
        diagnose.Background = LeserpentTheme.Accent;
        diagnose.Foreground = Brushes.Black;
        diagnose.FontWeight = FontWeight.SemiBold;
        diagnose.Click += async (_, e) => await OnClick(e, DiagnoseAsync());
        protocolPanel.Children.Add(diagnose);
        protocolPanel.Children.Add(protocolMessage);
        protocolPanel.Children.Add(protocolResult);
        RefreshProtocolControls();
        return new StackPanel { Children = { protocolMode, form, protocolPanel } };
    }

    private IEnumerable<TextBox> CountFields() =>
        [protocolCompleted, protocolSecondary, protocolTimeouts, protocolRetransmissions];

    private string? SecondaryKey() => ProtocolReviewClient.SecondaryFlag(protocol)?["--client-".Length..].Replace('-', '_');

    private static StackPanel CountField(TextBox input)
    {
        var label = Label("", LeserpentTheme.Body);
        AutomationProperties.SetLabeledBy(input, label);
        return new StackPanel { Spacing = 4, Children = { label, input } };
    }

    private void WatchCount(TextBox input)
    {
        input.PropertyChanged += (_, e) =>
        {
            if (e.Property != TextBox.TextProperty) return;
            InvalidateProtocol();
            RefreshProtocolControls();
        };
    }

    private static bool ValidCount(string? text) => string.IsNullOrEmpty(text)
        || (text.Length <= 20 && text.All(char.IsAsciiDigit)
            && (text.Length == 1 || text[0] != '0')
            && ulong.TryParse(text, NumberStyles.None, CultureInfo.InvariantCulture, out _));

    private string ReportKey(ReportSlot slot) => slot != report ? slot.Name : protocol switch
    {
        "saved" => "saved", "dns" => "udp", _ => "report",
    };

    private Control ReportField(ReportSlot slot)
    {
        slot.Pick.Click += async (_, e) =>
            await PickConditionAsync(e, slot.Name, "review_" + ReportKey(slot), "json", path => SetReport(slot, path));
        slot.Clear.Click += (_, _) => SetReport(slot, null);
        return new StackPanel { Spacing = 4, Children = { Actions(slot.Pick, slot.Clear), slot.File } };
    }

    private void SetReport(ReportSlot slot, string? path)
    {
        InvalidateProtocol();
        slot.Path = path;
        RefreshProtocolControls();
    }

    private void InvalidateProtocol()
    {
        if (picker == PickerState.Waiting && ProtocolActive) picker = PickerState.Superseded;
        pendingProtocol?.Cancel();
        protocolAnswer = null;
        protocolStatus = pendingProtocol == null ? "" : "draining";
        PaintProtocol();
        LeseChanged();
    }

    private void RefreshProtocolControls()
    {
        if (protocolMode.SelectedIndex < 0) return;
        protocolMode.IsVisible = SavedMode;
        liveTitle.IsVisible = !SavedMode;
        protocolMode.IsEnabled = form.IsEnabled && !LeseBusy && !inControl && !generating
            && offered == null && prepared == null;
        protocolPanel.IsVisible = ProtocolActive;
        if (!ProtocolActive) return;
        var dns = protocol == "dns";
        var saved = protocol == "saved";
        protocolNote.Text = P(saved ? "saved_note" : dns ? "dns_note" : "raw_note");
        protocolDns.IsVisible = dns;
        foreach (var slot in new[] { report, tcp, status })
        {
            var title = P(ReportKey(slot));
            Caption(slot.Pick, $"protocol-{slot.Name}", title);
            Caption(slot.Clear, $"protocol-clear-{slot.Name}", locale.Text(DesktopTextKey.Clear), title);
            slot.File.Text = slot.Path == null ? Text("unselected") : Path.GetFileName(slot.Path);
            slot.Pick.IsEnabled = CanPick;
            slot.Clear.IsEnabled = slot.Path != null && form.IsEnabled;
        }
        protocolCountPanel.IsVisible = !saved;
        void Field(TextBox input, string? id)
        {
            if (input.Parent is not StackPanel parent) return;
            parent.IsVisible = id != null;
            if (id == null) return;
            var caption = P(id);
            ((TextBlock)parent.Children[0]).Text = caption;
            Identify(input, "protocol-" + id, caption);
        }
        Field(protocolCompleted, "completed");
        Field(protocolSecondary, SecondaryKey());
        Field(protocolTimeouts, dns ? "timeouts" : null);
        Field(protocolRetransmissions, dns ? "retransmissions" : null);
        Caption(diagnose, "diagnose", P(saved ? "open" : "run"));
        diagnose.IsEnabled = !LeseBusy && form.IsEnabled && !lifetime.IsCancellationRequested;
        PaintProtocol();
    }
}
