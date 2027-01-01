using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;

internal sealed partial class SavedEvidenceWindow
{
    private readonly StackPanel timeline = new() { Spacing = 6, IsVisible = false };

    private string TimeRelation(string code) => code switch
    {
        "overlap" or "a_before_b" or "b_before_a" or "unknown_clock" or "ambiguous" => Text($"time_{code}"),
        "not_distinct" => Text("indistinguishable"),
        "unavailable" => Text("time_insufficient"),
        _ => throw new InvalidDataException("Unknown timeline relation"),
    };

    private void ShowTimeline(SavedComparison result)
    {
        TimelineLines(result.Timeline, (id, text, color) =>
        {
            var label = Label(text, color);
            Identify(label, $"timeline-{id}", text);
            timeline.Children.Add(label);
        });

        if (result.Left.Capture?.Facts is { FirstMs: { } a0, LastMs: { } a1 } a
            && result.Right.Capture?.Facts is { FirstMs: { } b0, LastMs: { } b1 } b)
        {
            long start = Math.Min(a0, b0), end = Math.Max(a1, b1);
            var tracks = new Grid
            {
                ColumnDefinitions = new ColumnDefinitions("22,*,Auto"),
                RowDefinitions = new RowDefinitions("Auto,Auto"),
                FlowDirection = FlowDirection.LeftToRight,
            };
            AddTrack(tracks, 0, "A", a0, a1, a.Count, start, end, LeserpentTheme.Accent);
            AddTrack(tracks, 1, "B", b0, b1, b.Count, start, end, LeserpentTheme.Primary);
            timeline.Children.Insert(1, tracks);
        }
        timeline.IsVisible = true;
    }

    private void TimelineLines(SavedTimeline t, Action<string, string, IBrush> Line)
    {
        if (t.Causality != "not_established")
            throw new InvalidDataException("Unexpected timeline inference");

        var duration = t.OverlapMs ?? t.SeparationMs;
        var interval = duration is { } ms ? $"  ·  {ms} ms" : "";
        Line("recorded", $"{Text("time_recorded")}    {TimeRelation(t.Reported)}{interval}", LeserpentTheme.Primary);

        foreach (var (side, gap) in new[] { ("A", t.LeftGap), ("B", t.RightGap) })
        {
            if (gap is null) continue;
            var reason = gap switch
            {
                "failed" or "incomplete" => Text(gap),
                "before_cutoff" => Text("stale"),
                "no_capture" or "status_only" or "empty_window" => Text($"time_{gap}"),
                _ => throw new InvalidDataException("Unknown timeline gap"),
            };
            Line($"gap-{side}", $"{side}    {reason}", LeserpentTheme.Accent);
        }

        if (t.ClockBMinusAMs is { } bounds)
        {
            if (bounds.Min > bounds.Max || bounds.ReadElapsedMs is < 0 or > 8000
                || bounds.Direction is not ("b_ahead" or "b_behind" or "includes_zero"))
                throw new InvalidDataException("Invalid clock interval");
            var read = DesktopHubCatalogs.Format(locale, "evidence.time_read", bounds.ReadElapsedMs);
            Line("offset", $"{Text("time_offset")}    {Signed(bounds.Min)} … {Signed(bounds.Max)} ms" +
                $"  ·  {Text($"time_{bounds.Direction}")}  ·  {read}", LeserpentTheme.Body);
        }
        Line("estimate", $"{Text("time_estimate")}    {TimeRelation(t.Aligned)}", LeserpentTheme.Body);
        Line("boundary", Text("time_boundary"), LeserpentTheme.Muted);
    }

    // A visit is for the named, rendered controls, not just the last DTO.
    private void CheckTimeline(SavedTimeline value)
    {
        var rows = timeline.Children.OfType<TextBlock>().ToArray();
        int next = 0;
        void Expect(string id, params string[] fields)
        {
            if (next >= rows.Length || rows[next++] is not { IsVisible: true, Text: { } text } row
                || AutomationProperties.GetAutomationId(row) != $"evidence-timeline-{id}"
                || AutomationProperties.GetName(row) != text
                || !text.Split(["    ", "  ·  "], StringSplitOptions.None).SequenceEqual(fields))
                throw new InvalidDataException($"Timeline row {id} differs from the current comparison");
        }

        var relation = TimeRelation(value.Reported);
        if (value.Reported == "unavailable")
            Expect("recorded", Text("time_recorded"), relation);
        else
        {
            var ms = value.Reported == "overlap" ? value.OverlapMs : value.SeparationMs;
            Expect("recorded", Text("time_recorded"), relation, $"{ms} ms");
        }
        foreach (var (side, gap) in new[] { ("A", value.LeftGap), ("B", value.RightGap) })
        {
            if (gap is null) continue;
            var key = gap switch
            {
                "before_cutoff" => "stale",
                "failed" or "incomplete" => gap,
                _ => $"time_{gap}",
            };
            Expect($"gap-{side}", side, Text(key));
        }
        if (value.ClockBMinusAMs is { } clock)
        {
            var direction = clock.Min > 0 ? "time_b_ahead" : clock.Max < 0 ? "time_b_behind" : "time_includes_zero";
            Expect("offset", Text("time_offset"), $"{Signed(clock.Min)} … {Signed(clock.Max)} ms", Text(direction),
                DesktopHubCatalogs.Format(locale, "evidence.time_read", clock.ReadElapsedMs));
        }
        Expect("estimate", Text("time_estimate"), TimeRelation(value.Aligned));
        Expect("boundary", Text("time_boundary"));
        if (!timeline.IsVisible || next != rows.Length
            || timeline.Children.OfType<Grid>().Count() != (value.Reported == "unavailable" ? 0 : 1))
            throw new InvalidDataException("Unexpected timeline rows or tracks");
    }

    private static string Signed(long value) => value.ToString("+0;-0;0", CultureInfo.InvariantCulture);

    // A shared, unadjusted scale. Endpoint ticks indicate the envelope, not activity between events.
    private void AddTrack(Grid tracks, int index, string side, long first, long last, int count,
        long start, long end, IBrush ink)
    {
        var track = new Grid { Height = 12, VerticalAlignment = VerticalAlignment.Center };
        track.ColumnDefinitions.Add(new ColumnDefinition(end == start ? 1 : first - start, GridUnitType.Star));
        track.ColumnDefinitions.Add(new ColumnDefinition(2, GridUnitType.Pixel));
        track.ColumnDefinitions.Add(new ColumnDefinition(last - first, GridUnitType.Star));
        track.ColumnDefinitions.Add(new ColumnDefinition(2, GridUnitType.Pixel));
        track.ColumnDefinitions.Add(new ColumnDefinition(end == start ? 1 : end - last, GridUnitType.Star));
        var axis = new Border { Height = 1, Background = LeserpentTheme.PanelBorder };
        Grid.SetColumnSpan(axis, 5);
        track.Children.Add(axis);
        foreach (int column in new[] { 1, 3 })
        {
            var tick = new Border { Background = ink };
            Grid.SetColumn(tick, column);
            track.Children.Add(tick);
        }
        Identify(track, $"timeline-{side}", $"{side}  {Text("span")}  {first} … {last} ms  ·  {count}");
        Add(Label(side, ink), 0);
        Add(track, 1);
        Add(Label($"   {last - first} ms   ·   {count}", LeserpentTheme.Body), 2);

        void Add(Control item, int column)
        {
            Grid.SetRow(item, index);
            Grid.SetColumn(item, column);
            tracks.Children.Add(item);
        }
    }
}
