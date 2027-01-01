using System.Globalization;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    // Only the test host can supply a selection. The action never carries a path.
    internal Func<string, Task<string?>>? LeseTestPicker { get; set; }
    private Func<string[], CancellationToken, Task<SavedComparison>>? LeseTestReader { get; set; }

    private Task<string> PickConditionAsync(RoutedEventArgs e, string key, string title, string extension,
        Action<string> select)
    {
        var task = e is LeseClick && LeseTestPicker is { } fixture
            ? PickAsync(() => fixture(key), select)
            : PickAsync(title, extension, select);
        return OnClick(e, task);
    }

    private static bool ValidLeseAlias(string value)
    {
        static bool Part(string part) => part.Length is >= 1 and <= 96 && char.IsAsciiLetterOrDigit(part[0])
            && part.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '.' or '-');

        return value.Length <= 193 && value.Split('/') is [var first, var second] && Part(first) && Part(second);
    }

    private static bool ValidLeseRevision(string value) =>
        value.Length is >= 1 and <= 20 && value[0] != '0' && value.All(char.IsAsciiDigit)
        && ulong.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out _);

    private async Task<string> ApplyLeseConditionAsync(string action, string value, string? targetSide)
    {
        Dispatcher.UIThread.VerifyAccess();
        var needsSide = action is "review-alias" or "review-revision";
        if (value == null || needsSide != (targetSide != null)) return "invalid_argument";
        var side = (targetSide ?? value) switch { "A" => left, "B" => right, _ => null };
        Control? target = action switch
        {
            "review-verify-records" when value is "on" or "off" => verifyRecords,
            "review-alias" when ValidLeseAlias(value) => side?.Alias,
            "review-revision" when ValidLeseRevision(value) => side?.Revision,
            "review-pick-file" => side?.PickFile,
            "review-clear-file" => side?.ClearFile,
            "review-pick-record" => side?.PickRecord,
            "review-clear-record" => side?.ClearRecord,
            "review-since" when value.Length <= since.MaxLength && value == value.Trim() && TryCutoff(value, out _) => since,
            "review-pick-rule" when value == "" => pickRule,
            "review-clear-rule" when value == "" => clearRule,
            _ => null,
        };
        if (target == null) return "invalid_argument";
        if (lifetime.IsCancellationRequested || live.IsChecked != false || !IsVisible
            || TopLevel.GetTopLevel(target) != this || !target.IsEffectivelyVisible || !target.IsEffectivelyEnabled)
            return "disabled";

        if (target == verifyRecords)
        {
            var enabled = value == "on";
            if (verifyRecords.IsChecked != enabled) verifyRecords.IsChecked = enabled;
            return verifyRecords.IsChecked == enabled ? "applied" : "failed";
        }

        if (target is TextBox input)
        {
            if (input.IsReadOnly) return "disabled";
            input.Text = value;
            return input.Text == value ? "applied" : "failed";
        }

        var button = (Button)target;
        if (button == pickRule || button == side?.PickFile || button == side?.PickRecord)
        {
            if (!CanPick) return "disabled";
            var click = new LeseClick();
            button.RaiseEvent(click);
            return click.Completion is Task<string> task ? await task : "failed";
        }

        button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        var remaining = side == null ? rulePath : button == side.ClearRecord ? side.RecordPath : side.Path;
        return remaining == null ? "applied" : "failed";
    }
}
