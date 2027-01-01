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
    private SavedComparison? renderedComparison;
    private Observation? previousObservation;

    private void AddComparisonActions()
    {
        BindLabels(() =>
        {
            Caption(compare, "submit", Text("open"));
            Caption(compareVerify, "compare-verify", Text("compare_verify"));
            AutomationProperties.SetHelpText(compareVerify, Text("compare_verify_note"));
            cancelComparison.Content = locale.Text(DesktopTextKey.Cancel);
            Identify(cancelComparison, "cancel", $"{Text("open")}: {cancelComparison.Content}");
            changed.Text = Text("changed");
            Identify(changed, "changed", Text("changed"));
            previous.Header = Text("previous");
            Identify(previous, "previous", Text("previous"));
            clearPrevious.Content = Text("previous_clear");
            Identify(clearPrevious, "previous-clear", Text("previous_clear"));
        });
        compare.Click += async (_, e) => await OnClick(e, CompareFromFormAsync(false));
        compareVerify.Click += async (_, e) =>
        {
            if (!CanReview || combinedTask is { IsCompleted: false }) return;
            var task = combinedTask = OnClick(e, CompareFromFormAsync(true));
            try { await task; }
            finally { if (ReferenceEquals(combinedTask, task)) combinedTask = null; }
        };
        cancelComparison.Click += (_, _) =>
        {
            if (pendingComparison is not { IsCancellationRequested: false }) return;
            RetireLeseRead();
            InvalidateComparison(inputChanged: false);
            SetSummary("cancelled");
        };
        form.Children.Add(Actions(compare, compareVerify, cancelComparison));
        form.Children.Add(LocalLabel(() => Text("compare_verify_note"), LeserpentTheme.Muted));
        changed.IsVisible = false;
        form.Children.Add(changed);

        Identify(previousText, "previous-summary", "");
        clearPrevious.Click += (_, _) => ClearPrevious();
        previous.Content = new StackPanel
        {
            Spacing = 8,
            Children = { LocalLabel(() => Text("previous_note"), LeserpentTheme.Muted), previousText, clearPrevious },
        };
        form.Children.Add(previous);
    }

    private void RefreshComparisonActions()
    {
        foreach (var picker in pickers) picker.IsEnabled = CanPick;
        compare.IsEnabled = CanCompare && reviewOwner != ReviewOwner.Returning;
        compareVerify.IsEnabled = CanReview;
        cancelComparison.IsVisible = pendingComparison is { IsCancellationRequested: false };
        RefreshContinuation();
        RefreshTakeover();
        RefreshRestart();
    }

    private async Task<SavedComparison?> CompareAndVerifyAsync(object reveal)
    {
        var epoch = reviewEpoch;
        var result = await CompareAsync(reveal: reveal);
        if (epoch != reviewEpoch || result == null || !ReferenceEquals(displayed, result.Timeline)) return null;
        var report = await (reviewTask = ReviewTimelineAsync(visitTimeline));
        return report != null && epoch == reviewEpoch && ReferenceEquals(displayed, result.Timeline) ? result : null;
    }

    private void RetireComparison(bool inputChanged)
    {
        if (inputChanged) revealRequest = null;
        changed.IsVisible = inputChanged && (changed.IsVisible || pendingComparison != null
            || renderedComparison != null || summaryKey.Length > 0);
        // Only the reader's finally releases the slot, even after a same-value edit.
        pendingComparison?.Cancel();
        if (renderedComparison == null) return;
        priorChecks = checks?.Anchor();
        previousAnswer = currentAnswer is { } answer ? new(answer.Assessment, answer.Timeline) : null;
        previousObservation = Observe(renderedComparison);
        renderedComparison = null;
        RefreshHistory();
        previous.IsExpanded = false;
        previous.IsVisible = true;
    }

    private void ClearPrevious()
    {
        previousAnswer = null;
        previousObservation = null;
        ForgetPriorChecks();
        previous.IsExpanded = previous.IsVisible = false;
        previousText.Text = "";
        AutomationProperties.SetName(previousText, "");
    }

    // Keep only the visible parts of the prior observation. A language switch
    // must not need the old inputs, identities, rule, session or receipt.
    private sealed record SideObservation(string Status, string? Scope = null, string? Span = null, string? Counts = null);
    private sealed record Observation(string Assessment, SavedTimeline Timeline, SideObservation A, SideObservation B);

    private static Observation Observe(SavedComparison result)
    {
        static SideObservation Project(SavedSource source)
        {
            if (source.Capture is not { } c) return new(SourceProblemKey(source) ?? source.Status);
            var span = c.Facts is { FirstMs: { } start, LastMs: { } end } facts
                ? $"{facts.Count}\n{Utc(start)}   …   {Utc(end)}" : null;
            return new(source.Status, c.ScopeSha256[..12], span,
                $"received   {c.Received}   retained   {c.Retained}\n" +
                $"ring_dropped   {c.Kernel.RingDropped}   userspace_dropped   {c.UserspaceDropped}");
        }
        return new(result.Assessment, result.Timeline, Project(result.Left), Project(result.Right));
    }

    private string ComparisonSummary(Observation observation)
    {
        string SideSummary(string name, SideObservation side)
        {
            var status = $"{name}   {Text(side.Status)}";
            if (side.Scope == null) return status;
            var span = side.Span == null ? Text("unknown_span") : $"{Text("span")}   ·   {side.Span}";
            return $"{status}   ·   {Text("scope")}   {side.Scope}\n{span}\n{Text("counts")}   {side.Counts}";
        }
        var lines = new List<string>();
        TimelineLines(observation.Timeline, (_, line, _) => lines.Add(line));
        return $"{Text(observation.Assessment)}\n{string.Join("\n", lines)}\n\n" +
            $"{SideSummary("A", observation.A)}\n\n{SideSummary("B", observation.B)}";
    }

    private void RefreshHistory()
    {
        if (previousObservation == null) return;
        previousText.Text = ComparisonSummary(previousObservation);
        AutomationProperties.SetName(previousText, $"{Text("previous")}: {previousText.Text}");
    }
}
