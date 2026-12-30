using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;

internal sealed partial class SavedEvidenceWindow
{
    private readonly Button compare = new()
    {
        Background = LeserpentTheme.Accent,
        Foreground = Brushes.Black,
        FontWeight = FontWeight.SemiBold,
        Padding = new Thickness(16, 8),
    };
    private readonly Button compareVerify = new();
    private readonly Button cancelComparison = new() { IsVisible = false };
    private readonly List<Button> pickers = [];
    private readonly Button clearPrevious = new();
    private readonly Expander previous = new() { IsVisible = false, HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly TextBlock previousText = Label("", LeserpentTheme.Body);
    private readonly TextBlock changed = Label("", LeserpentTheme.Primary);
    private Task<SavedComparison?>? combinedTask;
    private CancellationTokenSource? pendingComparison;
    private string? currentSummary;

    private void AddComparisonActions()
    {
        compare.Content = Text("open");
        compare.Margin = new Thickness(0, 0, 8, 4);
        Identify(compare, "submit", Text("open"));
        compare.Click += async (_, _) => await CompareAsync();
        compareVerify.Content = Text("compare_verify");
        compareVerify.Margin = new Thickness(0, 0, 8, 4);
        Identify(compareVerify, "compare-verify", Text("compare_verify"));
        AutomationProperties.SetHelpText(compareVerify, Text("compare_verify_note"));
        compareVerify.Click += async (_, _) =>
        {
            if (busy || pendingReview != null || combinedTask is { IsCompleted: false }
                || lifetime.IsCancellationRequested) return;
            var task = combinedTask = CompareAndVerifyAsync();
            try { await task; }
            finally { if (ReferenceEquals(combinedTask, task)) combinedTask = null; }
        };
        cancelComparison.Content = locale.Text(DesktopTextKey.Cancel);
        Identify(cancelComparison, "cancel", $"{Text("open")}: {cancelComparison.Content}");
        cancelComparison.Click += (_, _) =>
        {
            if (pendingComparison is not { IsCancellationRequested: false }) return;
            InvalidateComparison(inputChanged: false);
            summary.Text = Text("cancelled");
        };
        form.Children.Add(new WrapPanel { Children = { compare, compareVerify, cancelComparison } });
        form.Children.Add(Label(Text("compare_verify_note"), LeserpentTheme.Muted));
        changed.Text = Text("changed");
        changed.IsVisible = false;
        Identify(changed, "changed", Text("changed"));
        form.Children.Add(changed);

        previous.Header = Text("previous");
        Identify(previous, "previous", Text("previous"));
        Identify(previousText, "previous-summary", "");
        clearPrevious.Content = Text("previous_clear");
        Identify(clearPrevious, "previous-clear", Text("previous_clear"));
        clearPrevious.Click += (_, _) => ClearPrevious();
        previous.Content = new StackPanel
        {
            Spacing = 8,
            Children = { Label(Text("previous_note"), LeserpentTheme.Muted), previousText, clearPrevious },
        };
        form.Children.Add(previous);
    }

    private void RefreshComparisonActions()
    {
        // Leave selection edits and history available, but don't overlap reads or file pickers.
        var idle = !busy && !lifetime.IsCancellationRequested;
        foreach (var picker in pickers) picker.IsEnabled = idle;
        compare.IsEnabled = idle;
        compareVerify.IsEnabled = idle && pendingReview == null;
        cancelComparison.IsVisible = pendingComparison is { IsCancellationRequested: false };
        RefreshContinuation(idle);
        RefreshRestart();
    }

    private async Task<SavedComparison?> CompareAndVerifyAsync()
    {
        var result = await CompareAsync();
        if (result == null || !ReferenceEquals(displayed, result.Timeline)) return null;
        await (reviewTask = ReviewTimelineAsync(visitTimeline));
        return ReferenceEquals(displayed, result.Timeline) ? result : null;
    }

    private void RetireComparison(bool inputChanged)
    {
        changed.IsVisible = inputChanged && (changed.IsVisible || pendingComparison != null
            || currentSummary != null || summary.Text is { Length: > 0 });
        // Only the reader's finally releases the slot, even after a same-value edit.
        pendingComparison?.Cancel();
        if (currentSummary == null) return;
        priorChecks = checks?.Anchor();
        previousText.Text = currentSummary;
        AutomationProperties.SetName(previousText, $"{Text("previous")}: {currentSummary}");
        previous.IsExpanded = false;
        previous.IsVisible = true;
        currentSummary = null;
    }

    private void ClearPrevious()
    {
        ForgetPriorChecks();
        previous.IsExpanded = previous.IsVisible = false;
        previousText.Text = "";
        AutomationProperties.SetName(previousText, "");
    }

    // Keep only a rendered observation, not the inputs, session, rule, visit or receipt.
    private string ComparisonSummary(SavedComparison result)
    {
        string SideSummary(string name, SavedSource source)
        {
            if (source.Capture is not { } c) return $"{name}   {SourceProblem(source) ?? Text(source.Status)}";
            var span = c.Facts is { FirstMs: { } start, LastMs: { } end } facts
                ? $"{Text("span")}   ·   {facts.Count}\n{Utc(start)}   …   {Utc(end)}"
                : Text("unknown_span");
            return $"{name}   {Text(source.Status)}   ·   {Text("scope")}   {c.ScopeSha256[..12]}\n{span}\n" +
                $"{Text("counts")}   received   {c.Received}   retained   {c.Retained}\n" +
                $"ring_dropped   {c.Kernel.RingDropped}   userspace_dropped   {c.UserspaceDropped}";
        }

        var lines = timeline.Children.OfType<TextBlock>().Select(row => row.Text);
        return $"{Text(result.Assessment)}\n{string.Join("\n", lines)}\n\n" +
            $"{SideSummary("A", result.Left)}\n\n{SideSummary("B", result.Right)}";
    }
}
