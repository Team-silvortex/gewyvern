using System.Globalization;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;

internal sealed partial class SavedEvidenceWindow
{
    private readonly Decorator results = new() { IsVisible = false };
    private readonly Button pickRule = new();
    private readonly Button clearRule = new();
    private readonly TextBlock cutoffHint = Label("", LeserpentTheme.Muted);
    private readonly StackPanel cutoffField = new() { Spacing = 6 };

    // A visit may still publish its result after the reader has moved elsewhere.
    private object? revealRequest;

    private bool CanReveal(object request) =>
        IsActive && !lifetime.IsCancellationRequested && ReferenceEquals(request, revealRequest);

    private static Grid Pair(Control first, Control second)
    {
        var grid = new Grid
        {
            ColumnDefinitions = new ColumnDefinitions("*,*"),
            RowDefinitions = new RowDefinitions("Auto,Auto"),
            ColumnSpacing = 12,
            Children = { first, second },
        };
        Grid.SetColumn(second, 1);
        grid.SizeChanged += (_, e) =>
        {
            var stacked = e.NewSize.Width < 680;
            grid.RowSpacing = stacked ? 12 : 0;
            Grid.SetColumnSpan(first, stacked ? 2 : 1);
            Grid.SetColumnSpan(second, stacked ? 2 : 1);
            Grid.SetColumn(second, stacked ? 0 : 1);
            Grid.SetRow(second, stacked ? 1 : 0);
        };
        return grid;
    }

    private static Border PanelFor(Control child) => new()
    {
        Background = LeserpentTheme.Panel, BorderBrush = LeserpentTheme.PanelBorder,
        BorderThickness = new Thickness(1), CornerRadius = new CornerRadius(12),
        Padding = new Thickness(14), Child = child,
    };

    private Border ResultCard(Side side) => PanelFor(new StackPanel
    {
        Spacing = 8,
        Children = { LocalLabel(() => $"{side.Name}   /   {Text("source_details")}", LeserpentTheme.Muted), side.Result },
    });

    private TextBlock FieldLabel(TextBox input, Func<string> name, int size = 14)
    {
        var label = LocalLabel(name, LeserpentTheme.Primary, size);
        AutomationProperties.SetLabeledBy(input, label);
        return label;
    }

    private static void Caption(Button button, string id, string caption, string? context = null)
    {
        Identify(button, id, context == null ? caption : $"{context}: {caption}");
        if (button.Content is TextBlock label) label.Text = caption;
        else
        {
            button.MinHeight = 36;
            button.Content = new TextBlock { Text = caption, TextWrapping = TextWrapping.Wrap };
        }
    }

    private static WrapPanel Actions(params Button[] buttons)
    {
        var actions = new WrapPanel { ItemSpacing = 8, LineSpacing = 6 };
        foreach (var button in buttons) actions.Children.Add(button);
        return actions;
    }

    private void AddFilters()
    {
        BindLabels(() => Identify(since, "since", Text("since")));
        since.PlaceholderText = "yyyy-MM-dd HH:mm:ss.fff";
        since.PlaceholderForeground = LeserpentTheme.Muted;
        Identify(cutoffHint, "since-hint", "");
        WatchInput(since);
        cutoffField.Children.Add(FieldLabel(since, () => Text("since")));
        cutoffField.Children.Add(since);
        cutoffField.Children.Add(cutoffHint);
        var rule = pickRule;
        pickers.Add(rule);
        BindLabels(() =>
        {
            Caption(rule, "rule", Text("rule"));
            Caption(clearRule, "rule-clear", locale.Text(DesktopTextKey.Clear), Text("rule"));
        });
        rule.Click += async (_, e) => await PickConditionAsync(e, "rule", "rule", "lese", SelectRule);
        clearRule.Click += (_, _) => SelectRule(null);
        ruleFile.IsVisible = false;
        var ruleField = new StackPanel
        {
            Spacing = 6, VerticalAlignment = VerticalAlignment.Bottom,
            Children = { Actions(rule, clearRule), ruleFile },
        };
        form.Children.Add(Pair(cutoffField, ruleField));
    }

    private bool TryCutoff(out long? cutoff) => TryCutoff(since.Text, out cutoff);

    // Accept exactly the UTC text shown in the source rows. Do not infer a
    // local time zone, a date order, or a unit from the number of digits.
    private static bool TryCutoff(string? text, out long? cutoff)
    {
        var raw = text?.Trim();
        if (raw == null || !raw.Contains('-'))
            return SavedEvidenceClient.TryParseCutoff(raw, out cutoff);
        var stamp = raw.EndsWith(" UTC", StringComparison.Ordinal) ? raw[..^4] : raw;
        if (stamp.Length is 19 or 23 && DateTimeOffset.TryParseExact(stamp,
                stamp.Length == 19 ? "yyyy-MM-dd HH:mm:ss" : "yyyy-MM-dd HH:mm:ss.fff",
                CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal,
                out var value) && value >= DateTimeOffset.UnixEpoch)
        {
            cutoff = value.ToUnixTimeMilliseconds();
            return true;
        }
        cutoff = null;
        return false;
    }

    private long? ReadCutoff() => TryCutoff(out var cutoff) ? cutoff
        : throw new InvalidDataException("Invalid cutoff");

    private (TextBox Field, string Key)? InputError()
    {
        if (left.RecordFields.IsVisible && (!left.HasRevision || !right.HasRevision))
            return (left.HasRevision ? right.Revision : left.Revision, "revision_required");
        return TryCutoff(out _) ? null : (since, "cutoff_invalid");
    }

    private async Task<SavedComparison?> CompareFromFormAsync(bool verify)
    {
        if (!CanCompare || reviewOwner == ReviewOwner.Returning) return null;
        var epoch = reviewEpoch;
        var request = new object();
        var result = await (verify ? CompareAndVerifyAsync(request) : CompareAsync(LeseTestReader, reveal: request));
        // Do not scroll a person away from a later visit or an edit in progress.
        if (epoch != reviewEpoch || !CanReveal(request)
            || string.IsNullOrEmpty(summary.Text) || changed.IsVisible) return result;
        if (InputError() is { } issue)
        {
            ShowProblem(issue.Field);
            return result;
        }
        if (result != null && !ReferenceEquals(result.Timeline, displayed)) return result;
        UpdateLayout();
        if (verify && reviewResult.IsVisible) reviewResult.BringIntoView();
        else if (timeline.IsVisible) RevealComparison(returning: false);
        else summary.BringIntoView();
        return result;
    }

    private void RevealReviewFeedback(object request, bool complete)
    {
        if (!CanReveal(request)) return;
        if (!complete && InputError() is { } issue && summaryKey == issue.Key)
        {
            ShowProblem(issue.Field);
            return;
        }
        var feedback = complete ? progress : reviewResult.IsVisible ? reviewResult : summary;
        if (string.IsNullOrEmpty(feedback.Text)) return;
        // Both the form and the dock can resize when the action finishes.
        UpdateLayout();
        if (complete) RevealComparison(returning: true);
        else feedback.BringIntoView();
    }

    private void RevealComparison(bool returning)
    {
        // Do not hide the conclusion to make room for optional details.
        // On return, the completed checklist is the primary feedback.
        var start = summary.Bounds.Top;
        var height = reviewBody.Viewport.Height;
        if (returning && progress.Bounds.Bottom - start > height)
            start = cutoffExplanation.IsVisible && progress.Bounds.Bottom - cutoffExplanation.Bounds.Top <= height
                ? cutoffExplanation.Bounds.Top : progress.Bounds.Top;
        var end = returning ? progress.Bounds.Bottom : timeline.Bounds.Bottom;
        foreach (var row in new Control[] { cutoffExplanation, progress, why })
            if (row.IsVisible && row.Bounds.Bottom - start <= height)
                end = Math.Max(end, row.Bounds.Bottom);
        form.BringIntoView(new Rect(0, start, form.Bounds.Width, Math.Min(height, end - start)));
    }

    private void ShowProblem(TextBox input)
    {
        input.Focus();
        UpdateLayout();
        var group = input == since ? cutoffField : input == left.Revision ? left.RecordFields : right.RecordFields;
        var hint = input == since ? cutoffHint : input == left.Revision ? left.RevisionHint : right.RevisionHint;
        var start = input == since ? 0 : input.Bounds.Y;
        group.BringIntoView(new Rect(0, start, group.Bounds.Width, hint.Bounds.Bottom - start));
    }

    private void RefreshInputs()
    {
        clearRule.IsEnabled = rulePath != null;
        var valid = TryCutoff(out var cutoff);
        cutoffHint.Text = !valid ? Text("cutoff_invalid")
            : cutoff is not long ms ? ""
            : since.Text?.Contains('-') == true ? $"{ms.ToString(CultureInfo.InvariantCulture)} Unix ms"
            : $"{Utc(ms)} UTC";
        cutoffHint.Foreground = valid ? LeserpentTheme.Muted : LeserpentTheme.ErrorText;
        cutoffHint.IsVisible = cutoffHint.Text.Length != 0;
        AutomationProperties.SetHelpText(since, cutoffHint.Text);
        RefreshSide(left);
        RefreshSide(right);

        void RefreshSide(Side side)
        {
            side.ClearFile.IsEnabled = side.Path != null;
            side.ClearRecord.IsEnabled = side.RecordPath != null;
            var invalid = side.RecordFields.IsVisible && !side.HasRevision;
            var hint = invalid ? Text("revision_hint") : "";
            side.RevisionHint.Text = hint;
            side.RevisionHint.IsVisible = invalid;
            AutomationProperties.SetHelpText(side.Revision, hint);
        }
    }
}
