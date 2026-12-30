using Avalonia.Automation.Peers;
using Avalonia.Controls;
using Avalonia.Controls.Primitives;
using Avalonia.Input;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    private async Task ProbeExplanationKeysAsync()
    {
        await AwaitReviewActivationAsync();
        var work = localWork.Text;
        if (!resume.Focus(NavigationMethod.Tab) || why.IsExpanded)
            throw new InvalidDataException("Expected a collapsed explanation before Continue");
        DesktopReadingWindowProbe.Press(this, Key.Tab, KeyModifiers.Shift);
        if (!why.IsKeyboardFocusWithin || FocusManager?.GetFocusedElement() is not Button header)
            throw new InvalidDataException("Shift+Tab did not reach the explanation");
        var peer = ControlAutomationPeer.CreatePeerForElement(header);
        if (peer?.GetName() != Text("why_title") || !peer.IsKeyboardFocusable())
            throw new InvalidDataException("The focused explanation button has no accessible title");
        foreach (var expanded in new[] { true, false })
        {
            DesktopReadingWindowProbe.Press(this, Key.Space);
            DesktopReadingWindowProbe.ReleaseSpace(header);
            await Dispatcher.Yield(DispatcherPriority.Background);
            CheckInBody(header);
            if (why.IsExpanded != expanded || !header.IsFocused || localWork.Text != work
                || resumeTask != null || busy || pendingReview != null || offered != null)
                throw new InvalidDataException("Reading the explanation moved focus or dispatched work");
        }
        DesktopReadingWindowProbe.TabTo(resume);
        Console.WriteLine("Saved explanation keyboard: reverse_tab=true named=true space=true returned=true idle=true");
    }

    private async Task ProbeReviewNavigationAsync()
    {
        await AwaitReviewActivationAsync();
        var body = form.FindAncestorOfType<ScrollViewer>()
            ?? throw new InvalidDataException("Missing review reading area");
        if (!IsActive || !CanReview || live.IsChecked == true || !takeOver.IsEffectivelyVisible
            || !takeOver.IsEffectivelyEnabled || handBackTask != null || compare.ClickMode != ClickMode.Release)
            throw new InvalidDataException("Expected an idle, active offline review with takeover available: " +
                $"active={IsActive} ready={CanReview} visible={takeOver.IsEffectivelyVisible} " +
                $"enabled={takeOver.IsEffectivelyEnabled} return={handBackTask?.Status}");
        CheckNoReview();
        var selections = (left.Selection, right.Selection);
        var inputs = (since.Text, left.Revision.Text, right.Revision.Text);
        var basis = priorChecks;
        var view = displayed;
        var progressBefore = checks;
        var epoch = reviewEpoch;

        void SwitchTo(Control expected)
        {
            DesktopReadingWindowProbe.Press(this, Key.F6);
            DesktopReadingWindowProbe.VerifyFocus(expected);
        }

        // Press requires a handled event. These keys must instead stay with the native control.
        void LeaveAlone(Control origin, KeyModifiers modifiers = KeyModifiers.None)
        {
            if (!origin.IsFocused) throw new InvalidDataException("Missing review key origin");
            var stroke = new KeyEventArgs { RoutedEvent = KeyDownEvent, Key = Key.F6, KeyModifiers = modifiers };
            origin.RaiseEvent(stroke);
            if (stroke.Handled || !origin.IsFocused)
                throw new InvalidDataException($"Review intercepted {modifiers}+F6 on {origin.GetType().Name}");
        }

        compare.Focus(NavigationMethod.Tab);
        DesktopReadingWindowProbe.VerifyFocus(compare);
        LeaveAlone(compare, KeyModifiers.Shift);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        SwitchTo(takeOver);
        DesktopReadingWindowProbe.ReleaseSpace(takeOver);
        if (reviewEpoch != epoch || !CanReview)
            throw new InvalidDataException("Space released after F6 started a takeover");
        SwitchTo(compare);

        SwitchTo(takeOver);
        body.ScrollToEnd();
        UpdateLayout();
        if (!DesktopReadingNavigation.OutsideViewport(body, compare))
            throw new InvalidDataException("Expected a compact review with the old action offscreen");
        var offset = body.Offset;
        SwitchTo(body);
        if (body.Offset != offset) throw new InvalidDataException("F6 rewound the review");
        DesktopReadingWindowProbe.Press(this, Key.Home);
        if (body.Offset.Y != 0) throw new InvalidDataException("Review Home did not reach the first line");

        try
        {
            takeOver.IsEnabled = false;
            LeaveAlone(body);
            takeOver.IsEnabled = true;
            controlBar.IsVisible = false;
            LeaveAlone(body);
        }
        finally { RefreshTakeover(); }

        ClickTakeOver();
        UpdateLayout();
        LeaveAlone(since);
        body.Focus(NavigationMethod.Tab);
        SwitchTo(endTakeover);
        SwitchTo(body);
        SwitchTo(endTakeover);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.TabTo(handBack);
        DesktopReadingWindowProbe.ReleaseSpace(handBack);
        if (!inControl || handBackTask != null || !CanHandBack)
            throw new InvalidDataException("Tab and Space unexpectedly started a hand-back");
        await ProbeLongNoteAsync();
        DesktopReadingWindowProbe.TabTo(endTakeover, reverse: true);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.ReleaseSpace(endTakeover);
        await Dispatcher.Yield(DispatcherPriority.Background);
        if (!CanReview || handBackTask != null || !ReferenceEquals(basis, priorChecks)
            || !ReferenceEquals(view, displayed) || !ReferenceEquals(progressBefore, checks)
            || selections != (left.Selection, right.Selection)
            || inputs != (since.Text, left.Revision.Text, right.Revision.Text))
            throw new InvalidDataException("Review navigation dispatched work or changed the comparison");
        CheckNoReview();
        body.Focus(NavigationMethod.Tab);
        DesktopReadingWindowProbe.VerifyFocus(body);
        Console.WriteLine("Saved review keyboard: f6=true returned=true offscreen_safe=true space_guard=true manual_exit=true");
    }

    private async Task ProbeLongNoteAsync()
    {
        var limit = controlNotes.MaxHeight;
        try
        {
            controlNotes.MaxHeight = 32;
            UpdateLayout();
            await Dispatcher.Yield(DispatcherPriority.Background);
            DesktopReadingWindowProbe.TabTo(controlNotes);
            DesktopReadingWindowProbe.Press(this, Key.End);
            UpdateLayout();
            if (controlNotes.ScrollBarMaximum.Y <= 0
                || controlNotes.Offset.Y < controlNotes.ScrollBarMaximum.Y - 1)
                throw new InvalidDataException("Keyboard could not read the hand-back note");
            DesktopReadingWindowProbe.TabTo(handBack, reverse: true);
        }
        finally
        {
            controlNotes.MaxHeight = limit;
            UpdateLayout();
        }
    }
}
