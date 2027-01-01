using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    // Closing the owned layout / restart samples does not synchronously
    // return native activation to this dialog. Only test foreground reveals
    // after the window manager has actually returned it.
    private async Task AwaitReviewActivationAsync()
    {
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (IsActive) return;
        var ready = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        void ActivatedAgain(object? sender, EventArgs args) => ready.TrySetResult();
        Activated += ActivatedAgain;
        try
        {
            Activate();
            await ready.Task.WaitAsync(TimeSpan.FromSeconds(3));
            await Dispatcher.Yield(DispatcherPriority.Background);
            if (!IsActive) throw new InvalidDataException("Review lost activation before the foreground check");
        }
        catch (TimeoutException)
        {
            throw new InvalidDataException("Review did not regain native activation after closing sample windows");
        }
        finally { Activated -= ActivatedAgain; }
    }

    private void CheckInBody(Control control, string? sample = null)
    {
        if (!control.IsEffectivelyVisible || control.Bounds.Height <= 0
            || control.TranslatePoint(default, reviewBody) is not { } at
            || at.X < -1 || at.Y < -1 || at.X + control.Bounds.Width > reviewBody.Viewport.Width + 1
            || at.Y + control.Bounds.Height > reviewBody.Viewport.Height + 1)
            throw new InvalidDataException($"{sample} outside review viewport: {AutomationProperties.GetAutomationId(control)} "
                + $"{control.TranslatePoint(default, reviewBody)} + {control.Bounds.Size} in {reviewBody.Viewport}; "
                + $"active={IsActive} reveal={revealRequest != null} offset={reviewBody.Offset.Y} "
                + $"focus={FocusManager?.GetFocusedElement()?.GetType().Name}");
    }

    private async Task ProbeProtocolLayoutAsync(string language)
    {
        // Layout only: show a long name and a large difference, not a reader receipt.
        foreach (var mode in new[] { "saved", "dns", "smtp" })
        {
            protocolMode.SelectedIndex = Array.IndexOf(ProtocolModes, mode);
            SetReport(report, new string('x', 72) + ".json");
            if (mode != "saved") protocolCompleted.Text = "18446744073709551615";
            if (mode == "smtp") protocolSecondary.Text = "0";
            protocolAnswer = mode == "smtp"
                ? new(1, "recomputed", new(1, "protocol_review", mode, "gaps", "observed",
                    new(ulong.MaxValue, 3), new("accepted_messages", 0, 1),
                    new("connections", 1, 0, null, true)))
                : new(1, mode == "saved" ? "saved" : "recomputed", new(1, "protocol_review", "dns",
                    "gaps", "gaps", new(ulong.MaxValue, 1), null, new("dns",
                        Udp: new(1, 1, 1, 1, 0, true, false, 1, 1), TcpCandidates: 1, TcpIncomplete: true)));
            ShowProtocolStatus("gaps");
            await Dispatcher.Yield(DispatcherPriority.Background);
            UpdateLayout();
            var scale = DesktopReadingWindowProbe.TextScaler(reviewBody);
            foreach (var percent in DesktopReadabilityProbe.TextScales)
            {
                scale(percent);
                var sample = $"{language} protocol {mode} {percent}%";
                if (!protocolMode.IsEffectivelyVisible || !protocolResult.IsEffectivelyVisible
                    || !diagnose.IsEffectivelyEnabled || string.IsNullOrEmpty(AutomationProperties.GetName(protocolMode)))
                    throw new InvalidDataException($"{sample}: missing protocol controls");
                foreach (var label in reviewBody.GetVisualDescendants().OfType<TextBlock>()
                    .Where(t => t.IsEffectivelyVisible && !string.IsNullOrEmpty(t.Text)))
                {
                    if (label.TranslatePoint(default, reviewBody) is not { } at || at.X < -1
                        || at.X + label.Bounds.Width > reviewBody.Viewport.Width + 1)
                        throw new InvalidDataException($"{sample}: protocol text outside review width");
                    DesktopReadabilityProbe.CheckText(label, sample);
                }
                foreach (var input in CountFields().Where(t => t.IsEffectivelyVisible))
                    if (AutomationProperties.GetLabeledBy(input) is not TextBlock { IsEffectivelyVisible: true })
                        throw new InvalidDataException($"{sample}: missing count label");
            }
            scale(100);
        }
        protocolMode.SelectedIndex = 0;
    }

    private async Task ProbeInputsAsync(string language)
    {
        await Dispatcher.Yield(DispatcherPriority.Background);
        UpdateLayout();
        Button Pick(Side side) => side.Offline.GetVisualDescendants().OfType<Button>()
            .Single(button => AutomationProperties.GetAutomationId(button) == $"evidence-pick-{side.Name}");
        var a = Pick(left);
        var b = Pick(right);
        CheckInBody(a, language);
        CheckInBody(b, language);
        if (left.ClearFile.IsEnabled || right.ClearFile.IsEnabled || clearRule.IsEnabled
            || left.File.Text != Text("unselected") || results.IsVisible || live.IsVisible
            || b.TranslatePoint(default, form)?.Y >= compare.TranslatePoint(default, form)?.Y)
            throw new InvalidDataException($"{language}: unexpected initial selections or action order");

        verifyRecords.IsChecked = true;
        left.Revision.Text = "7";
        right.Revision.Text = "01";
        since.Text = "1797163200136000";
        await Dispatcher.Yield(DispatcherPriority.Background);
        UpdateLayout();
        var scale = DesktopReadingWindowProbe.TextScaler(form);
        foreach (var percent in DesktopReadabilityProbe.TextScales)
        {
            scale(percent);
            var sample = $"{language} input {percent}%";
            CheckComparisonLayout(sample, right.RevisionHint, "offline_note", "revision_hint",
                "cutoff_invalid", "rule", "file", "unselected", "record");
            foreach (var box in new[] { left.Alias, right.Alias, left.Revision, right.Revision, since })
            {
                if (AutomationProperties.GetLabeledBy(box) is not TextBlock { IsEffectivelyVisible: true } label
                    || box.Bounds.Width < 100 || !box.IsEffectivelyVisible || string.IsNullOrEmpty(box.Text))
                    throw new InvalidDataException($"{sample}: missing label or input");
                DesktopReadabilityProbe.CheckText(label, sample);
            }
            if (reviewBody.Extent.Width > reviewBody.Viewport.Width + 1 || left.RevisionHint.IsVisible
                || InputError()?.Field != right.Revision || !cutoffHint.IsVisible)
                throw new InvalidDataException($"{sample}: overflow or ambiguous field errors");
        }
        scale(100);
        verifyRecords.IsChecked = false;
        if (InputError()?.Field != since) throw new InvalidDataException("Hidden revision masked the time error");
        since.Text = "";
        left.Revision.Text = right.Revision.Text = "";
        if (InputError() != null || cutoffHint.IsVisible || right.RevisionHint.IsVisible)
            throw new InvalidDataException("Hidden fields still blocked the review");
    }

    private async Task ProbeInputFeedbackAsync()
    {
        foreach (var (stamp, expected) in new (string, long)[]
        {
            ("1970-01-01 00:00:00", 0),
            ("2026-12-13 12:00:00.136", 1797163200136),
            ("9999-12-31 23:59:59.999 UTC", 253402300799999),
        })
        {
            since.Text = stamp;
            if (InputError() != null || ReadCutoff() != expected)
                throw new InvalidDataException("The UTC cutoff changed its instant");
        }
        foreach (var invalid in new[] { "1969-12-31 23:59:59.999", "2026-02-29 12:00:00",
            "2026-12-13 12:00:00.136+01:00", "2026-12-13 12:00:00.1234", "001", "253402300800000" })
        {
            since.Text = invalid;
            if (InputError()?.Field != since || cutoffHint.Text != Text("cutoff_invalid"))
                throw new InvalidDataException("A malformed or ambiguous cutoff was accepted");
        }

        since.Text = "1797163200136";
        if (cutoffHint.Text != "2026-12-13 12:00:00.136 UTC" || !cutoffHint.IsVisible)
            throw new InvalidDataException("No UTC preview for the entered milliseconds");
        var preview = cutoffHint.Text;
        var milliseconds = await ReadCutoffSampleAsync("Unix ms");
        since.Text = preview;
        if (cutoffHint.Text != "1797163200136 Unix ms" || !cutoffHint.IsVisible)
            throw new InvalidDataException("No milliseconds preview for the entered UTC cutoff");
        var utc = await ReadCutoffSampleAsync("UTC");
        if (utc.LeseCheck != milliseconds.LeseCheck)
            throw new InvalidDataException("Cutoff rule receipts differ for the same instant");
        if (utc != milliseconds)
            throw new InvalidDataException("UTC and Unix milliseconds produced different evidence");
        since.Text = "1797163200136000";
        await AwaitReviewActivationAsync();
        compare.Focus(NavigationMethod.Tab);
        compare.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (summary.Text != Text("cutoff_invalid") || since.Text != "1797163200136000"
            || !since.IsFocused || busy || displayed != null || results.IsVisible
            || AutomationProperties.GetHelpText(since) != cutoffHint.Text)
            throw new InvalidDataException("Overlong cutoff changed or initiated a read");
        CheckInBody(since);
        CheckInBody(cutoffHint);
        since.Text = "";
        compare.Focus(NavigationMethod.Tab);
        if (await CompareFromFormAsync(false) is not { Assessment: "overlapping_facts" } || !results.IsVisible)
            throw new InvalidDataException("Corrected comparison not restored");
        await Dispatcher.Yield(DispatcherPriority.Background);
        CheckInBody(summary);
        if (timeline.Bounds.Bottom - summary.Bounds.Top <= reviewBody.Viewport.Height) CheckInBody(timeline);
        Console.WriteLine("Saved review feedback: cutoff_preserved=true utc=true corrected=true summary_visible=true");
    }

    private async Task<SavedComparison> ReadCutoffSampleAsync(string format)
    {
        const long instant = 1797163200136;
        if (InputError() != null || ReadCutoff() != instant)
            throw new InvalidDataException($"{format}: cutoff did not resolve to the expected instant");
        var sample = await CompareAsync()
            ?? throw new InvalidDataException($"{format}: no comparison returned for the valid cutoff");
        if (sample is not { SinceMs: instant, Left.Capture.BeforeCutoff: true, Right.Capture.BeforeCutoff: false })
            throw new InvalidDataException($"{format}: cutoff did not exclude exactly A");
        if (sample.LeseCheck?.Status != "rejected")
            throw new InvalidDataException($"{format}: unexpected cutoff rule status: {currentAnswer?.Rule ?? "missing"}");
        return sample;
    }
}
