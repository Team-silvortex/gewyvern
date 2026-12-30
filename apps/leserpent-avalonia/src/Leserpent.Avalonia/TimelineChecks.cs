using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

// For the local reviewer only. It describes the current work, never authorizes a visit.
internal sealed record TimelineWork(int SchemaVersion, string[] UnchangedSources, string[] StillSupported,
    string[] CheckedNow, string[] Pending, string[] NoLongerCheckable);

// Local explanations describe the decision at reread, not a new receipt.
// They are not part of the checklist, saved basis or a provider's card.
internal enum ReviewReason
{
    SameSpan, SameGap, Clock, Reselected, Changed, Unmatched, Added, Unconfirmed, Conditions, Removed,
}
internal readonly record struct ReviewDecision(string Row, ReviewReason Reason, string? Side = null);

// A stamp is a dependency of a checked row, never a receipt. The selection
// occurrences are process-local: only an explicit restore can bind fresh ones.
internal sealed record TimelineStamp(string Row, string? Basis);
internal sealed record TimelineBasis(string? Left, string? Right, TimelineStamp[] Rows);
internal sealed record TimelineAnchor(object Left, object Right, TimelineBasis Basis)
{
    internal static (bool A, bool B) Requires(string row) => row switch
    {
        "timeline.recorded" => (true, true),
        "timeline.gap_a" => (true, false),
        "timeline.gap_b" => (false, true),
        _ => (false, false),
    };

    internal static bool Applies(string row, bool sameA, bool sameB)
    {
        var (a, b) = Requires(row);
        return (a || b) && (!a || sameA) && (!b || sameB);
    }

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
    internal ReviewDecision[] Decisions { get; private set; } = [];
    internal (long? A, long? B) BeforeCutoffMs { get; }
    internal string[] Kept => rows.Where(kept.Contains).ToArray();
    internal string[] Done => rows.Where(done.Contains).ToArray();
    internal string[] Pending => rows.Where(row => !Covered(row)).ToArray();
    internal TimelineWork Work => new(1, Unchanged, Kept, Done, Pending, Removed);
    internal bool ShowProgress { get; private set; }
    internal void KeepProgressVisible() => ShowProgress = true;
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
        BeforeCutoffMs = (Lead(comparison.Left, view.LeftGap), Lead(comparison.Right, view.RightGap));
        dependencies = rows.ToDictionary(row => row, ForRow);
        // A saved draft can carry selections but no earlier checklist.
        if (prior is { Basis.Rows.Length: > 0 }) Reassess(prior);

        long? Lead(SavedSource source, string? gap) =>
            gap == "before_cutoff" && comparison.SinceMs is { } cutoff
                && source.Capture is { BeforeCutoff: true, Facts.LastMs: { } last }
                && last >= 0 && last < cutoff ? cutoff - last : null;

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

    private void Reassess(TimelineAnchor prior)
    {
        var a = Difference(selectionA, prior.Left, left, prior.Basis.Left);
        var b = Difference(selectionB, prior.Right, right, prior.Basis.Right);
        if (a == null) Unchanged = ["A"];
        if (b == null) Unchanged = [.. Unchanged, "B"];
        Removed = prior.Basis.Rows.Select(item => item.Row).Except(rows).ToArray();
        var decisions = new List<ReviewDecision>();
        foreach (var row in rows)
        {
            if (row == "timeline.clock")
            {
                decisions.Add(new(row, ReviewReason.Clock));
                continue;
            }
            var old = prior.Basis.Rows.FirstOrDefault(item => item.Row == row);
            if (old == null)
            {
                decisions.Add(new(row, ReviewReason.Added));
                continue;
            }
            var (needsA, needsB) = TimelineAnchor.Requires(row);
            if (!TimelineAnchor.Applies(row, a == null, b == null))
            {
                if (needsA && a is { } first) decisions.Add(new(row, first, "A"));
                if (needsB && b is { } second) decisions.Add(new(row, second, "B"));
                continue;
            }
            if (old.Basis == null) decisions.Add(new(row, ReviewReason.Unconfirmed));
            else if (old.Basis != dependencies[row]) decisions.Add(new(row, ReviewReason.Conditions));
            else
            {
                kept.Add(row);
                decisions.Add(new(row, row == "timeline.recorded" ? ReviewReason.SameSpan : ReviewReason.SameGap));
            }
        }
        Decisions = [.. decisions, .. Removed.Select(row => new ReviewDecision(row, ReviewReason.Removed))];

        static ReviewReason? Difference(object now, object then, string? mark, string? old)
        {
            if (!ReferenceEquals(now, then)) return ReviewReason.Reselected;
            if (mark == null || old == null) return ReviewReason.Unmatched;
            return mark == old ? null : ReviewReason.Changed;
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
        Decisions = [];
    }
}
