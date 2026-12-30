using System.Text;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class HubRuleWindow
{
    internal long LeseRevision { get; private set; }
    internal bool LeseBusy => pending != null;
    internal bool LeseExample => EditorMatches(example);
    internal int LeseSourceBytes => Encoding.UTF8.GetByteCount(editor.Text ?? "");

    private bool EditorMatches(string source)
    {
        // Compare line endings only on readback. The VM sees the actual TextBox text.
        static string Lines(string text) => text.Replace("\r\n", "\n").Replace('\r', '\n');
        var actual = editor.Text ?? "";
        return actual == source || (ValidSource(actual) && Lines(actual) == Lines(source));
    }

    internal async Task<string> ApplyLeseAsync(string action, string value)
    {
        Dispatcher.UIThread.VerifyAccess();
        if (closed || !IsVisible) return "stale";
        Control? target = action switch
        {
            "rule-edit" => editor,
            "rule-run" => run,
            "rule-reset" => reset,
            "rule-close" => close,
            _ => null,
        };
        if (target == null || value == null || (target == editor ? !ValidSource(value) : value != ""))
            return "invalid";
        if (TopLevel.GetTopLevel(target) != this) return "stale";
        if (!target.IsEffectivelyEnabled || !target.IsEffectivelyVisible
            || (target == editor && editor.IsReadOnly)
            || (target == run && !CanRun))
            return "disabled";

        var revision = LeseRevision;
        if (target is Button button) button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        else ReplaceSource(value);

        if (target == close) return closed && !IsVisible ? "applied" : "unknown";
        if (LeseRevision == revision) return "unknown";
        if (target == run)
        {
            // Only this click's start and finish may advance the revision.
            await execution;
            if (closed || !IsVisible || LeseRevision != revision + 2 || LeseBusy) return "stale";
            if (LastResult == null) return "failed";
            return !string.IsNullOrEmpty(result.Text) && run.IsEnabled ? "applied" : "unknown";
        }
        if (closed || !IsVisible || LeseRevision != revision + 1) return "stale";
        return EditorMatches(target == reset ? example : value) && LastResult == null
            && string.IsNullOrEmpty(result.Text) ? "applied" : "unknown";
    }
}
