using System.Text.Json;
using Avalonia.Controls;

internal sealed partial class SavedEvidenceWindow
{
    // Keep both selections and their authenticated clients alive across an external
    // disconnect/restart. Only the fixed read trigger is accepted, never a command.
    internal async Task ProbePairAsync(string primary, string peer, string runtime)
    {
        if (primary == peer || !Console.IsInputRedirected || live.IsChecked != true)
            throw new InvalidDataException("Expected two distinct live fixtures and a test pipe");
        Select(left, primary);
        Select(right, peer);
        using var input = Console.OpenStandardInput();
        Console.WriteLine("pair:ready");
        for (int i = 0; i < 16; ++i)
        {
            int trigger = await Task.Run(input.ReadByte).WaitAsync(TimeSpan.FromSeconds(60), lifetime.Token);
            if (trigger == -1 || trigger == 'q') return;
            if (trigger != 'r') throw new InvalidDataException("Invalid pair probe trigger");
            var result = await CompareAsync();
            if (result is null || summary.Text != Text(result.Assessment))
                throw new InvalidDataException("Comparison summary did not render");
            CheckTimeline(result.Timeline);
            Check(left, result.Left);
            Check(right, result.Right);
            Console.WriteLine("pair:" + JsonSerializer.Serialize(result, SavedEvidenceJson.Default.SavedComparison));
        }

        void Select(Side side, string id)
        {
            side.Daemons.SelectedItem = side.Daemons.Items.OfType<HubCaptureGroup>()
                .Single(group => group.DaemonId == id);
            side.Choices.SelectedItem = side.Choices.Items.OfType<HubCaptureChoice>()
                .Single(choice => choice.Group.DaemonId == id && choice.RuntimeId == runtime);
        }

        void Check(Side side, SavedSource value)
        {
            var rows = side.Result.Children.OfType<TextBlock>().Select(row => row.Text ?? "").ToArray();
            if (value.Session != "observed")
            {
                if (value.Session is null || rows.Length != 1
                    || rows[0] != Text(value.Session == "busy" ? "live_busy" : value.Session))
                    throw new InvalidDataException("Unavailable source retained stale observations");
                return;
            }
            if (value.Capture is not { } capture || value.Binding is not { Generation: { } generation } binding
                || rows.FirstOrDefault() != $"{value.Authority} / {runtime}@{binding.ExpectedRevision}"
                || !rows.Contains(Text(value.Status))
                || !rows.Any(row => row.EndsWith(generation, StringComparison.Ordinal))
                || !rows.Any(row => row.StartsWith($"run_id   {capture.RunId}\nUDP   {capture.UdpPort} ", StringComparison.Ordinal))
                || !rows.Any(row => row.Contains($"retained   {capture.Retained}\n", StringComparison.Ordinal)))
                throw new InvalidDataException("Displayed source is not the selected live publication");
        }
    }

    private void CheckTimeline(SavedTimeline value)
    {
        var rows = timeline.Children.OfType<TextBlock>().Select(row => row.Text ?? "").ToArray();
        var tracks = timeline.Children.OfType<Grid>().ToArray();
        var clockRows = rows.Where(row => row.StartsWith(Text("time_offset"), StringComparison.Ordinal)).ToArray();
        var expectedGaps = (value.LeftGap == null ? 0 : 1) + (value.RightGap == null ? 0 : 1);
        if (!timeline.IsVisible || rows.Length != 3 + expectedGaps + clockRows.Length || rows[^1] != Text("time_boundary")
            || value.LeftGap != null && !rows.Any(r => r.StartsWith("A    ", StringComparison.Ordinal))
            || value.RightGap != null && !rows.Any(r => r.StartsWith("B    ", StringComparison.Ordinal))
            || !rows[0].Contains(TimeRelation(value.Reported), StringComparison.Ordinal)
            || !rows[^2].EndsWith(TimeRelation(value.Aligned), StringComparison.Ordinal)
            || tracks.Length != (value.Reported == "unavailable" ? 0 : 1)
            || clockRows.Length != (value.ClockBMinusAMs is null ? 0 : 1)
            || value.ClockBMinusAMs is { } clock
            && !clockRows[0].Contains($"{Signed(clock.Min)} … {Signed(clock.Max)} ms", StringComparison.Ordinal))
            throw new InvalidDataException("Timeline differs from the current comparison");
    }

    private void CheckTrackLayout()
    {
        var tracks = timeline.Children.OfType<Grid>().Single();
        var axes = tracks.Children.OfType<Grid>().ToArray();
        if (tracks.Bounds.Width > form.Bounds.Width || axes.Length != 2
            || axes[0].Bounds.Width <= 4 || axes[0].Bounds.X != axes[1].Bounds.X
            || axes[0].Bounds.Width != axes[1].Bounds.Width
            || axes[0].Bounds.Bottom > axes[1].Bounds.Top)
            throw new InvalidDataException("Timeline tracks must share one scale without overlapping");

        foreach (var axis in axes)
        {
            var ticks = axis.Children.OfType<Border>().Skip(1).ToArray();
            if (ticks.Length != 2 || ticks[0].Bounds.Width <= 0 || ticks[1].Bounds.Width <= 0
                || ticks[0].Bounds.X < 0 || ticks[0].Bounds.Right > ticks[1].Bounds.Left
                || ticks[1].Bounds.Right > axis.Bounds.Width + 1)
                throw new InvalidDataException("Timeline marker outside the recorded axis");
        }
    }
}
