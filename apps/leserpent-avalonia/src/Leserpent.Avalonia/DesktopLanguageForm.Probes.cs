using Avalonia;
using Avalonia.Automation;
using Avalonia.Automation.Peers;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;

internal sealed partial class DesktopLanguageForm
{
    public void VerifyAccessibility()
    {
        var ids = new HashSet<string>(StringComparer.Ordinal);
        if (review.Choices.Count != 31
            || auditedControls.Count != 11
            || auditedControls.Any(control =>
                string.IsNullOrWhiteSpace(AutomationProperties.GetAutomationId(control))
                || string.IsNullOrWhiteSpace(AutomationProperties.GetName(control))
                || !ids.Add(AutomationProperties.GetAutomationId(control)!))
            || LeserpentTheme.MinimumTextContrastRatio < 4.5)
        {
            throw new InvalidDataException("desktop language controls drifted");
        }
    }

    public void VerifyLayoutEnvelope()
    {
        foreach (var size in new[] { Compact, DefaultSize, new Size(DefaultSize.Width, 900) })
        {
            Measure(size);
            var desired = DesiredSize;
            if (!double.IsFinite(desired.Width)
                || !double.IsFinite(desired.Height)
                || desired.Width <= 0
                || desired.Height <= 0
                || desired.Width > size.Width
                || desired.Height > size.Height)
            {
                throw new InvalidDataException("desktop language controls exceeded their layout envelope");
            }
        }
    }

    private bool ProbeKey(Key key, KeyModifiers modifiers, Control? target = null)
    {
        var stroke = new KeyEventArgs { RoutedEvent = KeyDownEvent, Key = key, KeyModifiers = modifiers };
        // An unmounted ScrollViewer hasn't attached its content to the visual tree.
        Control origin = target ?? (TopLevel.GetTopLevel(this) == null ? cancelButton : languageBox);
        origin.RaiseEvent(stroke);
        return stroke.Handled;
    }

    private void ProbeFeedbackKeys()
    {
        var draft = languageBox.SelectedItem;
        var preview = reviewText.Text;
        var failure = statusText.Text;
        var saved = localization.Preference;
        foreach (var key in new[] { Key.Down, Key.PageDown, Key.End, Key.Up, Key.PageUp, Key.Home })
        {
            if (!ProbeKey(key, KeyModifiers.None, feedback)
                || ProbeKey(key, KeyModifiers.None, cancelButton))
                throw new InvalidDataException($"Feedback did not confine {key} to its own reading area");
        }
        if (ProbeKey(Key.Down, KeyModifiers.Shift, feedback)
            || languageBox.SelectedItem != draft || localization.Preference != saved
            || reviewText.Text != preview || statusText.Text != failure || lifetime.IsCancellationRequested)
            throw new InvalidDataException("Reading feedback changed the language draft or submitted an action");
    }

    internal static void VerifyDetachedControls()
    {
        VerifyPreferenceRecovery();
        foreach (var locale in DesktopLocalization.OfficialLocales.Where(locale => locale.BuiltIn))
        {
            var local = DesktopLocalization.ForVerification(locale.Locale, "zh-HK");
            var applied = 0;
            var closed = 0;
            var form = new DesktopLanguageForm(local, () => applied++, () => closed++, [], null);
            form.VerifyAccessibility();
            form.ProbeLocalizedFailurePresentation(checkLayout: false);
            form.ProbeFeedbackKeys();
            form.SelectLocale(DesktopLocalization.SystemPreference);
            if (!form.applyButton.IsEnabled
                || !form.coverageText.Text!.Contains("zh-TW", StringComparison.Ordinal)
                || form.reviewText.Text != form.review.Describe(form.review.Choices[0])
                || form.reviewText.Text != AutomationProperties.GetName(form.reviewText))
                throw new InvalidDataException($"Language form did not preview the resolved system locale: {locale.Locale}");
            if (!form.ProbeKey(Key.Escape, KeyModifiers.None) || closed != 1)
                throw new InvalidDataException($"Escape did not reach the language form: {locale.Locale}");
            if (applied != 0 || local.Preference != locale.Locale)
                throw new InvalidDataException("Language draft changed the saved preference on cancellation");
            form.Retire();
            form.applyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (applied != 0 || closed != 1 || local.Preference != locale.Locale)
                throw new InvalidDataException("A closed form accepted a late Apply");
        }
        foreach (var keyboard in new[] { false, true })
        {
            var local = DesktopLocalization.ForVerification(DesktopLocalization.SystemPreference);
            var applied = 0;
            var closed = 0;
            var form = new DesktopLanguageForm(local, () => applied++, () => closed++, [], null);
            form.ProbeSelectionContract(viaShortcut: keyboard);
            if (closed != 1 || applied != 1) throw new InvalidDataException("Language change not applied once");
            form.Retire();
        }
    }

    private static void VerifyPreferenceRecovery()
    {
        var root = Directory.CreateTempSubdirectory("leserpent-review-");
        try
        {
            var path = Path.Combine(root.FullName, "language.json");
            var store = new DesktopLanguagePreferenceStore(path);
            var local = DesktopLocalization.ForVerification(store.Load(), preferenceStore: store);
            var applied = 0;
            var closed = 0;
            var form = new DesktopLanguageForm(local, () => applied++, () => closed++, [], null);
            form.SelectLocale("en");
            var preview = form.reviewText.Text;
            if (!form.applyButton.IsEnabled || File.Exists(path))
                throw new InvalidDataException("Preview wrote or lost an explicit pin");

            // A directory at the file path forces the final replace to fail, even as root.
            Directory.CreateDirectory(path);
            form.applyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            if (closed != 0 || applied != 0 || local.Preference != DesktopLocalization.SystemPreference
                || !form.statusText.IsVisible || string.IsNullOrEmpty(form.statusText.Text)
                || form.statusText.Text != AutomationProperties.GetName(form.statusText)
                || !form.applyButton.IsEnabled || form.reviewText.Text != preview
                || form.languageBox.SelectedItem is not DesktopLanguageChoice { Preference: "en" })
                throw new InvalidDataException("Save failure lost the pending language choice");
            form.ProbeFeedbackKeys();
            Directory.Delete(path);
            if (root.EnumerateFileSystemInfos().Any())
                throw new InvalidDataException("Failed preference commit left an unexpected file");
            if (!form.ProbeKey(Key.Enter, DesktopLanguageReview.ApplyModifier)
                || store.Load() != "en" || local.Preference != "en" || closed != 1 || applied != 1)
                throw new InvalidDataException("Explicit language save did not recover at the original path");
            form.Retire();
        }
        finally
        {
            root.Delete(recursive: true);
        }
    }

    public void ProbeSelectionContract(bool viaShortcut = false)
    {
        if (applyButton.IsEnabled || reviewText.Text != review.Describe(review.Current)
            || !ProbeKey(Key.Enter, DesktopLanguageReview.ApplyModifier) || lifetime.IsCancellationRequested)
            throw new InvalidDataException("Unchanged preference enabled saving");
        SelectLocale("zh-CN");
        if (languageBox.SelectedItem is not DesktopLanguageChoice { Preference: "zh-CN" }
            || !coverageText.Text!.Contains("简体中文", StringComparison.Ordinal)
            || !applyButton.IsEnabled || localization.Preference != DesktopLocalization.SystemPreference
            || !reviewText.Text!.Contains("简体中文", StringComparison.Ordinal)
            || AutomationProperties.GetName(reviewText) != reviewText.Text)
        {
            throw new InvalidDataException("desktop language selector did not expose its choice");
        }
        if (viaShortcut)
        {
            if (TopLevel.GetTopLevel(this) != null)
            {
                languageBox.IsDropDownOpen = true;
                DesktopReadingWindowProbe.Press(this, Key.Enter, DesktopLanguageReview.ApplyModifier);
                if (!languageBox.IsDropDownOpen || lifetime.IsCancellationRequested)
                    throw new InvalidDataException("Apply bypassed the open language menu");
                DesktopReadingWindowProbe.Press(this, Key.Escape);
                if (languageBox.IsDropDownOpen || lifetime.IsCancellationRequested
                    || localization.Preference != DesktopLocalization.SystemPreference)
                    throw new InvalidDataException("Language menu intercepted the wrong action");
                DesktopReadingWindowProbe.VerifyFocus(languageBox);
                var pending = languageBox.SelectedItem;
                languageBox.IsDropDownOpen = true;
                DesktopReadingWindowProbe.Press(this, Key.Down);
                DesktopReadingWindowProbe.Press(this, Key.Enter);
                DesktopReadingWindowProbe.VerifyFocus(languageBox);
                if (languageBox.IsDropDownOpen || languageBox.SelectedItem == pending
                    || lifetime.IsCancellationRequested || localization.Preference != DesktopLocalization.SystemPreference)
                    throw new InvalidDataException("Enter did not select the focused language without applying it");
                SelectLocale("zh-CN");
                DesktopReadingWindowProbe.Press(this, Key.Enter, DesktopLanguageReview.ApplyModifier);
            }
            else if (!ProbeKey(Key.Enter, DesktopLanguageReview.ApplyModifier))
                throw new InvalidDataException("Language shortcut not handled");
        }
        else
        {
            applyButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        if (localization.Preference != "zh-CN"
            || localization.Text(DesktopTextKey.ControlTopology) != "控制拓扑")
        {
            throw new InvalidDataException("desktop language selector did not apply immediately");
        }
    }

    public void ProbeLocalizedFailurePresentation(bool checkLayout = true)
    {
        var selected = languageBox.SelectedItem;
        var saveFailure = localization.Format(
            DesktopTextKey.LanguagePreferenceSaveFailed,
            "fixture");
        languageBox.SelectedItem = null;
        ApplySelection();
        if (statusText.Text != localization.Text(DesktopTextKey.LanguageSelectionRequired)
            || !statusText.IsVisible
            || AutomationProperties.GetName(statusText) != statusText.Text
            || statusText.Foreground is not ISolidColorBrush ink
            || LeserpentTheme.Canvas is not ISolidColorBrush surface
            || LeserpentTheme.ContrastRatio(ink.Color, surface.Color) < 4.5
            || AutomationProperties.GetLiveSetting(statusText) != AutomationLiveSetting.Polite
            || AutomationProperties.GetLiveSetting(reviewText) != AutomationLiveSetting.Polite
            || applyButton.IsEnabled
            || !saveFailure.Contains("fixture", StringComparison.Ordinal)
            || saveFailure.Any(char.IsControl))
        {
            throw new InvalidDataException(
                "desktop language failure presentation was not localized");
        }
        if (checkLayout) VerifyLayoutEnvelope();
        languageBox.SelectedItem = selected;
        if (statusText.IsVisible || !string.IsNullOrEmpty(statusText.Text)
            || AutomationProperties.GetLiveSetting(statusText) != AutomationLiveSetting.Off
            || AutomationProperties.GetName(statusText) != localization.Text(DesktopTextKey.LanguagePreference)
            || applyButton.IsEnabled)
            throw new InvalidDataException("Language selection kept stale feedback");
    }

    internal static DesktopLanguageForm ReadingSample(DesktopLocalization local, bool failed, Action? close = null)
    {
        var form = new DesktopLanguageForm(local, () => { }, close ?? (() => { }), [], null);
        form.SelectLocale(local.Preference == "zh-TW" ? "zh-CN" : "zh-TW");
        if (failed)
        {
            var message = local.Format(DesktopTextKey.LanguagePreferenceSaveFailed, new string('x', 240));
            form.SetStatus(message, failed: true);
            if (AutomationProperties.GetName(form.statusText) != message || !form.applyButton.IsEnabled)
                throw new InvalidDataException("Long feedback lost its accessible text or retry");
        }
        return form;
    }

    internal (ScrollViewer Viewer, TextBlock Text) ReadingArea => (feedback, reviewText);
    internal ScrollViewer FormBody => body;
    internal ComboBox LanguageChoice => languageBox;

    public void ProbeFeedbackNavigation()
    {
        DesktopReadingWindowProbe.VerifyFocus(languageBox);
        DesktopReadingWindowProbe.TabTo(cancelButton);
        DesktopReadingWindowProbe.TabTo(languageBox, reverse: true);
        var saved = localization.Preference;
        var selected = languageBox.SelectedItem;
        var preview = reviewText.Text;
        DesktopReadingWindowProbe.Press(this, Key.PageDown);
        DesktopReadingWindowProbe.VerifyFocus(body);
        if (body.Offset.Y <= 0 || body.Offset.Y >= body.Viewport.Height)
            throw new InvalidDataException("Language settings lost the overlap between pages");
        DesktopReadingWindowProbe.Press(this, Key.PageUp);
        if (body.Offset.Y != 0 || languageBox.SelectedItem != selected || reviewText.Text != preview)
            throw new InvalidDataException("Paging changed the language draft or failed to return");
        DesktopReadingWindowProbe.CheckPaging(body, body, "Language settings");
        DesktopReadingWindowProbe.TabTo(languageBox);
        SetStatus(localization.Format(DesktopTextKey.LanguagePreferenceSaveFailed, new string('x', 900)),
            failed: true);
        UpdateLayout();
        if (feedback.ScrollBarMaximum.Y <= 0 || !feedback.Focusable)
            throw new InvalidDataException("Long feedback cannot receive keyboard focus");
        ProbeReadingReflow();
        DesktopReadingWindowProbe.TabTo(feedback);
        var bodyPosition = body.Offset;
        DesktopReadingWindowProbe.CheckPaging(feedback, feedback, "Language feedback");
        if (body.Offset != bodyPosition || localization.Preference != saved
            || languageBox.SelectedItem != selected || reviewText.Text != preview)
            throw new InvalidDataException("Reading long feedback changed the selection or failed to scroll");
        DesktopReadingWindowProbe.TabTo(languageBox, reverse: true);
        var peer = ControlAutomationPeer.CreatePeerForElement(statusText);
        if (peer?.GetLiveSetting() != AutomationLiveSetting.Polite || peer.GetName() != statusText.Text)
            throw new InvalidDataException("Feedback was not exposed to accessibility");
        body.Offset = body.ScrollBarMaximum;
        UpdateLayout();
        DesktopReadingWindowProbe.VerifyFocus(body);
        DesktopReadingWindowProbe.Press(this, Key.Down);
        if (languageBox.SelectedItem != selected || reviewText.Text != preview)
            throw new InvalidDataException("An offscreen picker consumed a reading key");
        DesktopReadingWindowProbe.TabTo(languageBox);
        DesktopReadingWindowProbe.Press(this, Key.Down);
        if (languageBox.SelectedItem == selected || localization.Preference != saved || !applyButton.IsEnabled
            || statusText.IsVisible || peer.GetLiveSetting() != AutomationLiveSetting.Off)
            throw new InvalidDataException("Changing the draft did not retire feedback safely");
        DesktopReadingWindowProbe.TabTo(cancelButton);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.TabTo(applyButton);
        DesktopReadingWindowProbe.ReleaseSpace(applyButton);
        if (lifetime.IsCancellationRequested || localization.Preference != saved)
            throw new InvalidDataException("Space release on Apply committed a draft without a press");
        DesktopReadingWindowProbe.TabTo(cancelButton, reverse: true);
        DesktopReadingWindowProbe.TabTo(languageBox, reverse: true);
        SelectLocale(saved);
        UpdateLayout();
        if (!languageBox.IsFocused || feedback.Focusable || feedback.Offset.Y != 0)
            throw new InvalidDataException("Short feedback retained a stale keyboard stop");
    }

    private void ProbeReadingReflow()
    {
        var resize = DesktopReadingWindowProbe.TextScaler(this);
        foreach (var percent in new[] { 125, 150, 200, 100 })
        {
            resize(percent);
            DesktopReadingWindowProbe.VerifyFocus(languageBox);
            DesktopReadingWindowProbe.Press(this, Key.PageUp);
            DesktopReadingWindowProbe.Press(this, Key.Home);
            DesktopReadingWindowProbe.CheckPaging(body, body, $"Language form {percent}%");
            DesktopReadingWindowProbe.TabTo(languageBox);
        }
    }

    public void ProbeLanguagePackContract(ReadOnlySpan<byte> payload)
    {
        var installed = InstallLanguagePack(payload);
        if (languageBox.SelectedItem is not DesktopLanguageChoice choice
            || choice.Locale.Locale != installed.Manifest.Locale
            || !localization.IsLanguagePackInstalled(installed.Manifest.Locale)
            || languagePackText.Text
                != localization.Format(
                    DesktopTextKey.LanguagePackInstalled,
                    installed.Manifest.Version)
            || !removeLanguagePackButton.IsEnabled)
        {
            throw new InvalidDataException(
                "desktop language-pack controls did not expose the installed pack");
        }
        DesktopReadingWindowProbe.VerifyFocus(languageBox);
        DesktopReadingWindowProbe.TabTo(languagePackSourceBox);
        languagePackSourceBox.IsDropDownOpen = true;
        DesktopReadingWindowProbe.Press(this, Key.Enter, DesktopLanguageReview.ApplyModifier);
        if (!languagePackSourceBox.IsDropDownOpen || lifetime.IsCancellationRequested)
            throw new InvalidDataException("The open source menu allowed applying a draft");
        DesktopReadingWindowProbe.Press(this, Key.Escape);
        DesktopReadingWindowProbe.VerifyFocus(languagePackSourceBox);
        DesktopReadingWindowProbe.TabTo(downloadLanguagePackButton);
        DesktopReadingWindowProbe.TabTo(installLanguagePackButton);
        DesktopReadingWindowProbe.TabTo(removeLanguagePackButton);
        DesktopReadingWindowProbe.Press(this, Key.Enter);
        if (localization.IsLanguagePackInstalled(installed.Manifest.Locale)
            || removeLanguagePackButton.IsEnabled)
        {
            throw new InvalidDataException(
                "desktop language-pack controls did not remove the selected pack");
        }
        DesktopReadingWindowProbe.VerifyFocus(languageBox);
    }

    public async Task ProbeLanguagePackDownloadContractAsync()
    {
        if (languagePackSources.Count != 1 || downloadLanguagePack is null)
        {
            throw new InvalidDataException(
                "desktop language-pack download probe has no source");
        }
        SelectLocale("pt-BR");
        DesktopReadingWindowProbe.TabTo(languagePackSourceBox);
        DesktopReadingWindowProbe.TabTo(downloadLanguagePackButton);
        var download = DownloadSelectedLanguagePackAsync();
        DesktopReadingWindowProbe.VerifyFocus(body);
        await download;
        DesktopReadingWindowProbe.VerifyFocus(downloadLanguagePackButton);
        var source = languagePackSources[0];
        if (!localization.IsLanguagePackInstalled("pt-BR")
            || !Equals(languagePackSourceBox.SelectedItem, source)
            || statusText.Text is null
            || !statusText.Text.Contains(source.DisplayName, StringComparison.Ordinal)
            || downloadLanguagePackButton.IsEnabled == false)
        {
            throw new InvalidDataException(
                "desktop language-pack catalog download did not reach native controls");
        }
    }

    internal static async Task ProbeLateDownloadAsync(
        Window owner, string root, DesktopLocalization local,
        DesktopLanguagePackSource source, DesktopLanguagePackDownload download)
    {
        foreach (var success in new[] { true, false })
        {
            // A provider can observe cancellation but still complete after a new window opens.
            var gate = new TaskCompletionSource<DesktopLanguagePackDownload>(
                TaskCreationOptions.RunContinuationsAsynchronously);
            var applied = 0;
            var token = CancellationToken.None;
            var retired = new DesktopLanguageWindow(local, () => applied++, [source], (_, _, ct) =>
            {
                token = ct;
                return gate.Task;
            });
            var next = new DesktopLanguageWindow(local, () => applied++);
            try
            {
                retired.Show(owner);
                await DesktopReadingWindowProbe.AwaitInitialFocusAsync(retired, retired.Form.languageBox);
                retired.Form.SelectLocale(download.Locale);
                var pending = retired.Form.DownloadSelectedLanguagePackAsync();
                DesktopReadingWindowProbe.Press(retired.Form, Key.Escape);
                if (retired.IsVisible || pending.IsCompleted || !token.IsCancellationRequested)
                    throw new InvalidDataException("Closing settings did not retire the pending download");

                next.Show(owner);
                await DesktopReadingWindowProbe.AwaitInitialFocusAsync(next, next.Form.languageBox);
                next.Form.SelectLocale("it");
                var draft = next.Form.languageBox.SelectedItem;
                var preview = next.Form.reviewText.Text;
                var previous = local.Preference;
                if (success) gate.SetResult(download);
                else gate.SetException(new IOException("Offline late failure"));
                await pending.WaitAsync(TimeSpan.FromSeconds(2));
                DesktopReadingWindowProbe.VerifyFocus(next.Form.languageBox);
                if (applied != 0 || retired.Form.languagePackOperationInProgress
                    || local.Preference != previous || local.IsLanguagePackInstalled(download.Locale)
                    || DesktopLocalization.ForLanguagePackVerification(root).IsLanguagePackInstalled(download.Locale)
                    || next.Form.statusText.IsVisible || next.Form.languageBox.SelectedItem != draft
                    || next.Form.reviewText.Text != preview)
                    throw new InvalidDataException("A retired download changed the pack store or the new draft");
            }
            finally
            {
                if (retired.IsVisible) retired.Close();
                gate.TrySetCanceled();
                if (next.IsVisible) next.Close();
            }
        }
    }

    public async Task ProbeLanguagePackCancellationContractAsync(string locale)
    {
        if (languagePackSources.Count != 1 || downloadLanguagePack is null)
        {
            throw new InvalidDataException(
                "desktop language-pack cancellation probe has no source");
        }
        SelectLocale(locale);
        DesktopReadingWindowProbe.TabTo(languagePackSourceBox);
        DesktopReadingWindowProbe.TabTo(downloadLanguagePackButton);
        var timeout = DownloadSelectedLanguagePackAsync();
        DesktopReadingWindowProbe.VerifyFocus(body);
        DesktopReadingWindowProbe.TabTo(cancelButton);
        await timeout.WaitAsync(TimeSpan.FromSeconds(2));
        DesktopReadingWindowProbe.VerifyFocus(cancelButton);
        if (!statusText.IsVisible || !downloadLanguagePackButton.IsEnabled)
            throw new InvalidDataException("Timed-out pack operation lost feedback or retry");
        DesktopReadingWindowProbe.TabTo(installLanguagePackButton, reverse: true);
        DesktopReadingWindowProbe.TabTo(downloadLanguagePackButton, reverse: true);
        var reading = DownloadSelectedLanguagePackAsync();
        if (!statusText.IsVisible || statusText.Foreground == LeserpentTheme.ErrorText
            || statusText.Text != localization.Text(DesktopTextKey.LanguagePackDownloading)
            || AutomationProperties.GetName(statusText) != statusText.Text
            || AutomationProperties.GetLiveSetting(statusText) != AutomationLiveSetting.Polite)
            throw new InvalidDataException("Retry kept the previous failure on screen");
        DesktopReadingWindowProbe.VerifyFocus(body);
        if (body.Offset.Y <= 0) throw new InvalidDataException("Expected to start below the form heading");
        DesktopReadingWindowProbe.Press(this, Key.Home);
        await reading.WaitAsync(TimeSpan.FromSeconds(2));
        DesktopReadingWindowProbe.VerifyFocus(body);
        if (statusText.Foreground != LeserpentTheme.ErrorText || !downloadLanguagePackButton.IsEnabled)
            throw new InvalidDataException("Provider cancellation left no retryable feedback");
        if (body.Offset.Y != 0)
            throw new InvalidDataException("Finishing a pack operation reset the user's reading position");
        DesktopReadingWindowProbe.TabTo(languageBox);
        DesktopReadingWindowProbe.TabTo(languagePackSourceBox);
        DesktopReadingWindowProbe.TabTo(downloadLanguagePackButton);
        var pending = DownloadSelectedLanguagePackAsync();
        try
        {
            var active = localization.Preference;
            if (pending.IsCompleted || applyButton.IsEnabled)
                throw new InvalidDataException("Unfinished pack operation allowed a save");
            ApplySelection();
            if (localization.Preference != active || lifetime.IsCancellationRequested)
                throw new InvalidDataException("Busy language settings committed a pending selection");
            DesktopReadingWindowProbe.VerifyFocus(body);
            DesktopReadingWindowProbe.TabTo(cancelButton);
            DesktopReadingWindowProbe.Press(this, Key.Enter);
            if (!lifetime.IsCancellationRequested)
                throw new InvalidDataException("Closing the pack window did not cancel its operation");
        }
        finally
        {
            lifetime.Cancel();
            await pending;
        }
        if (localization.IsLanguagePackInstalled(locale)
            || languagePackOperationInProgress)
        {
            throw new InvalidDataException(
                "desktop language-pack cancellation committed an installation");
        }
    }
}
