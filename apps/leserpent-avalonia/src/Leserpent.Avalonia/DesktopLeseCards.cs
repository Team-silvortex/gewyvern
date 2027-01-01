using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;

// References are valid for one offer only. Neither names nor daemon/runtime
// identifiers are part of the wire format.
internal sealed record DesktopLeseCard(string Card, bool Local, string Phase, bool CanManage, string[] Rows);
internal sealed record DesktopLeseDestination(string Target, string Kind, string State);

internal sealed partial class HubWindow
{
    private Action<Button, bool>? reportLeseLaunch;
    internal HubRuleWindow? LeseRule { get; private set; }

    internal sealed class LeseCards
    {
        private sealed record Target(DaemonTopologyCard Card, RemoteTopologyState State, Button? Row);
        private readonly Dictionary<string, Target> targets = new(StringComparer.Ordinal);
        private readonly HubWindow hub;

        internal DesktopLeseCard[] Visible { get; }
        internal LeseArrival? Arrival { get; private set; }

        internal LeseCards(HubWindow hub)
        {
            this.hub = hub;
            Visible = hub.LeseProjectionReady
                ? hub.topologyCards.Where(card => card.Root.IsEffectivelyVisible).Select(Describe).ToArray()
                : [];
        }

        private DesktopLeseCard Describe(DaemonTopologyCard card)
        {
            var state = card.State.State;
            string Register(Button? row)
            {
                var key = (row == null ? "c" : "r") + Guid.NewGuid().ToString("N");
                targets.Add(key, new Target(card, state, row));
                return key;
            }
            var rows = card.RuntimeList.Children.OfType<Button>().Where(hub.CanInvoke).Select(Register).ToArray();
            return new(Register(null), card.DaemonId == "local-orchestra", state.Phase.ToString().ToLowerInvariant(),
                card.ManageButton != null && hub.CanInvoke(card.ManageButton), rows);
        }

        internal string Open(IClassicDesktopStyleApplicationLifetime desktop, string action, string key)
        {
            if (!targets.TryGetValue(key, out var target) || (target.Row != null) != (action == "hub-open-runtime"))
                return "stale";
            var card = target.Card;
            // Numeric revisions can repeat; only the original snapshot and rendered
            // row may serve this offer. An unrelated card's refresh is immaterial.
            if (!hub.LeseProjectionReady || !ReferenceEquals(target.State, card.State.State)
                || !card.Root.IsEffectivelyVisible || target.Row is { } row && row.Parent != card.RuntimeList)
                return "stale";
            var button = action switch
            {
                "hub-open-rule" => card.RuleButton,
                "hub-open-daemon" => card.OpenButton,
                "hub-manage" => card.ManageButton,
                "hub-open-runtime" => target.Row,
                _ => null,
            };
            if (button == null || !hub.CanInvoke(button) || hub.reportLeseLaunch != null) return "disabled";
            var runtime = target.Row?.Tag as string;
            if (target.Row != null && string.IsNullOrEmpty(runtime)) return "stale";

            bool? accepted = null;
            hub.reportLeseLaunch = (sender, ok) => { if (sender == button) accepted = ok; };
            try { button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent)); }
            finally { hub.reportLeseLaunch = null; }
            if (accepted == false) return "failed";
            if (action is "hub-open-daemon" or "hub-open-runtime" && accepted != true) return "unknown";

            var others = desktop.Windows.Where(w => w != hub && w.IsVisible).ToArray();
            Arrival = action switch
            {
                "hub-open-rule" when others is [HubRuleWindow rule] && rule == hub.LeseRule && rule.Owner == hub =>
                    new(key, "rule", rule),
                "hub-manage" when others is [DesktopConnectionWindow settings] && settings.Owner == hub =>
                    new(key, "connection", settings),
                "hub-open-daemon" when others is [RemoteMainWindow main] => new(key, "daemon", main),
                "hub-open-runtime" when runtime != null && others.OfType<RemoteMainWindow>().ToArray() is [var session] =>
                    new(key, "runtime", session, session.TrackWorkspace(runtime)),
                _ => null,
            };
            return Arrival?.Read(desktop)?.State switch
            {
                "open" => "applied",
                "pending" => "pending",
                _ => "unknown",
            };
        }
    }

    private bool LeseProjectionReady => !topologyFilterTimer.IsEnabled
        && RemoteRuntimeSearch.Normalize(topologyFilterBox.Text) == projectedFilter;

    // A session can accept a workspace request before its feed is ready.
    // Do not promote that acknowledgement to an open workspace or retry it.
    internal sealed class LeseArrival(string key, string kind, Window window, RemoteMainWindow.WorkspaceReadback? runtime = null)
    {
        internal RemoteMainWindow? ProductOwner => kind == "daemon" ? window as RemoteMainWindow : null;
        internal Window? ManualWindow => kind == "manual-wizard" ? window : null;

        internal DesktopLeseDestination? Read(IClassicDesktopStyleApplicationLifetime desktop)
        {
            if (!window.IsVisible || !desktop.Windows.Contains(window)) return null;
            if (runtime == null || runtime is { Visible: true, Opened: { } opened } && desktop.Windows.Contains(opened))
                return new(key, kind, "open");
            return runtime.Pending ? new(key, kind, "pending") : null;
        }
    }
}
