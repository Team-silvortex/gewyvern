using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    // Read the actual labels in the fixture window. Only closed vocabulary
    // and the test cutoff distance may leave this probe, never operator text.
    private async Task<string> ProbeReasonsAsync()
    {
        if (displayed == null || checks == null || busy || pendingReview != null)
            throw new InvalidDataException("Expected a settled comparison");
        var work = localWork.Text;
        var expanded = why.IsExpanded;
        var explanations = new List<string>();
        if (why.IsVisible)
        {
            if (why.Header is not TextBlock label || label.Text != Text("why_title")
                || AutomationProperties.GetName(why) != label.Text)
                throw new InvalidDataException("Missing explanation label");
            why.IsExpanded = true;
            await Dispatcher.Yield(DispatcherPriority.Background);
            UpdateLayout();
            CheckComparisonLayout("review explanation", whyText, "why_title");
            if (!whyText.IsEffectivelyVisible || string.IsNullOrEmpty(whyText.Text)
                || AutomationProperties.GetName(whyText) != whyText.Text)
                throw new InvalidDataException("Explanation was not readable");

            string[] targets = ["recorded", "clock", "gap_a", "gap_b"];
            string[] simple = ["span", "gap", "clock", "new", "unconfirmed", "condition", "removed"];
            var names = simple.ToDictionary(key => Text("why_" + key), key => key);
            string Side(string key, string side) => DesktopHubCatalogs.Format(locale, "evidence.why_" + key, side);
            string[] sided = ["changed", "selection", "unmatched"];
            foreach (var key in sided)
            {
                names.Add(Side(key, "A"), $"{key}:A");
                names.Add(Side(key, "B"), $"{key}:B");
                foreach (var other in sided)
                    names.Add($"{Side(key, "A")} {Side(other, "B")}", $"{key}:A+{other}:B");
            }
            foreach (var line in whyText.Text.Split("\n\n"))
            {
                string Prefix(string key) => RowTitle("timeline." + key) + ": ";
                var target = targets.Single(key => line.StartsWith(Prefix(key), StringComparison.Ordinal));
                explanations.Add($"{target}={names[line[Prefix(target).Length..]]}");
            }
            why.IsExpanded = expanded;
        }
        else if (why.IsExpanded || !string.IsNullOrEmpty(whyText.Text)
            || !string.IsNullOrEmpty(AutomationProperties.GetName(whyText)))
            throw new InvalidDataException("Hidden history retained its explanation");

        var result = "why:" + string.Join(',', explanations);
        var (a, b) = checks.BeforeCutoffMs;
        if (a is { } first && b is { } second)
        {
            CheckCutoff(DesktopHubCatalogs.Format(locale, "evidence.why_both", first, second));
            result += FormattableString.Invariant($";cutoff=A:{first},B:{second}");
        }
        else if (a != null || b != null)
        {
            var side = a == null ? "B" : "A";
            var ms = (a ?? b)!.Value;
            CheckCutoff(DesktopHubCatalogs.Format(locale, "evidence.why_cutoff", side, ms));
            result += FormattableString.Invariant($";cutoff={side}:{ms}");
        }
        else if (cutoffExplanation.IsVisible || !string.IsNullOrEmpty(cutoffExplanation.Text)
            || !string.IsNullOrEmpty(AutomationProperties.GetName(cutoffExplanation)))
            throw new InvalidDataException("Old cutoff survived an edit");
        if (localWork.Text != work || pendingReview != null || busy)
            throw new InvalidDataException("Reading the reasons started work");
        return result;

        void CheckCutoff(string expected)
        {
            if (!cutoffExplanation.IsEffectivelyVisible || cutoffExplanation.Text != expected
                || AutomationProperties.GetName(cutoffExplanation) != expected)
                throw new InvalidDataException("Wrong cutoff explanation");
        }
    }
}
