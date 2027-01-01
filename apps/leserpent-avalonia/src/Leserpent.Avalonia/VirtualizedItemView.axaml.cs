using Avalonia;
using Avalonia.Controls;
using Avalonia.VisualTree;

namespace Leserpent.Avalonia;

public sealed partial class VirtualizedItemView : UserControl
{
    public VirtualizedItemView()
    {
        InitializeComponent();
        DataContextChanged += (_, _) =>
        {
            if (this.IsAttachedToVisualTree()) Mount();
        };
    }

    protected override void OnAttachedToVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnAttachedToVisualTree(e);
        Mount();
    }

    protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
    {
        base.OnDetachedFromVisualTree(e);
        Slot.Child = null;
    }

    private void Mount()
    {
        var child = (DataContext as VirtualizedItemViewModel)?.Content;
        if (ReferenceEquals(Slot.Child, child)) return;
        // ScrollIntoView may realize the same cached row before its old
        // container is recycled. Transfer the visual, not the row's state.
        if (child?.GetVisualParent() is Decorator { Parent: VirtualizedItemView } previous)
            previous.Child = null;
        Slot.Child = child;
    }
}
