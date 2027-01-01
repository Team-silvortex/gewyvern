using Avalonia.Controls;
using Avalonia.Media;

internal sealed partial class SavedEvidenceWindow
{
    // Repaint existing controls, never replay selection or review gestures.
    private Action? relabel;

    private void BindLabels(Action update)
    {
        update();
        relabel += update;
    }

    private TextBlock LocalLabel(Func<string> value, IBrush color, int size = 14)
    {
        var label = Label("", color, size);
        BindLabels(() => label.Text = value());
        return label;
    }

    private string StatusText(string key) => key switch
    {
        "" => "",
        "lese.busy" => DesktopHubCatalogs.Resolve(locale, key),
        _ => Text(key),
    };

    private void ReviewLanguageChanged(object? sender, EventArgs args)
    {
        if (lifetime.IsCancellationRequested) return;
        relabel?.Invoke();
        PaintProtocol();
        SetSummary(summaryKey);
        SetReviewResult(reviewKey);
        PlanStatus(planKey, planTarget);
        RefreshInputs();
        if (renderedComparison != null) RenderComparison(renderedComparison);
        RefreshHistory();
        ShowExplanation(preserveExpansion: true);
        RefreshPlanner();
    }
}
