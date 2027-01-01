using Avalonia.Controls;

// An option is a position in one visible selector for one desktop reply.
// Names, addresses, runtime IDs and session material stay in the window.
internal sealed record DesktopLeseOptions(string[] Handles, int Total, int SelectedIndex);
internal sealed record DesktopLeseSide(DesktopLeseOptions Daemons, DesktopLeseOptions Instances);
internal sealed record DesktopLeseSources(bool Live, DesktopLeseSide? A, DesktopLeseSide? B);

internal sealed partial class SavedEvidenceWindow
{
    private bool LeseSourceReady => !ProtocolActive && reviewOwner == ReviewOwner.Ready
        && !LeseBusy && !attached && !restartBlocked && offered == null && prepared == null
        && LeseControl(live);

    internal sealed class LeseOffer
    {
        private const int MaxOffered = 128;
        private sealed record Target(Side Side, object Selection, ComboBox Box, int Position, object Item);
        private readonly Dictionary<string, Target> targets = new(StringComparer.Ordinal);
        internal DesktopLeseSources? Visible { get; }
        internal object Channel { get; }

        internal LeseOffer(SavedEvidenceWindow window, object channel)
        {
            Channel = channel;
            if (!window.LeseSourceReady) return;
            DesktopLeseOptions Describe(Side side, ComboBox box, string prefix)
            {
                // Do not imply that a bounded preview is the entire list.
                var handles = new List<string>();
                if (window.LeseControl(box))
                {
                    for (var i = 0; i < Math.Min(box.ItemCount, MaxOffered); i++)
                    {
                        if (box.Items[i] is not { } item) break;
                        var key = prefix + Guid.NewGuid().ToString("N");
                        targets.Add(key, new(side, side.Selection, box, i, item));
                        handles.Add(key);
                    }
                }
                return new(handles.ToArray(), box.ItemCount, box.SelectedIndex);
            }
            DesktopLeseSide Read(Side side) =>
                new(Describe(side, side.Daemons, "d"), Describe(side, side.Choices, "i"));
            Visible = window.SavedMode ? new(false, null, null) : new(true, Read(window.left), Read(window.right));
        }

        internal string Select(SavedEvidenceWindow window, string action, string side, string key)
        {
            if (window.SavedMode || Visible?.Live != true) return "disabled";
            var source = side == "A" ? window.left : window.right;
            var box = action == "review-select-daemon" ? source.Daemons : source.Choices;
            if (!targets.TryGetValue(key, out var target) || target.Side != source || target.Box != box
                || source.Selection != target.Selection || box.ItemCount <= target.Position
                || !ReferenceEquals(box.Items[target.Position], target.Item)
                || target.Item is HubCaptureChoice choice && !ReferenceEquals(choice.Group, source.Daemons.SelectedItem))
                return "stale";
            if (!window.LeseControl(box)) return "disabled";
            box.SelectedIndex = target.Position;
            return ReferenceEquals(box.SelectedItem, target.Item) && !window.SavedMode ? "applied" : "superseded";
        }
    }
}
