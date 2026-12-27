using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.Templates;
using Avalonia.Media;

internal static class DesktopReadingVisuals
{
    internal static readonly FontFamily Font = new("Avenir Next, Segoe UI, sans-serif");
    internal const int FocusClearance = 3;

    // The native adorner layer clips to the control. Keep both edges inside it;
    // the dark inner edge separates keyboard focus from an orange selection.
    internal static readonly FuncTemplate<Control> FocusRing = new(() => new Border
    {
        IsHitTestVisible = false,
        CornerRadius = new CornerRadius(6),
        BorderThickness = new Thickness(2),
        BorderBrush = LeserpentTheme.Body,
        Child = new Border
        {
            CornerRadius = new CornerRadius(4),
            BorderThickness = new Thickness(1),
            BorderBrush = LeserpentTheme.Canvas,
        },
    });

    internal static readonly FuncDataTemplate<object> WrappingText = new((value, _) =>
        new TextBlock { Text = value?.ToString(), TextWrapping = TextWrapping.Wrap });
}
