using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

// For the local reviewer only. It describes the current work, never authorizes a visit.
internal sealed record TimelineWork(int SchemaVersion, string[] UnchangedSources, string[] StillSupported,
    string[] CheckedNow, string[] Pending, string[] NoLongerCheckable);

// A stamp is a dependency of a checked row, never a receipt. The selection
// occurrences are process-local: only an explicit restore can bind fresh ones.
internal sealed record TimelineStamp(string Row, string? Basis);
internal sealed record TimelineBasis(string? Left, string? Right, TimelineStamp[] Rows);
internal sealed record TimelineAnchor(object Left, object Right, TimelineBasis Basis)
{
    internal static bool Applies(string row, bool sameA, bool sameB) => row switch
    {
        "timeline.recorded" => sameA && sameB,
        "timeline.gap_a" => sameA,
        "timeline.gap_b" => sameB,
        _ => false,
    };

    // Persist the effect of a reselection, not the ephemeral occurrence tokens.
    internal TimelineBasis ForSelections(object a, object b)
    {
        var sameA = ReferenceEquals(a, Left);
        var sameB = ReferenceEquals(b, Right);
        return new(sameA ? Basis.Left : null, sameB ? Basis.Right : null, Basis.Rows
            .Select(row => Applies(row.Row, sameA, sameB) ? row : row with { Basis = null }).ToArray());
    }
}

internal sealed class TimelineChecks
{
    private readonly object selectionA;
    private readonly object selectionB;
    private readonly string? left;
    private readonly string? right;
    private readonly string[] rows;
    private readonly Dictionary<string, string?> dependencies;
    private readonly HashSet<string> kept = [];
    private readonly HashSet<string> done = [];

    internal string[] Unchanged { get; private set; } = [];
    internal string[] Removed { get; private set; } = [];
    internal string[] Kept => rows.Where(kept.Contains).ToArray();
    internal string[] Done => rows.Where(done.Contains).ToArray();
    internal string[] Pending => rows.Where(row => !Covered(row)).ToArray();
    internal TimelineWork Work => new(1, Unchanged, Kept, Done, Pending, Removed);
    internal bool ShowProgress { get; private set; }
    private bool Covered(string row) => kept.Contains(row) || done.Contains(row);

    internal TimelineAnchor Anchor() => new(selectionA, selectionB, new(left, right,
        rows.Select(row => new TimelineStamp(row, Covered(row) ? dependencies[row] : null)).ToArray()));

    internal TimelineChecks(SavedComparison comparison, object selectionA, object selectionB, TimelineAnchor? prior,
        bool followUp = false)
    {
        // Dismissing history must not hide a current, possibly interrupted review.
        ShowProgress = followUp || prior != null;
        this.selectionA = selectionA;
        this.selectionB = selectionB;
        left = Mark(comparison.Left);
        right = Mark(comparison.Right);
        var view = comparison.Timeline;
        rows = TimelinePlanner.Controls(view).ToArray();
        dependencies = rows.ToDictionary(row => row, ForRow);
        if (prior != null)
        {
            var sameA = ReferenceEquals(selectionA, prior.Left) && left != null && left == prior.Basis.Left;
            var sameB = ReferenceEquals(selectionB, prior.Right) && right != null && right == prior.Basis.Right;
            if (sameA) Unchanged = ["A"];
            if (sameB) Unchanged = [.. Unchanged, "B"];
            Removed = prior.Basis.Rows.Select(item => item.Row).Except(rows).ToArray();
            foreach (var (row, stamp) in prior.Basis.Rows)
                if (stamp != null && dependencies.TryGetValue(row, out var current) && current == stamp
                    && TimelineAnchor.Applies(row, sameA, sameB))
                    kept.Add(row);
        }

        string? ForRow(string row)
        {
            var value = TimelinePlanner.RowValue(view, row);
            // A cutoff changes gap eligibility, not the raw event envelope.
            // The clock belongs to this particular pair read, even at equal values.
            var cutoff = value == "before_cutoff" ? comparison.SinceMs : null;
            var basis = row switch
            {
                "timeline.recorded" when left != null && right != null => $"{left}:{right}",
                "timeline.gap_a" => left,
                "timeline.gap_b" => right,
                _ => null,
            };
            return basis == null ? null : Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(
                FormattableString.Invariant($"v1:{row}:{basis}:{cutoff}:{value}"))));
        }
    }

    private static string? Mark(SavedSource source)
    {
        // A missing observation (including a failed binding) has no stable identity.
        if (source.Capture is not { } capture) return null;
        var raw = source with { Capture = capture with { BeforeCutoff = null } };
        var bytes = JsonSerializer.SerializeToUtf8Bytes(raw, SavedEvidenceJson.Default.SavedSource);
        return Convert.ToHexString(SHA256.HashData(bytes));
    }

    internal void Confirm(string row)
    {
        if (!dependencies.ContainsKey(row)) throw new InvalidDataException("Unknown review row");
        kept.Remove(row);
        done.Add(row);
        ShowProgress = true;
    }

    internal void ConfirmTimeline()
    {
        foreach (var row in rows) Confirm(row);
    }

    internal void ForgetPrior()
    {
        kept.Clear();
        Removed = Unchanged = [];
    }
}
