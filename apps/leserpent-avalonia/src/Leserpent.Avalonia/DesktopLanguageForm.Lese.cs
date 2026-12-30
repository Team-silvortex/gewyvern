using Avalonia.Controls;
using Avalonia.Threading;

internal sealed partial class DesktopLanguageForm
{
    // Only the host can supply an already chosen stream. No file name enters the action contract.
    internal Func<CancellationToken, Task<Stream?>>? LesePicker { get; set; }

    internal string LesePreference => (languageBox.SelectedItem as DesktopLanguageChoice)?.Preference ?? "";
    internal string LeseSource => (languagePackSourceBox.SelectedItem as DesktopLanguagePackSource)?.SourceId ?? "";
    internal string[] LeseSources => languagePackSources.Select(source => source.SourceId).ToArray();
    internal bool LeseInstalled => languageBox.SelectedItem is DesktopLanguageChoice choice
        && !choice.Locale.BuiltIn && localization.IsLanguagePackInstalled(choice.Locale.Locale);
    internal bool LeseBusy => languagePackOperationInProgress || OpenMenu != null;
    internal bool LeseRetired => lifetime.IsCancellationRequested;
    internal long LeseRevision { get; private set; }

    internal async Task<string> ApplyLeseAsync(string action, string value)
    {
        Dispatcher.UIThread.VerifyAccess();
        if (LeseRetired || TopLevel.GetTopLevel(this) is not Window { IsVisible: true } window)
            return "stale";

        Control? target = action switch
        {
            "language-select" => languageBox,
            "language-pack-source" => languagePackSourceBox,
            "language-pack-install" => installLanguagePackButton,
            "language-pack-download" => downloadLanguagePackButton,
            "language-pack-remove" => removeLanguagePackButton,
            "language-apply" => applyButton,
            "language-cancel" => cancelButton,
            _ => null,
        };
        if (target is null || (target is ComboBox ? string.IsNullOrEmpty(value) : value != ""))
            return "invalid";
        if (TopLevel.GetTopLevel(target) != window) return "stale";
        if (OpenMenu != null || !target.IsEffectivelyEnabled || !target.IsEffectivelyVisible
            || (languagePackOperationInProgress && target != cancelButton))
            return "disabled";

        var saved = localization.Preference;
        switch (action)
        {
            case "language-select":
                var choice = review.Choices.FirstOrDefault(item => item.Preference == value);
                if (choice is null) return "invalid";
                languageBox.SelectedItem = choice;
                if (LeseRetired || LeseBusy || LesePreference != value) return "stale";
                return localization.Preference == saved && reviewText.Text == review.Describe(choice)
                    && applyButton.IsEnabled == CanApply(choice) ? "applied" : "unknown";

            case "language-pack-source":
                var source = languagePackSources.FirstOrDefault(item => item.SourceId == value);
                if (source is null) return "invalid";
                languagePackSourceBox.SelectedItem = source;
                if (LeseRetired || LeseBusy || LeseSource != value) return "stale";
                return ReferenceEquals(languagePackSourceBox.SelectedItem, source) ? "applied" : "unknown";

            case "language-pack-install":
                return await InstallLanguagePackAsync();
            case "language-pack-download":
                return await DownloadSelectedLanguagePackAsync();
            case "language-pack-remove":
                return RemoveSelectedLanguagePack();

            case "language-apply":
                if (!CanApply(languageBox.SelectedItem as DesktopLanguageChoice)) return "disabled";
                var preference = LesePreference;
                ApplySelection();
                if (!LeseRetired && localization.Preference == saved && statusText.IsVisible) return "failed";
                return LeseRetired && !window.IsVisible && localization.Preference == preference
                    ? "applied" : "unknown";

            case "language-cancel":
                CancelSelection();
                return LeseRetired && !window.IsVisible && localization.Preference == saved
                    ? "applied" : "unknown";
            default:
                return "invalid";
        }
    }
}
