using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;

internal sealed partial class DesktopTutorialView
{
    private static void VerifyReadingKeys()
    {
        foreach (var direction in new[] { FlowDirection.LeftToRight, FlowDirection.RightToLeft })
        {
            var forward = direction == FlowDirection.LeftToRight ? Key.Right : Key.Left;
            var back = forward == Key.Right ? Key.Left : Key.Right;
            for (var current = 0; current < 6; current++)
            {
                int? Navigate(Key key, KeyModifiers modifiers = KeyModifiers.None) =>
                    StepForKey(key, modifiers, direction, current, 6);
                if (Navigate(forward) != Math.Min(current + 1, 5)
                    || Navigate(back) != Math.Max(current - 1, 0)
                    || Navigate(Key.Home) != 0 || Navigate(Key.End) != 5
                    || Navigate(Key.PageUp) != null || Navigate(Key.PageDown) != null
                    || Navigate(Key.D0) != null || Navigate(Key.D7) != null
                    || Navigate(Key.Home, KeyModifiers.Control) != null
                    || Navigate(forward, KeyModifiers.Meta) != null
                    || Navigate(Key.D1, KeyModifiers.Alt) != null)
                    throw new InvalidDataException("Desktop reading shortcuts changed their meaning");
                for (var target = 0; target < 6; target++)
                {
                    if (Navigate(Key.D1 + target) != target || Navigate(Key.NumPad1 + target) != target)
                        throw new InvalidDataException("Desktop tutorial number keys drifted");
                }
            }
        }
    }

    public void VerifyAccessibility()
    {
        var ids = new HashSet<string>(StringComparer.Ordinal);
        if (auditedControls.Count != CurrentSteps.Length + 4
            || auditedControls.Any(control =>
                string.IsNullOrWhiteSpace(AutomationProperties.GetAutomationId(control))
                || string.IsNullOrWhiteSpace(AutomationProperties.GetName(control))
                || string.IsNullOrWhiteSpace(AutomationProperties.GetHelpText(control))
                || !ids.Add(AutomationProperties.GetAutomationId(control)!))
            || LeserpentTheme.MinimumTextContrastRatio < 4.5)
        {
            throw new InvalidDataException("desktop tutorial accessibility contract drifted");
        }
    }

    public void VerifyLayoutEnvelope()
    {
        Measure(Compact);
        var desired = DesiredSize;
        if (!double.IsFinite(desired.Width)
            || !double.IsFinite(desired.Height)
            || desired.Width <= 0
            || desired.Height <= 0
            || desired.Width > Compact.Width
            || desired.Height > Compact.Height)
        {
            throw new InvalidDataException(
                "desktop tutorial exceeded its minimum layout envelope");
        }
    }

    public void ProbeLocalizedPresentation()
    {
        var expected = DesktopTutorialCatalogs.Steps(localization);
        var originalStep = selectedStep;
        try
        {
            for (var index = 0; index < expected.Length; index++)
            {
                DesktopReadingWindowProbe.Press(this, Key.D1 + index);
                if (selectedStep != index) throw new InvalidDataException("Tutorial number key failed");
                VerifyLocalizedPresentation(expected);
                DesktopReadingWindowProbe.CheckPaging(lessonScroll, stepButtons[index],
                    $"{localization.Preference} lesson {index + 1}", homeEnd: false);
                VerifyLayoutEnvelope();
            }
        }
        finally
        {
            ShowStep(originalStep);
        }
    }

    private void VerifyLocalizedPresentation(DesktopTutorialStep[] expected)
    {
        var selected = expected[selectedStep];
        var finalStep = selectedStep == expected.Length - 1;
        var renderedPoints = lessonPoints.Children
            .OfType<Grid>()
            .Select(point => point.Children.OfType<TextBlock>().Last().Text)
            .ToArray();
        if (CurrentSteps.Length != 6
            || article.Children[selectedStep == 0 ? 0 : 1] != guide
            || previousButton.IsEnabled != (selectedStep > 0)
            || progressText.Text != localization.Format(DesktopTextKey.StepProgress,
                selectedStep + 1, expected.Length)
            || AutomationProperties.GetLiveSetting(progressText) != AutomationLiveSetting.Polite
            || tutorialKicker.Text
                != localization.Text(DesktopTextKey.TutorialKicker)
            || tutorialHeading.Text
                != localization.Text(DesktopTextKey.TutorialHeading)
            || tutorialBody.Text != localization.Text(DesktopTextKey.TutorialBody)
            || lessonLabel.Text != selected.Label
            || lessonTitle.Text != selected.Title
            || lessonSummary.Text != selected.Summary
            || modelText.Text != selected.Model
            || !renderedPoints.SequenceEqual(selected.Points)
            || previousButton.Content as string
                != localization.Text(DesktopTextKey.Previous)
            || closeButton.Content as string
                != localization.Text(DesktopTextKey.Close)
            || AutomationProperties.GetName(progressText) != TutorialFormat(
                "a11y.progress.current",
                selectedStep + 1,
                CurrentSteps.Length,
                selected.Title)
            || AutomationProperties.GetHelpText(progressText)
                != TutorialText("help.progress")
            || AutomationProperties.GetName(previousButton)
                != TutorialText("a11y.previous")
            || AutomationProperties.GetHelpText(previousButton)
                != ArrowHelp(next: false)
            || AutomationProperties.GetName(closeButton)
                != TutorialText("a11y.close")
            || AutomationProperties.GetHelpText(closeButton)
                != TutorialText("help.close")
            || nextButton.Content as string != localization.Text(
                finalStep ? DesktopTextKey.Finish : DesktopTextKey.Next)
            || AutomationProperties.GetName(nextButton) != TutorialText(
                finalStep ? "a11y.next.finish" : "a11y.next")
            || AutomationProperties.GetHelpText(nextButton)
                != (finalStep ? TutorialText("help.next.finish") : ArrowHelp(next: true)))
        {
            throw new InvalidDataException(
                "localized desktop tutorial presentation drifted");
        }
        for (var index = 0; index < stepButtons.Count; index++)
        {
            var step = expected[index];
            var expectedName = TutorialFormat(
                index == selectedStep
                    ? "a11y.step.current"
                    : "a11y.step.open",
                index + 1,
                step.Title);
            if (stepButtons[index].Content is not TextBlock number
                || number.Text != $"{index + 1:00}"
                || (number.TextDecorations == TextDecorations.Underline) != (index == selectedStep)
                || AutomationProperties.GetName(stepButtons[index]) != expectedName
                || AutomationProperties.GetHelpText(stepButtons[index])
                    != TutorialFormat("help.step.jump", step.Label)
                || ToolTip.GetTip(stepButtons[index]) as string != step.Title)
            {
                throw new InvalidDataException(
                    "localized desktop tutorial step navigation drifted");
            }
        }
    }

    private void ProbeKey(Key key, int expected)
    {
        var args = new KeyEventArgs { RoutedEvent = KeyDownEvent, Key = key };
        stepButtons[selectedStep].RaiseEvent(args);
        if (!args.Handled || selectedStep != expected)
            throw new InvalidDataException($"Desktop tutorial key did not select step {expected + 1}");
    }

    internal static void VerifyDetachedControls()
    {
        VerifyReadingKeys();
        var local = DesktopLocalization.ForVerification();
        var closes = 0;
        var lesson = new DesktopTutorialView(local, () => closes++);
        lesson.ProbeKey(Key.D2, 1);
        var paragraph = lesson.lessonPoints.Children[0];
        lesson.stepButtons[1].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (paragraph != lesson.lessonPoints.Children[0])
            throw new InvalidDataException("Reselecting the current step replaced the reading surface");
        foreach (var preference in new[] { DesktopLocalization.SystemPreference, "en", "it", "pt-BR" })
        {
            local.SetPreference(preference);
            lesson.ApplyLocalization();
            if (paragraph != lesson.lessonPoints.Children[0] || lesson.selectedStep != 1)
                throw new InvalidDataException("An unchanged English tutorial lost its reading surface");
            lesson.VerifyLocalizedPresentation(DesktopTutorialCatalogs.Steps(local));
        }
        foreach (var locale in DesktopLocalization.OfficialLocales.Where(locale => locale.BuiltIn))
        {
            var before = lesson.selectedStep;
            local.SetPreference(locale.Locale);
            lesson.ApplyLocalization();
            if (lesson.selectedStep != before)
                throw new InvalidDataException("Changing language lost the current lesson");
            var expected = DesktopTutorialCatalogs.Steps(local);
            lesson.VerifyLocalizedPresentation(expected);
            for (var index = 0; index < expected.Length; index++)
            {
                lesson.ProbeKey(Key.D1 + index, index);
                lesson.ProbeKey(Key.Down, index);
                lesson.ProbeKey(Key.Up, index);
                lesson.VerifyLocalizedPresentation(expected);
                lesson.VerifyAccessibility();
            }
        }
        foreach (var locale in DesktopLocalization.OfficialLocales.Where(locale => locale.IsRightToLeft))
        {
            local.SetPreference(locale.Locale);
            lesson.ApplyLocalization();
            lesson.ProbeKey(Key.Home, 0);
            lesson.ProbeKey(Key.Left, 1);
            if (AutomationProperties.GetHelpText(lesson.nextButton) != "Shortcut: Left Arrow."
                || AutomationProperties.GetHelpText(lesson.previousButton) != "Shortcut: Right Arrow.")
                throw new InvalidDataException("RTL tutorial help disagrees with visual navigation");
            lesson.ProbeKey(Key.PageDown, 1);
            lesson.ProbeKey(Key.Right, 0);
            lesson.ProbeKey(Key.End, 5);
            lesson.VerifyLocalizedPresentation(DesktopTutorialCatalogs.Steps(local));
        }
        if (closes != 0) throw new InvalidDataException("Reading closed the tutorial");
        lesson.ProbeKey(Key.Escape, 5);
        if (closes != 1) throw new InvalidDataException("Escape did not close the tutorial once");
    }

    internal static DesktopTutorialView ReadingSample(DesktopLocalization local, int index, Action? close = null)
    {
        var view = new DesktopTutorialView(local, close ?? (() => throw new InvalidDataException("Unexpected close")));
        view.ProbeKey(Key.D1 + index, index);
        view.VerifyLocalizedPresentation(DesktopTutorialCatalogs.Steps(local));
        return view;
    }

    internal (ScrollViewer Viewer, TextBlock Text) ReadingArea => (lessonScroll, lessonSummary);
    internal Button CurrentStepButton => stepButtons[selectedStep];

    public void ProbeNavigationContract()
    {
        DesktopReadingWindowProbe.VerifyFocus(stepButtons[0]);
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.TabTo(stepButtons[1]);
        DesktopReadingWindowProbe.ReleaseSpace(stepButtons[1]);
        if (selectedStep != 0) throw new InvalidDataException("Space release selected a different step");
        DesktopReadingWindowProbe.Press(this, Key.Space);
        DesktopReadingWindowProbe.ReleaseSpace(stepButtons[1]);
        if (selectedStep != 1) throw new InvalidDataException("Space did not open the focused step");
        DesktopReadingWindowProbe.Press(this, Key.Home);
        DesktopReadingWindowProbe.TabTo(stepButtons[1]);
        if (selectedStep != 0) throw new InvalidDataException("Tab activated a tutorial step");
        DesktopReadingWindowProbe.Press(this, Key.Enter);
        if (selectedStep != 1) throw new InvalidDataException("Enter did not open the focused step");
        foreach (var button in stepButtons.Skip(2)) DesktopReadingWindowProbe.TabTo(button);
        DesktopReadingWindowProbe.TabTo(previousButton);
        DesktopReadingWindowProbe.Press(this, Key.Enter);
        DesktopReadingWindowProbe.VerifyFocus(stepButtons[0]);
        DesktopReadingWindowProbe.TabTo(stepButtons[1]);
        DesktopReadingWindowProbe.TabTo(stepButtons[0], reverse: true);
        if (selectedStep != 0
            || previousButton.IsEnabled
            || nextButton.Content as string != localization.Text(DesktopTextKey.Next))
        {
            throw new InvalidDataException("desktop tutorial did not start at its first step");
        }
        foreach (var button in stepButtons.Skip(1)) DesktopReadingWindowProbe.TabTo(button);
        DesktopReadingWindowProbe.TabTo(closeButton);
        DesktopReadingWindowProbe.TabTo(nextButton);
        DesktopReadingWindowProbe.Press(this, Key.Enter);
        DesktopReadingWindowProbe.VerifyFocus(nextButton);
        if (selectedStep != 1 || !previousButton.IsEnabled)
        {
            throw new InvalidDataException("desktop tutorial next control did not advance");
        }
        stepButtons[^1].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (selectedStep != CurrentSteps.Length - 1
            || nextButton.Content as string != localization.Text(DesktopTextKey.Finish))
        {
            throw new InvalidDataException("desktop tutorial direct navigation did not reach the final step");
        }
        if (AutomationProperties.GetName(nextButton)
            != TutorialText("a11y.next.finish"))
        {
            throw new InvalidDataException(
                "desktop tutorial final action did not update its accessible meaning");
        }
        previousButton.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        stepButtons[0].RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        if (selectedStep != 0
            || previousButton.IsEnabled
            || progressText.Text != localization.Format(
                DesktopTextKey.StepProgress,
                1,
                CurrentSteps.Length))
        {
            throw new InvalidDataException("desktop tutorial navigation did not restore its first step");
        }

        void Press(Key key, int expected)
        {
            DesktopReadingWindowProbe.Press(this, key);
            if (selectedStep != expected)
                throw new InvalidDataException($"Desktop tutorial did not select step {expected + 1}");
            DesktopReadingWindowProbe.VerifyFocus(stepButtons[expected]);
        }
        Press(Key.D4, 3);
        Press(Key.Left, 2);
        Press(Key.Right, 3);
        Press(Key.End, 5);
        Press(Key.Right, 5);
        Press(Key.NumPad2, 1);
        Press(Key.Home, 0);
        UpdateLayout();
        if (lessonScroll.Viewport.Height <= 0 || lessonScroll.ScrollBarMaximum.Y <= 0)
            throw new InvalidDataException("Compact tutorial probe needs a scrollable lesson");
        Press(Key.PageDown, 0);
        if (lessonScroll.Offset.Y <= 0) throw new InvalidDataException("Tutorial page did not scroll");
        var readingPosition = lessonScroll.Offset;
        Press(Key.Enter, 0);
        ApplyLocalization();
        UpdateLayout();
        if (lessonScroll.Offset != readingPosition)
            throw new InvalidDataException("Unchanged lesson reset its scroll position");
        Press(Key.PageUp, 0);
        if (lessonScroll.Offset.Y != 0) throw new InvalidDataException("Tutorial did not return to the page top");
        Press(Key.PageDown, 0);
        Press(Key.D2, 1);
        UpdateLayout();
        if (lessonScroll.Offset.Y != 0) throw new InvalidDataException("New lesson kept previous offset");
        Press(Key.Home, 0);
    }
}
