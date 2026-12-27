using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Presenters;
using Avalonia.Controls.Templates;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.TextFormatting;
using Avalonia.Styling;
using Avalonia.VisualTree;

internal static class DesktopReadabilityProbe
{
    internal static readonly int[] TextScales = [100, 125, 150, 200];

    internal static string Verify(DesktopLanguagePackSnapshot? packs)
    {
        // Only register a font manager and text shaper. No platform window, input or render loop.
        AppBuilder.Configure<Application>()
            .UseStandardRuntimePlatformSubsystem()
            .UseWindowingSubsystem(() => { }, "LayoutOnly")
            .UseSkia().UseHarfBuzz().SetupWithoutStarting();
        VerifyFocusRing();
        var lessons = 0;
        var forms = 0;
        var options = 0;
        var scrolledLessons = 0;
        var scrolledFeedback = 0;
        var lessonMinimum = double.PositiveInfinity;
        var formMinimum = double.PositiveInfinity;
        foreach (var locale in DesktopLocalization.OfficialLocales)
        {
            var local = DesktopLocalization.ForVerification(locale.Locale, verifiedPacks: packs);
            foreach (var percent in TextScales)
            {
                var sample = $"{locale.Locale} {percent}%";
                for (var step = 0; step < 6; step++)
                {
                    var view = DesktopTutorialView.ReadingSample(local, step);
                    var (height, scrolled) = Check(view, view.ReadingArea,
                        DesktopTutorialView.DefaultSize, DesktopTutorialView.Compact,
                        local.FlowDirection, percent, $"{sample} step {step + 1}");
                    if (scrolled) scrolledLessons++;
                    lessonMinimum = Math.Min(lessonMinimum, height);
                    lessons++;
                }
                foreach (var failed in new[] { false, true })
                {
                    var form = DesktopLanguageForm.ReadingSample(local, failed);
                    var (height, scrolled) = Check(form, form.ReadingArea,
                        DesktopLanguageForm.DefaultSize, DesktopLanguageForm.Compact,
                        local.FlowDirection, percent, $"{sample} {(failed ? "error" : "preview")}");
                    if (scrolled) scrolledFeedback++;
                    if (!failed) options += CheckOptions(form, sample);
                    formMinimum = Math.Min(formMinimum, height);
                    forms++;
                    form.Retire();
                }
            }
        }
        if (scrolledLessons == 0 || scrolledFeedback == 0)
            throw new InvalidDataException("No overflowing lesson or feedback sample was exercised");
        return $"desktop readability valid: detached=true, locales={DesktopLocalization.OfficialLocales.Count}, "
            + $"local_packs={packs?.Packs.Count ?? 0}, option_labels={options}, "
            + $"tutorial_samples={lessons}, language_samples={forms}, resize_roundtrip=true, "
            + $"scrolled_lessons={scrolledLessons}, scrolled_feedback={scrolledFeedback}, "
            + $"presenter_page_roundtrip=true, min_lesson_height={lessonMinimum}, "
            + $"min_form_height={formMinimum}, native_window=false";
    }

    private static void VerifyFocusRing()
    {
        if (DesktopReadingVisuals.FocusRing.Build() is not Border
            {
                IsHitTestVisible: false, BorderBrush: ISolidColorBrush outer,
                Child: Border { BorderBrush: ISolidColorBrush inner } edge,
            } ring
            || ring.Margin != default || ring.BorderThickness != new Thickness(2)
            || edge.BorderThickness != new Thickness(1)
            || LeserpentTheme.Panel is not ISolidColorBrush panel
            || LeserpentTheme.Accent is not ISolidColorBrush accent
            || LeserpentTheme.ContrastRatio(outer.Color, panel.Color) < 3
            || LeserpentTheme.ContrastRatio(outer.Color, inner.Color) < 3
            || LeserpentTheme.ContrastRatio(inner.Color, accent.Color) < 3)
            throw new InvalidDataException("Focus ring is not distinct on panel and selection");
    }

    private static (double Height, bool Scrolled) Check(Control content,
        (ScrollViewer Viewer, TextBlock Text) reading, Size normal, Size compact,
        FlowDirection direction, int percent, string sample)
    {
        var host = new ThemeVariantScope
        {
            Child = content, FlowDirection = direction, RequestedThemeVariant = ThemeVariant.Dark,
        };
        host.SetValue(TextBlock.FontFamilyProperty, DesktopReadingVisuals.Font);
        host.SetValue(TextBlock.FontSizeProperty, 14);
        // A detached viewer has no theme presenter or native scroll binding. Give only
        // this sample a vertical presenter and drive the same IScrollable policy on it.
        reading.Viewer.Template = new FuncControlTemplate<ScrollViewer>((owner, scope) =>
        {
            var presenter = new ScrollContentPresenter
            {
                Name = "PART_ContentPresenter",
                Content = owner.Content,
                CanVerticallyScroll = true,
                CanHorizontallyScroll = false,
            };
            scope.Register(presenter.Name, presenter);
            return presenter;
        });
        Prepare(host, percent / 100d);
        var before = CheckGeometry(host, normal, sample);
        var height = CheckGeometry(host, compact, sample);
        var scrolled = CheckPaging(reading.Viewer, sample, (area, key) =>
        {
            if (!DesktopReadingNavigation.Move(area, key, reading.Text.FontSize))
                throw new InvalidDataException($"{sample}: unhandled {key}");
            area.Arrange(new Rect(area.Bounds.Size));
        });
        if (CheckGeometry(host, normal, sample) != before)
            throw new InvalidDataException($"{sample}: reading area changed after resize");
        return (height, scrolled);
    }

    internal static bool CheckPaging(ScrollViewer viewer, string sample,
        Action<ScrollContentPresenter, Key> press, bool homeEnd = true)
    {
        if (viewer.Presenter is not ScrollContentPresenter area || area.Child is not { } child
            || area.Viewport.Height <= 0 || area.Extent.Height <= 0 || area.Offset.Y != 0)
            throw new InvalidDataException($"{sample}: unmeasured reading area");
        var last = Math.Max(0, area.Extent.Height - area.Viewport.Height);
        double Move(Key key)
        {
            var before = area.Offset.Y;
            press(area, key);
            if (area.Offset.Y < 0 || area.Offset.Y > last
                || Math.Abs(child.Bounds.Y + area.Offset.Y - child.Margin.Top) > 1)
                throw new InvalidDataException($"{sample}: {key} offset disagrees with content");
            return area.Offset.Y - before;
        }

        if (last == 0)
        {
            if (Move(Key.PageDown) != 0 || child.Bounds.Bottom > area.Viewport.Height + 1)
                throw new InvalidDataException($"{sample}: scrolled or clipped short text");
            return false;
        }
        if (Move(Key.Down) <= 0 || Move(Key.Up) >= 0 || area.Offset.Y != 0)
            throw new InvalidDataException($"{sample}: small increment did not return to the top");
        var lines = ReadingLines(child).ToArray();
        if (lines.Length == 0) throw new InvalidDataException($"{sample}: no shaped lines to read");
        var inset = viewer.FocusAdorner == DesktopReadingVisuals.FocusRing
            ? DesktopReadingVisuals.FocusClearance : 0;
        void Traverse(Key key, double target)
        {
            var budget = 2 + Math.Ceiling(last * 2 / area.Viewport.Height)
                + lines.Count(line => line.Bottom - line.Top + inset * 2 > area.Viewport.Height / 2);
            while (area.Offset.Y != target)
            {
                var from = area.Offset.Y;
                var delta = Move(key);
                if (Math.Sign(delta) != Math.Sign(target - from)
                    || Math.Abs(delta) >= area.Viewport.Height || --budget < 0)
                    throw new InvalidDataException($"{sample}: stalled or skipped content on {key}");
                var top = Math.Max(from, area.Offset.Y) + inset;
                var bottom = Math.Min(from, area.Offset.Y) + area.Viewport.Height - inset;
                // No line should be cut off by both adjoining pages.
                foreach (var line in lines)
                    if (line.Top < top - 1 && line.Bottom > bottom + 1)
                        throw new InvalidDataException($"{sample}: line {line.Top:F1}..{line.Bottom:F1} "
                            + $"split across both pages (overlap {top:F1}..{bottom:F1})");
            }
        }
        Traverse(Key.PageDown, last);
        if (Math.Abs(child.Bounds.Bottom + child.Margin.Bottom - area.Viewport.Height) > 1 || Move(Key.PageDown) != 0)
            throw new InvalidDataException($"{sample}: missing final line");
        Traverse(Key.PageUp, 0);
        if (Move(Key.PageUp) != 0 || (homeEnd && (Move(Key.End) <= 0 || area.Offset.Y != last
            || Move(Key.Home) >= 0 || area.Offset.Y != 0)))
            throw new InvalidDataException($"{sample}: failed return to the top");
        return true;
    }

    private static IEnumerable<(double Top, double Bottom)> ReadingLines(Control article)
    {
        foreach (var block in article.GetVisualDescendants().OfType<TextBlock>())
        {
            if (!block.IsEffectivelyVisible || string.IsNullOrEmpty(block.Text)) continue;
            var top = block.TranslatePoint(new Point(0, block.Padding.Top), article)?.Y
                ?? throw new InvalidDataException("Reading content is missing a text block");
            top += article.Margin.Top;
            foreach (var line in block.TextLayout.TextLines)
            {
                yield return (top, top + line.Height);
                top += line.Height;
            }
        }
    }

    private static double CheckGeometry(Control host, Size size, string sample)
    {
        host.Measure(size);
        host.Arrange(new Rect(size));
        var controls = host.GetVisualDescendants().OfType<Control>().Where(c => c.IsEffectivelyVisible);
        var body = controls.OfType<ScrollViewer>().First();
        var fixedAreas = new List<Rect>();
        if (body.Bounds.Height < 60 || body.Bounds.Width <= 0)
            throw new InvalidDataException($"{sample}: no room to read ({body.Bounds.Size})");
        foreach (var control in controls)
        {
            if ((control is Button or ComboBox || control is ScrollViewer && control != body)
                && control.FocusAdorner != DesktopReadingVisuals.FocusRing)
                throw new InvalidDataException($"{sample}: no keyboard ring on {Id(control)}");
            if (control is not (TextBlock or Button or ScrollViewer)) continue;
            if (control is TextBlock text)
            {
                if (string.IsNullOrEmpty(text.Text)) continue;
                CheckText(text, sample);
            }
            var transform = control.TransformToVisual(host)
                ?? throw new InvalidDataException($"{sample}: unmounted {Id(control)}");
            // RTL mirrors both corners. Vertical overflow is intentional only inside a scroller.
            var rect = new Rect(control.Bounds.Size).TransformToAABB(transform);
            var pinned = control.FindAncestorOfType<ScrollViewer>() == null;
            if (rect.Width <= 0 || rect.Height <= 0 || rect.Left < 0 || rect.Right > size.Width
                || (pinned && (rect.Top < 0 || rect.Bottom > size.Height)))
                throw new InvalidDataException($"{sample}: {Id(control)} outside {size} at {rect}");
            if (pinned && control is Button or ScrollViewer)
            {
                var area = rect.Inflate(DesktopReadingVisuals.FocusClearance);
                if (fixedAreas.Any(area.Intersects))
                    throw new InvalidDataException($"{sample}: {Id(control)} overlaps navigation in {size}");
                fixedAreas.Add(area);
            }
        }
        return body.Bounds.Height;
    }

    // The popup is native-only. Exercise its actual label template at a constrained text width.
    private static int CheckOptions(DesktopLanguageForm form, string sample)
    {
        var picker = form.GetVisualDescendants().OfType<ComboBox>()
            .Single(c => AutomationProperties.GetAutomationId(c) == "desktop-language-choice");
        var choices = picker.Items.OfType<DesktopLanguageChoice>().ToArray();
        if (choices.Length != 31) throw new InvalidDataException($"{sample}: incomplete language choices");
        foreach (var choice in choices)
        {
            if (picker.ItemTemplate?.Build(choice) is not TextBlock block || block.Text != choice.DisplayName)
                throw new InvalidDataException($"{sample}: missing option {choice.Preference}");
            block.FontSize = picker.FontSize;
            block.FontFamily = picker.FontFamily;
            block.FlowDirection = picker.FlowDirection;
            block.Measure(new Size(310, double.PositiveInfinity));
            block.Arrange(new Rect(0, 0, 310, block.DesiredSize.Height));
            CheckText(block, $"{sample} option {choice.Preference}");
        }
        return choices.Length;
    }

    internal static void CheckText(TextBlock text, string sample)
    {
        var layout = text.TextLayout;
        if (layout.Width <= 0 || layout.Width > text.Bounds.Width + 1
            || layout.Height > text.Bounds.Height + 1 || layout.TextLines.Any(line => line.HasCollapsed)
            || layout.TextLines.Sum(line => line.Length) < text.Text!.Length)
            throw new InvalidDataException($"{sample}: clipped {Id(text)} "
                + $"({layout.Width:F1} x {layout.Height:F1} in {text.Bounds.Size})");
        foreach (var line in layout.TextLines)
        {
            foreach (var run in line.TextRuns.OfType<ShapedTextRun>())
            {
                // macOS maps unsupported characters to nonzero placeholders in .LastResort.
                var glyphs = run.GlyphRun;
                if (glyphs.GlyphTypeface.FamilyName is ".LastResort" or "LastResort")
                    throw new InvalidDataException($"{sample}: missing glyph in {Id(text)}");
                foreach (var glyph in glyphs.GlyphInfos)
                    if (glyph.GlyphIndex == 0 && glyph.GlyphAdvance > 0)
                        throw new InvalidDataException($"{sample}: missing glyph in {Id(text)}");
            }
        }
    }

    // Detached presenters have no window to create their children. Scale a button once,
    // not again on its inherited text, and leave padding and window dimensions unchanged.
    private static void Prepare(Control control, double scale)
    {
        control.ApplyStyling();
        control.ApplyTemplate();
        if (control is ContentPresenter presenter) presenter.UpdateChild();
        if (control is Button or ComboBox or TextBlock)
        {
            control.SetValue(TextBlock.FontSizeProperty, control.GetValue(TextBlock.FontSizeProperty) * scale);
            scale = 1;
        }
        foreach (var child in control.GetVisualChildren().OfType<Control>())
            Prepare(child, scale);
    }

    private static string Id(Control control) =>
        AutomationProperties.GetAutomationId(control)
        ?? (control is TextBlock text ? $"text ({text.Text?.Length} chars, {text.FontSize} DIP)" : control.GetType().Name);
}
