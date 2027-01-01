using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;

internal sealed partial class SavedEvidenceWindow
{
    private readonly TextBlock cutoffExplanation = Label("", LeserpentTheme.Body);
    private readonly TextBlock whyText = Label("", LeserpentTheme.Body);
    private readonly Expander why = new() { HorizontalAlignment = HorizontalAlignment.Stretch };

    // The question "why?" belongs to the reread. A later receipt updates the
    // checklist, not this explanation, and must not collapse it under the reader.
    private void ShowExplanation(bool preserveExpansion = false)
    {
        var note = checks?.BeforeCutoffMs switch
        {
            (long a, long b) => DesktopHubCatalogs.Format(locale, "evidence.why_both", a, b),
            (long a, null) => DesktopHubCatalogs.Format(locale, "evidence.why_cutoff", "A", a),
            (null, long b) => DesktopHubCatalogs.Format(locale, "evidence.why_cutoff", "B", b),
            _ => "",
        };
        cutoffExplanation.Text = note;
        cutoffExplanation.IsVisible = note.Length != 0;
        AutomationProperties.SetName(cutoffExplanation, note);

        var detail = checks == null ? "" : string.Join("\n\n", checks.Decisions
            .GroupBy(item => item.Row)
            .Select(group => $"{RowTitle(group.Key)}: {string.Join(" ", group.Select(Explain))}"));
        if (!preserveExpansion) why.IsExpanded = false;
        why.IsVisible = detail.Length != 0;
        whyText.Text = detail;
        AutomationProperties.SetName(whyText, detail);
    }

    private string Explain(ReviewDecision decision) => decision.Reason switch
    {
        ReviewReason.SameSpan => Text("why_span"),
        ReviewReason.SameGap => Text("why_gap"),
        ReviewReason.Clock => Text("why_clock"),
        ReviewReason.Reselected => DesktopHubCatalogs.Format(locale, "evidence.why_selection", decision.Side!),
        ReviewReason.Changed => DesktopHubCatalogs.Format(locale, "evidence.why_changed", decision.Side!),
        ReviewReason.Unmatched => DesktopHubCatalogs.Format(locale, "evidence.why_unmatched", decision.Side!),
        ReviewReason.Added => Text("why_new"),
        ReviewReason.Unconfirmed => Text("why_unconfirmed"),
        ReviewReason.Conditions => Text("why_condition"),
        ReviewReason.Removed => Text("why_removed"),
        _ => throw new InvalidDataException("Unknown review reason"),
    };
}
