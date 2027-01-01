using System.Collections.ObjectModel;
using System.Diagnostics;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.Templates;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Media;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Leserpent.Avalonia;

internal static class LeserpentTheme
{
    private static readonly Color CanvasColor = Color.Parse("#11100D");
    private static readonly Color PanelColor = Color.Parse("#1C1913");
    private static readonly Color PrimaryColor = Color.Parse("#F4C95D");
    private static readonly Color AccentColor = Color.Parse("#FF9418");
    private static readonly Color BodyColor = Color.Parse("#E9E1D0");
    private static readonly Color MutedColor = Color.Parse("#B9AA8A");
    private static readonly Color DestructiveColor = Color.Parse("#C44D2D");
    private static readonly Color ErrorTextColor = Color.Parse("#FF937A");

    public static readonly IBrush Canvas = new SolidColorBrush(CanvasColor);
    public static readonly IBrush Panel = new SolidColorBrush(PanelColor);
    public static readonly IBrush PanelBorder = Brush.Parse("#514224");
    public static readonly IBrush Primary = new SolidColorBrush(PrimaryColor);
    public static readonly IBrush Accent = new SolidColorBrush(AccentColor);
    public static readonly IBrush Body = new SolidColorBrush(BodyColor);
    public static readonly IBrush Muted = new SolidColorBrush(MutedColor);
    public static readonly IBrush Destructive = new SolidColorBrush(DestructiveColor);
    public static readonly IBrush ErrorText = new SolidColorBrush(ErrorTextColor);

    public static double MinimumTextContrastRatio => new[]
    {
        ContrastRatio(BodyColor, CanvasColor),
        ContrastRatio(MutedColor, PanelColor),
        ContrastRatio(PrimaryColor, CanvasColor),
        ContrastRatio(Colors.Black, AccentColor),
        ContrastRatio(Colors.White, DestructiveColor),
        ContrastRatio(ErrorTextColor, CanvasColor),
        ContrastRatio(ErrorTextColor, PanelColor),
        ContrastRatio(BodyColor, PanelColor),
        ContrastRatio(PrimaryColor, PanelColor),
        ContrastRatio(AccentColor, PanelColor),
    }.Min();

    internal static double ContrastRatio(Color foreground, Color background)
    {
        var light = Math.Max(Luminance(foreground), Luminance(background));
        var dark = Math.Min(Luminance(foreground), Luminance(background));
        return (light + 0.05) / (dark + 0.05);
    }

    private static double Luminance(Color color) =>
        0.2126 * Linear(color.R) + 0.7152 * Linear(color.G) + 0.0722 * Linear(color.B);

    private static double Linear(byte channel)
    {
        var value = channel / 255.0;
        return value <= 0.04045
            ? value / 12.92
            : Math.Pow((value + 0.055) / 1.055, 2.4);
    }
}

internal sealed record AccessibilityAudit(
    int RealizedControls,
    int AutomationNames,
    int ExplicitLabels,
    int ActionControls,
    int HelpTexts,
    double MinimumContrastRatio);

internal enum PresentationAutomationFailureCode
{
    None,
    UnknownTarget,
    UnfocusableTarget,
    TextlessTarget,
    DescriptionlessTarget,
    FormlessTarget,
    UnknownFormField,
    SelectionlessTarget,
    InvalidExpectedText,
    InvalidExpectedKind,
    InvalidExpectedActionKind,
    InvalidExpectedInputKind,
    InvalidExpectedRequired,
    InvalidExpectedMaxLength,
    InvalidFormValue,
    InvalidNavigationDirection,
    InvalidSelectionState,
    InvalidExpectedChildCount,
    InvalidTimeout,
    TargetUnrealized,
    TargetNotSelectable,
    WaitTimedOut,
    TargetNotVisible,
    TargetStillVisible,
    TargetNotFocused,
    TargetStillFocused,
    TargetNotEnabled,
    TargetStillEnabled,
    TargetWindowUnavailable,
    TargetWindowStillOpen,
    TargetTextMismatch,
    TargetAutomationIdMismatch,
    TargetNodeKindMismatch,
    TargetActionKindMismatch,
    TargetActionLabelMismatch,
    TargetActionUnavailable,
    TargetActionUnavailableReasonMismatch,
    TargetFormless,
    TargetFormFieldMissing,
    TargetFormFieldMismatch,
    TargetFormFieldInputKindMismatch,
    TargetFormFieldRequiredMismatch,
    TargetFormFieldMaxLengthMismatch,
    TargetFormFieldPlaceholderMismatch,
    TargetFormFieldUnrealized,
    TargetFormValueMismatch,
    TargetFormUnrealized,
    TargetFormActionUnavailable,
    TargetAccessibleNameMismatch,
    TargetAccessibleDescriptionMismatch,
    TargetSelectionMismatch,
    TargetChildCountMismatch,
    FocusRejected,
    NavigationRejected,
}

internal sealed record PresentationAutomationResult(
    bool Applied,
    string NodeId,
    PresentationAutomationFailureCode FailureCode,
    string? FocusedNodeId = null);

internal sealed record RenderedActionInvocation(
    AvaloniaDocumentRenderer Source,
    string NodeId);

internal sealed class AvaloniaDocumentRenderer(
    Action<RenderedActionInvocation> actionInvoked,
    Func<LocalizedText, string>? localizedTextResolver = null,
    Func<string, Control?>? instancePanel = null)
{
    private readonly Func<LocalizedText, string> localizedTextResolver =
        localizedTextResolver ?? (text => text.Fallback);
    private readonly Dictionary<string, RenderedNode> nodes = new(StringComparer.Ordinal);
    private readonly Dictionary<ActionKind, ActionAvailability> actionAvailability = [];
    private readonly Dictionary<string, RegisteredFormFields> registeredFormFields =
        new(StringComparer.Ordinal);
    private SemanticRenderer semanticRenderer = new();
    private ulong nextFormRegistrationGeneration;
    private string? pendingFocusNodeId;
    private Window? ownedPresentationWindow;

    public ContentControl Surface { get; private set; } = new();
    public UiDocument Document => semanticRenderer.Document;
    public int NodeCount => nodes.Count;
    public int LastAppliedOperationCount { get; private set; }
    public int LastReusedNodeCount { get; private set; }
    public int VirtualizedHostCount => nodes.Values.Count(node => node.UsesVirtualizedHost);
    public int ActiveVirtualizedHostCount => nodes.Values.Count(
        node => node.RealizedChildrenHost?.IsVirtualizationActive == true);
    public int UnrealizedVirtualItemCount => nodes.Values.Sum(
        node => node.RealizedChildrenHost?.UnrealizedCount ?? 0);
    public int UnrealizedNodeCount => nodes.Values.Count(node => !node.IsRealized);
    public string? FirstUnrealizedNodeId =>
        nodes.Values.FirstOrDefault(node => !node.IsRealized)?.Id;
    public string? FirstUnrealizedActionNodeId => nodes.Values.FirstOrDefault(node =>
        node.ActionKind is not null
        && !node.IsRealized)?.Id;
    public int RealizedDebuggerCancelButtonCount => nodes.Values.Count(node =>
        node.ActionKind is ActionKind.DebuggerCancel
        && node.TryGetRealizedControl(out var control)
        && control is Button);
    public int RealizedDisabledActionCount(ActionKind kind) => nodes.Values.Count(node =>
        node.ActionKind == kind
        && node.TryGetRealizedControl(out var control)
        && control is Button { IsEnabled: false });
    public int RealizedActionCount(ActionKind kind) => nodes.Values.Count(node =>
        node.ActionKind == kind
        && node.TryGetRealizedControl(out var control)
        && control is Button);
    public string? FirstRealizedActionNodeIdFor(ActionKind kind) => nodes.Values.FirstOrDefault(node =>
        node.ActionKind == kind
        && node.TryGetRealizedControl(out var control)
        && control is Button)?.Id;
    public string? FirstRealizedActionNodeId => nodes.Values.FirstOrDefault(node =>
        node.ActionKind is not null
        && node.TryGetRealizedControl(out var control)
        && control is Button)?.Id;
    public string? FocusedNodeId => nodes.Values.FirstOrDefault(node =>
        node.TryGetRealizedControl(out var control)
        && control!.IsFocused)?.Id;
    public bool IsFocusRestorePending => pendingFocusNodeId is not null;
    public int PresentationWindowGenerationCount { get; private set; }
    public int PresentationTreeRematerializationCount { get; private set; }

    public bool TryFocusNode(string nodeId) =>
        nodes.TryGetValue(nodeId, out var node)
        && node.TryGetRealizedControl(out var control)
        && control!.Focus();

    // Ask the actual fleet list to realize this item. Building an unattached
    // control is not sufficient evidence that a user can review its actions.
    internal bool RevealRuntimeCard(string runtimeId)
    {
        if (instancePanel == null || !nodes.TryGetValue(RemoteDocumentProjection.RuntimeCardId(runtimeId), out var row)
            || row.Parent is not { Parent: null, RealizedChildrenHost.Control: ListBox list } root) return false;
        var index = root.Children.IndexOf(row);
        if (index < 0) return false;
        list.ScrollIntoView(index);
        return true;
    }

    public bool RealizeNodeForVerification(string nodeId)
    {
        if (!nodes.TryGetValue(nodeId, out var node))
        {
            return false;
        }
        _ = node.Control;
        return true;
    }

    public bool SetAutomationIdForVerification(string nodeId, string automationId)
    {
        if (!nodes.TryGetValue(nodeId, out var node)
            || !node.TryGetRealizedControl(out var control))
        {
            return false;
        }
        AutomationProperties.SetAutomationId(control!, automationId);
        return true;
    }

    public IDisposable RegisterFormFields(
        string nodeId,
        IReadOnlyDictionary<string, TextBox> fields,
        Window formWindow,
        Button submitButton,
        Button cancelButton)
    {
        if (registeredFormFields.ContainsKey(nodeId))
        {
            throw new InvalidDataException(
                $"form controls for '{nodeId}' are already registered");
        }
        if (!nodes.TryGetValue(nodeId, out var node)
            || node.FormFieldLabels is not { } labels
            || node.FormFieldMaxLengths is not { } maxLengths
            || node.FormFieldPlaceholders is not { } placeholders
            || fields.Count != labels.Count)
        {
            throw new InvalidDataException(
                $"form controls for '{nodeId}' do not match a semantic form");
        }
        var controls = new HashSet<TextBox>(ReferenceEqualityComparer.Instance);
        foreach (var field in labels.Keys)
        {
            if (!fields.TryGetValue(field, out var input)
                || input is null
                || !controls.Add(input)
                || !maxLengths.TryGetValue(field, out var maxLength)
                || input.MaxLength != maxLength
                || !placeholders.TryGetValue(field, out var placeholder)
                || !StringComparer.Ordinal.Equals(input.PlaceholderText, placeholder))
            {
                throw new InvalidDataException(
                    $"form control '{nodeId}:{field}' diverges from its semantic field");
            }
        }
        if (fields.Keys.Any(field => !labels.ContainsKey(field)))
        {
            throw new InvalidDataException(
                $"form controls for '{nodeId}' contain an unknown field");
        }
        if (ReferenceEquals(submitButton, cancelButton)
            || AutomationProperties.GetAutomationId(submitButton) != "parameter-form-submit"
            || AutomationProperties.GetAutomationId(cancelButton) != "parameter-form-cancel")
        {
            throw new InvalidDataException(
                $"form action controls for '{nodeId}' do not match the native form contract");
        }

        var generation = checked(++nextFormRegistrationGeneration);
        registeredFormFields.Add(
            nodeId,
            new RegisteredFormFields(
                generation,
                fields.ToDictionary(
                    entry => entry.Key,
                    entry => entry.Value,
                    StringComparer.Ordinal),
                formWindow,
                submitButton,
                cancelButton));
        return new FormFieldRegistration(this, nodeId, generation);
    }

    public PresentationAutomationResult ApplyPresentation(
        UiPresentationOperation operation)
    {
        var validation = semanticRenderer.ValidatePresentationOperation(operation);
        if (validation != UiPresentationValidation.Valid)
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                validation switch
                {
                    UiPresentationValidation.UnknownTarget =>
                        PresentationAutomationFailureCode.UnknownTarget,
                    UiPresentationValidation.UnfocusableTarget =>
                        PresentationAutomationFailureCode.UnfocusableTarget,
                    UiPresentationValidation.TextlessTarget =>
                        PresentationAutomationFailureCode.TextlessTarget,
                    UiPresentationValidation.DescriptionlessTarget =>
                        PresentationAutomationFailureCode.DescriptionlessTarget,
                    UiPresentationValidation.FormlessTarget =>
                        PresentationAutomationFailureCode.FormlessTarget,
                    UiPresentationValidation.UnknownFormField =>
                        PresentationAutomationFailureCode.UnknownFormField,
                    UiPresentationValidation.SelectionlessTarget =>
                        PresentationAutomationFailureCode.SelectionlessTarget,
                    UiPresentationValidation.InvalidExpectedText =>
                        PresentationAutomationFailureCode.InvalidExpectedText,
                    UiPresentationValidation.InvalidExpectedKind =>
                        PresentationAutomationFailureCode.InvalidExpectedKind,
                    UiPresentationValidation.InvalidExpectedActionKind =>
                        PresentationAutomationFailureCode.InvalidExpectedActionKind,
                    UiPresentationValidation.InvalidExpectedInputKind =>
                        PresentationAutomationFailureCode.InvalidExpectedInputKind,
                    UiPresentationValidation.InvalidExpectedRequired =>
                        PresentationAutomationFailureCode.InvalidExpectedRequired,
                    UiPresentationValidation.InvalidExpectedMaxLength =>
                        PresentationAutomationFailureCode.InvalidExpectedMaxLength,
                    UiPresentationValidation.InvalidFormValue =>
                        PresentationAutomationFailureCode.InvalidFormValue,
                    UiPresentationValidation.InvalidNavigationDirection =>
                        PresentationAutomationFailureCode.InvalidNavigationDirection,
                    UiPresentationValidation.InvalidSelectionState =>
                        PresentationAutomationFailureCode.InvalidSelectionState,
                    UiPresentationValidation.InvalidExpectedChildCount =>
                        PresentationAutomationFailureCode.InvalidExpectedChildCount,
                    UiPresentationValidation.InvalidTimeout =>
                        PresentationAutomationFailureCode.InvalidTimeout,
                    _ => throw new InvalidDataException(
                        "unknown presentation validation result"),
                });
        }
        if (operation.Kind is UiPresentationOperationKind.SetFormValue
            or UiPresentationOperationKind.AssertFormValue
            or UiPresentationOperationKind.WaitFormValue)
        {
            return ApplyFormValuePresentation(operation);
        }
        if (operation.Kind is UiPresentationOperationKind.SubmitForm
            or UiPresentationOperationKind.CancelForm)
        {
            return ApplyFormLifecyclePresentation(operation);
        }
        if (!nodes.TryGetValue(operation.NodeId, out var node)
            || !node.TryGetRealizedControl(out var control))
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                PresentationAutomationFailureCode.TargetUnrealized);
        }
        if (operation.Kind == UiPresentationOperationKind.Activate)
        {
            if (control is not Button button)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.UnfocusableTarget);
            }
            if (!IsControlVisibleInSurface(button))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetNotVisible);
            }
            if (!button.IsEffectivelyEnabled)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetActionUnavailable);
            }
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            return new PresentationAutomationResult(
                true,
                operation.NodeId,
                PresentationAutomationFailureCode.None);
        }
        if (operation.Kind == UiPresentationOperationKind.OpenWindow)
        {
            return OpenPresentationWindow(operation.NodeId, control!);
        }
        if (operation.Kind == UiPresentationOperationKind.CloseWindow)
        {
            return ClosePresentationWindow(operation.NodeId, control!);
        }
        if (operation.Kind == UiPresentationOperationKind.NavigateFocus)
        {
            if (!control!.IsFocused)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetNotFocused);
            }
            var focusManager = TopLevel.GetTopLevel(control)?.FocusManager;
            if (focusManager is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.NavigationRejected);
            }
            RenderedNode? destination = null;
            var moved = operation.Direction switch
            {
                UiFocusNavigationDirection.Next => focusManager.TryMoveFocus(
                    NavigationDirection.Next,
                    new FindNextElementOptions { FocusedElement = control }),
                UiFocusNavigationDirection.Previous => focusManager.TryMoveFocus(
                    NavigationDirection.Previous,
                    new FindNextElementOptions { FocusedElement = control }),
                UiFocusNavigationDirection.First => FocusBoundaryAction(
                    control,
                    first: true) is { } firstDestination
                    && (destination = firstDestination) is not null,
                UiFocusNavigationDirection.Last => FocusBoundaryAction(
                    control,
                    first: false) is { } lastDestination
                    && (destination = lastDestination) is not null,
                _ => throw new InvalidDataException(
                    "validated focus navigation has no direction"),
            };
            destination ??= FocusedActionExcept(control);
            moved = moved || destination is not null;
            if (!moved || destination is null)
            {
                _ = control.Focus();
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.NavigationRejected);
            }
            return new PresentationAutomationResult(
                true,
                operation.NodeId,
                PresentationAutomationFailureCode.None,
                destination.Id);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertVisible
            or UiPresentationOperationKind.WaitVisible)
        {
            var visible = IsControlVisibleInSurface(control!);
            return new PresentationAutomationResult(
                visible,
                operation.NodeId,
                visible
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetNotVisible);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertHidden
            or UiPresentationOperationKind.WaitHidden)
        {
            var hidden = !IsControlVisibleInSurface(control!);
            return new PresentationAutomationResult(
                hidden,
                operation.NodeId,
                hidden
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetStillVisible);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertRealized
            or UiPresentationOperationKind.WaitRealized)
        {
            return new PresentationAutomationResult(
                true,
                operation.NodeId,
                PresentationAutomationFailureCode.None);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFocused
            or UiPresentationOperationKind.WaitFocused)
        {
            return new PresentationAutomationResult(
                control!.IsFocused,
                operation.NodeId,
                control.IsFocused
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetNotFocused);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertUnfocused
            or UiPresentationOperationKind.WaitUnfocused)
        {
            var unfocused = !control!.IsFocused;
            return new PresentationAutomationResult(
                unfocused,
                operation.NodeId,
                unfocused
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetStillFocused);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertEnabled
            or UiPresentationOperationKind.WaitEnabled)
        {
            return new PresentationAutomationResult(
                control!.IsEffectivelyEnabled,
                operation.NodeId,
                control.IsEffectivelyEnabled
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetNotEnabled);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertDisabled
            or UiPresentationOperationKind.WaitDisabled)
        {
            var disabled = !control!.IsEffectivelyEnabled;
            return new PresentationAutomationResult(
                disabled,
                operation.NodeId,
                disabled
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetStillEnabled);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertWindowOpen
            or UiPresentationOperationKind.WaitWindowOpen)
        {
            var open = IsControlInOpenSurfaceWindow(control!);
            return new PresentationAutomationResult(
                open,
                operation.NodeId,
                open
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetWindowUnavailable);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertWindowClosed
            or UiPresentationOperationKind.WaitWindowClosed)
        {
            var open = IsControlInOpenSurfaceWindow(control!);
            return new PresentationAutomationResult(
                !open,
                operation.NodeId,
                open
                    ? PresentationAutomationFailureCode.TargetWindowStillOpen
                    : PresentationAutomationFailureCode.None);
        }
        if (operation.Kind == UiPresentationOperationKind.SetSelection)
        {
            var item = NativeSelectionItem(control!);
            if (item is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetNotSelectable);
            }
            item.IsSelected = operation.State == UiSelectionState.Selected;
            var applied = NativeSelectionState(control!) == operation.State;
            return new PresentationAutomationResult(
                applied,
                operation.NodeId,
                applied
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetSelectionMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertSelection
            or UiPresentationOperationKind.WaitSelection)
        {
            var selectionState = NativeSelectionState(control!);
            if (selectionState is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetNotSelectable);
            }
            var matched = selectionState == operation.State;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetSelectionMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertChildCount
            or UiPresentationOperationKind.WaitChildCount)
        {
            var matched = node.Children.Count == operation.Count;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetChildCountMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertText
            or UiPresentationOperationKind.WaitText)
        {
            var actual = NativeDisplayText(control!);
            var matched = actual is not null
                && StringComparer.Ordinal.Equals(actual, operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetTextMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertAutomationId
            or UiPresentationOperationKind.WaitAutomationId)
        {
            var matched = StringComparer.Ordinal.Equals(
                AutomationProperties.GetAutomationId(control!),
                operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetAutomationIdMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertNodeKind
            or UiPresentationOperationKind.WaitNodeKind)
        {
            var matched = node.Kind == operation.ExpectedKind;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetNodeKindMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertActionKind
            or UiPresentationOperationKind.WaitActionKind)
        {
            var matched = node.ActionKind == operation.ExpectedActionKind;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetActionKindMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertActionLabel
            or UiPresentationOperationKind.WaitActionLabel)
        {
            var matched = node.HasExplicitLabel
                && StringComparer.Ordinal.Equals(node.AutomationName, operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetActionLabelMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertActionAvailable
            or UiPresentationOperationKind.WaitActionAvailable)
        {
            var availability = AvailabilityFor(node);
            return new PresentationAutomationResult(
                availability.IsEnabled,
                operation.NodeId,
                availability.IsEnabled
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetActionUnavailable);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertActionUnavailableReason
            or UiPresentationOperationKind.WaitActionUnavailableReason)
        {
            var availability = AvailabilityFor(node);
            var actualReason = availability.IsEnabled
                ? null
                : availability.UnavailableReason;
            var matched = StringComparer.Ordinal.Equals(actualReason, operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetActionUnavailableReasonMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFormField
            or UiPresentationOperationKind.WaitFormField)
        {
            if (node.FormFieldLabels is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormless);
            }
            if (operation.Field is not { } field
                || !node.FormFieldLabels.TryGetValue(field, out var actual))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormFieldMissing);
            }
            var matched = StringComparer.Ordinal.Equals(actual, operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormFieldMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFormFieldInputKind
            or UiPresentationOperationKind.WaitFormFieldInputKind)
        {
            if (node.FormFieldInputKinds is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormless);
            }
            if (operation.Field is not { } field
                || operation.InputKind is not { } expectedInputKind
                || !node.FormFieldInputKinds.TryGetValue(field, out var actualInputKind))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormFieldMissing);
            }
            var matched = actualInputKind == expectedInputKind;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormFieldInputKindMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFormFieldRequired
            or UiPresentationOperationKind.WaitFormFieldRequired)
        {
            if (node.FormFieldRequired is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormless);
            }
            if (operation.Field is not { } field
                || operation.Required is not { } expectedRequired
                || !node.FormFieldRequired.TryGetValue(field, out var actualRequired))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormFieldMissing);
            }
            var matched = actualRequired == expectedRequired;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormFieldRequiredMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFormFieldMaxLength
            or UiPresentationOperationKind.WaitFormFieldMaxLength)
        {
            if (node.FormFieldMaxLengths is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormless);
            }
            if (operation.Field is not { } field
                || operation.MaxLength is not { } expectedMaxLength
                || !node.FormFieldMaxLengths.TryGetValue(field, out var actualMaxLength))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormFieldMissing);
            }
            var matched = actualMaxLength == expectedMaxLength;
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormFieldMaxLengthMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertFormFieldPlaceholder
            or UiPresentationOperationKind.WaitFormFieldPlaceholder)
        {
            if (node.FormFieldPlaceholders is null)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormless);
            }
            if (operation.Field is not { } field
                || !node.FormFieldPlaceholders.TryGetValue(field, out var actualPlaceholder))
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.TargetFormFieldMissing);
            }
            var matched = StringComparer.Ordinal.Equals(actualPlaceholder, operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormFieldPlaceholderMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertAccessibleName
            or UiPresentationOperationKind.WaitAccessibleName)
        {
            var matched = StringComparer.Ordinal.Equals(
                AutomationProperties.GetName(control!),
                operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetAccessibleNameMismatch);
        }
        if (operation.Kind is UiPresentationOperationKind.AssertAccessibleDescription
            or UiPresentationOperationKind.WaitAccessibleDescription)
        {
            var matched = StringComparer.Ordinal.Equals(
                AutomationProperties.GetHelpText(control!),
                operation.Expected);
            return new PresentationAutomationResult(
                matched,
                operation.NodeId,
                matched
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetAccessibleDescriptionMismatch);
        }
        if (operation.Kind == UiPresentationOperationKind.ScrollIntoView)
        {
            control!.BringIntoView();
            return new PresentationAutomationResult(
                true,
                operation.NodeId,
                PresentationAutomationFailureCode.None);
        }
        if (!control!.Focus())
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                PresentationAutomationFailureCode.FocusRejected);
        }
        return new PresentationAutomationResult(
            true,
            operation.NodeId,
            PresentationAutomationFailureCode.None);
    }

    private PresentationAutomationResult ApplyFormValuePresentation(
        UiPresentationOperation operation)
    {
        if (operation.Field is not { } field
            || !TryGetRegisteredFormField(operation.NodeId, field, out var input))
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                PresentationAutomationFailureCode.TargetFormFieldUnrealized);
        }

        if (operation.Kind == UiPresentationOperationKind.SetFormValue)
        {
            input!.Text = operation.Value;
            var applied = StringComparer.Ordinal.Equals(
                input.Text ?? string.Empty,
                operation.Value);
            return new PresentationAutomationResult(
                applied,
                operation.NodeId,
                applied
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetFormValueMismatch);
        }

        var matched = StringComparer.Ordinal.Equals(
            input!.Text ?? string.Empty,
            operation.Expected);
        return new PresentationAutomationResult(
            matched,
            operation.NodeId,
            matched
                ? PresentationAutomationFailureCode.None
                : PresentationAutomationFailureCode.TargetFormValueMismatch);
    }

    private PresentationAutomationResult ApplyFormLifecyclePresentation(
        UiPresentationOperation operation)
    {
        if (!registeredFormFields.TryGetValue(operation.NodeId, out var registration)
            || !IsRegisteredFormRealized(registration))
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                PresentationAutomationFailureCode.TargetFormUnrealized);
        }

        var button = operation.Kind == UiPresentationOperationKind.SubmitForm
            ? registration.SubmitButton
            : registration.CancelButton;
        if (!button.IsEffectivelyVisible
            || !button.IsEffectivelyEnabled
            || button.Bounds.Width <= 0
            || button.Bounds.Height <= 0)
        {
            return new PresentationAutomationResult(
                false,
                operation.NodeId,
                PresentationAutomationFailureCode.TargetFormActionUnavailable);
        }

        var observedClicks = 0;
        void ObserveClick(object? _, RoutedEventArgs __) => observedClicks++;
        button.Click += ObserveClick;
        try
        {
            button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        }
        finally
        {
            button.Click -= ObserveClick;
        }
        var applied = observedClicks == 1;
        return new PresentationAutomationResult(
            applied,
            operation.NodeId,
            applied
                ? PresentationAutomationFailureCode.None
                : PresentationAutomationFailureCode.TargetFormActionUnavailable);
    }

    private bool TryGetRegisteredFormField(
        string nodeId,
        string field,
        out TextBox? input)
    {
        input = null;
        if (!registeredFormFields.TryGetValue(nodeId, out var registration)
            || !IsRegisteredFormRealized(registration)
            || !registration.Fields.TryGetValue(field, out input)
            || !nodes.TryGetValue(nodeId, out var node)
            || node.FormFieldMaxLengths is not { } maxLengths
            || !maxLengths.TryGetValue(field, out var maxLength)
            || input.MaxLength != maxLength)
        {
            input = null;
            return false;
        }
        return true;
    }

    private static bool IsRegisteredFormRealized(RegisteredFormFields registration) =>
        registration.FormWindow.IsVisible
        && ReferenceEquals(WindowFor(registration.SubmitButton), registration.FormWindow)
        && ReferenceEquals(WindowFor(registration.CancelButton), registration.FormWindow)
        && registration.Fields.Values.All(input =>
            input.IsEffectivelyVisible
            && input.Bounds.Width > 0
            && input.Bounds.Height > 0
            && ReferenceEquals(WindowFor(input), registration.FormWindow));

    private void UnregisterFormFields(string nodeId, ulong generation)
    {
        if (registeredFormFields.TryGetValue(nodeId, out var registration)
            && registration.Generation == generation)
        {
            registeredFormFields.Remove(nodeId);
        }
    }

    private PresentationAutomationResult OpenPresentationWindow(
        string nodeId,
        Control control)
    {
        if (SharedSurfaceWindow(control) is { } attachedWindow)
        {
            if (!attachedWindow.IsVisible)
            {
                try
                {
                    attachedWindow.Show();
                }
                catch (InvalidOperationException)
                {
                    return new PresentationAutomationResult(
                        false,
                        nodeId,
                        PresentationAutomationFailureCode.TargetWindowUnavailable);
                }
            }
            var attachedWindowOpened = attachedWindow.IsVisible;
            return new PresentationAutomationResult(
                attachedWindowOpened,
                nodeId,
                attachedWindowOpened
                    ? PresentationAutomationFailureCode.None
                    : PresentationAutomationFailureCode.TargetWindowUnavailable);
        }
        if (WindowFor(control) is not null)
        {
            return new PresentationAutomationResult(
                false,
                nodeId,
                PresentationAutomationFailureCode.TargetWindowUnavailable);
        }
        if (Surface.GetVisualParent() is not null || Surface.Parent is not null)
        {
            return new PresentationAutomationResult(
                false,
                nodeId,
                PresentationAutomationFailureCode.TargetWindowUnavailable);
        }

        var window = new Window
        {
            Title = "Leserpent automation",
            Width = 720,
            Height = 540,
            MinWidth = 480,
            MinHeight = 360,
            ShowActivated = false,
            Background = LeserpentTheme.Canvas,
            Content = Surface,
        };
        PresentationWindowGenerationCount++;
        ownedPresentationWindow = window;
        window.Closed += (_, _) =>
        {
            window.Content = null;
            if (ReferenceEquals(ownedPresentationWindow, window))
            {
                ownedPresentationWindow = null;
            }
        };
        window.Show();
        var createdWindowOpened = window.IsVisible && ReferenceEquals(window.Content, Surface);
        if (!createdWindowOpened)
        {
            window.Close();
        }
        return new PresentationAutomationResult(
            createdWindowOpened,
            nodeId,
            createdWindowOpened
                ? PresentationAutomationFailureCode.None
                : PresentationAutomationFailureCode.TargetWindowUnavailable);
    }

    private PresentationAutomationResult ClosePresentationWindow(
        string nodeId,
        Control control)
    {
        var window = SharedSurfaceWindow(control);
        if (window is null)
        {
            if (WindowFor(control) is not null)
            {
                return new PresentationAutomationResult(
                    false,
                    nodeId,
                    PresentationAutomationFailureCode.TargetWindowUnavailable);
            }
            return new PresentationAutomationResult(
                true,
                nodeId,
                PresentationAutomationFailureCode.None);
        }
        if (!window.IsVisible)
        {
            return new PresentationAutomationResult(
                true,
                nodeId,
                PresentationAutomationFailureCode.None);
        }
        var closesOwnedWindow = ReferenceEquals(window, ownedPresentationWindow);
        window.Close();
        var closed = !window.IsVisible;
        if (closed && closesOwnedWindow)
        {
            RecreateDetachedSurface(window);
        }
        return new PresentationAutomationResult(
            closed,
            nodeId,
            closed
                ? PresentationAutomationFailureCode.None
                : PresentationAutomationFailureCode.TargetWindowStillOpen);
    }

    private void RecreateDetachedSurface(Window closedWindow)
    {
        var document = semanticRenderer.Document;
        var realizedNodeIds = nodes.Values
            .Where(node => node.IsRealized)
            .Select(node => node.Id)
            .ToArray();
        var previousSurface = Surface;
        previousSurface.Content = null;
        if (previousSurface.Presenter is { } presenter)
        {
            presenter.Content = null;
            presenter.UpdateChild();
        }
        closedWindow.Content = null;
        Surface = new ContentControl();
        Mount(document);
        foreach (var nodeId in realizedNodeIds)
        {
            if (!RealizeNodeForVerification(nodeId))
            {
                throw new InvalidDataException(
                    $"window lifecycle remount lost realized node {nodeId}");
            }
        }
        PresentationTreeRematerializationCount++;
    }

    private Window? SharedSurfaceWindow(Control control)
    {
        var targetWindow = WindowFor(control);
        var surfaceWindow = Surface.GetVisualAncestors().OfType<Window>().FirstOrDefault();
        return targetWindow is not null
            && surfaceWindow is not null
            && ReferenceEquals(targetWindow, surfaceWindow)
                ? targetWindow
                : null;
    }

    private bool IsControlInOpenSurfaceWindow(Control control) =>
        SharedSurfaceWindow(control) is { IsVisible: true };

    private static Window? WindowFor(Control control) =>
        control.GetVisualAncestors().OfType<Window>().FirstOrDefault();

    private RenderedNode? FocusedActionExcept(Control excluded) =>
        nodes.Values.FirstOrDefault(rendered =>
            rendered.ActionKind is not null
            && rendered.TryGetRealizedControl(out var realized)
            && realized!.IsFocused
            && !ReferenceEquals(realized, excluded));

    private RenderedNode? FocusBoundaryAction(Control source, bool first)
    {
        var candidates = first ? nodes.Values : nodes.Values.Reverse();
        foreach (var candidate in candidates)
        {
            if (candidate.ActionKind is null
                || !candidate.TryGetRealizedControl(out var target)
                || target is null
                || ReferenceEquals(target, source))
            {
                continue;
            }
            if (target.IsFocused || target.Focus())
            {
                return candidate;
            }
        }
        return null;
    }

    public async Task<PresentationAutomationResult> ApplyPresentationAsync(
        UiPresentationOperation operation,
        CancellationToken cancellationToken = default)
    {
        if (operation.Kind is not UiPresentationOperationKind.WaitRealized
            and not UiPresentationOperationKind.WaitVisible
            and not UiPresentationOperationKind.WaitHidden
            and not UiPresentationOperationKind.WaitEnabled
            and not UiPresentationOperationKind.WaitDisabled
            and not UiPresentationOperationKind.WaitActionAvailable
            and not UiPresentationOperationKind.WaitActionKind
            and not UiPresentationOperationKind.WaitActionLabel
            and not UiPresentationOperationKind.WaitActionUnavailableReason
            and not UiPresentationOperationKind.WaitAutomationId
            and not UiPresentationOperationKind.WaitNodeKind
            and not UiPresentationOperationKind.WaitWindowOpen
            and not UiPresentationOperationKind.WaitWindowClosed
            and not UiPresentationOperationKind.WaitFocused
            and not UiPresentationOperationKind.WaitUnfocused
            and not UiPresentationOperationKind.WaitSelection
            and not UiPresentationOperationKind.WaitChildCount
            and not UiPresentationOperationKind.WaitText
            and not UiPresentationOperationKind.WaitAccessibleName
            and not UiPresentationOperationKind.WaitAccessibleDescription
            and not UiPresentationOperationKind.WaitFormField
            and not UiPresentationOperationKind.WaitFormFieldInputKind
            and not UiPresentationOperationKind.WaitFormFieldRequired
            and not UiPresentationOperationKind.WaitFormFieldMaxLength
            and not UiPresentationOperationKind.WaitFormFieldPlaceholder
            and not UiPresentationOperationKind.WaitFormValue)
        {
            return await Dispatcher.UIThread.InvokeAsync(
                () => ApplyPresentation(operation));
        }

        var startedAt = Stopwatch.GetTimestamp();
        while (true)
        {
            cancellationToken.ThrowIfCancellationRequested();
            var result = await Dispatcher.UIThread.InvokeAsync(
                () => ApplyPresentation(operation));
            var retryable = result.FailureCode
                == PresentationAutomationFailureCode.TargetUnrealized
                || operation.Kind == UiPresentationOperationKind.WaitVisible
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetNotVisible;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitHidden
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetStillVisible;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitEnabled
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetNotEnabled;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitDisabled
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetStillEnabled;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitActionAvailable
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetActionUnavailable;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitActionLabel
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetActionLabelMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitActionKind
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetActionKindMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitAutomationId
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetAutomationIdMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitNodeKind
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetNodeKindMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitActionUnavailableReason
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetActionUnavailableReasonMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitWindowOpen
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetWindowUnavailable;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitWindowClosed
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetWindowStillOpen;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFocused
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetNotFocused;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitUnfocused
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetStillFocused;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitSelection
                    && result.FailureCode
                        is PresentationAutomationFailureCode.TargetNotSelectable
                            or PresentationAutomationFailureCode.TargetSelectionMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitChildCount
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetChildCountMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitText
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetTextMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitAccessibleName
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetAccessibleNameMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitAccessibleDescription
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetAccessibleDescriptionMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormField
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetFormFieldMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormFieldInputKind
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetFormFieldInputKindMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormFieldRequired
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetFormFieldRequiredMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormFieldMaxLength
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetFormFieldMaxLengthMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormFieldPlaceholder
                    && result.FailureCode
                        == PresentationAutomationFailureCode.TargetFormFieldPlaceholderMismatch;
            retryable = retryable
                || operation.Kind == UiPresentationOperationKind.WaitFormValue
                    && result.FailureCode
                        is PresentationAutomationFailureCode.TargetFormFieldUnrealized
                            or PresentationAutomationFailureCode.TargetFormValueMismatch;
            if (result.Applied || !retryable)
            {
                return result;
            }

            var defaultTimeoutMs = operation.Kind switch
            {
                UiPresentationOperationKind.WaitRealized =>
                    SemanticRenderer.WaitRealizedTimeoutMs,
                UiPresentationOperationKind.WaitVisible =>
                    SemanticRenderer.WaitVisibleTimeoutMs,
                UiPresentationOperationKind.WaitHidden =>
                    SemanticRenderer.WaitVisibleTimeoutMs,
                UiPresentationOperationKind.WaitEnabled =>
                    SemanticRenderer.WaitEnabledTimeoutMs,
                UiPresentationOperationKind.WaitDisabled =>
                    SemanticRenderer.WaitEnabledTimeoutMs,
                UiPresentationOperationKind.WaitActionAvailable =>
                    SemanticRenderer.WaitActionAvailableTimeoutMs,
                UiPresentationOperationKind.WaitActionKind =>
                    SemanticRenderer.WaitActionKindTimeoutMs,
                UiPresentationOperationKind.WaitActionLabel =>
                    SemanticRenderer.WaitActionLabelTimeoutMs,
                UiPresentationOperationKind.WaitActionUnavailableReason =>
                    SemanticRenderer.WaitActionUnavailableReasonTimeoutMs,
                UiPresentationOperationKind.WaitAutomationId =>
                    SemanticRenderer.WaitAutomationIdTimeoutMs,
                UiPresentationOperationKind.WaitNodeKind =>
                    SemanticRenderer.WaitNodeKindTimeoutMs,
                UiPresentationOperationKind.WaitWindowOpen =>
                    SemanticRenderer.WaitWindowOpenTimeoutMs,
                UiPresentationOperationKind.WaitWindowClosed =>
                    SemanticRenderer.WaitWindowClosedTimeoutMs,
                UiPresentationOperationKind.WaitFocused =>
                    SemanticRenderer.WaitFocusedTimeoutMs,
                UiPresentationOperationKind.WaitUnfocused =>
                    SemanticRenderer.WaitUnfocusedTimeoutMs,
                UiPresentationOperationKind.WaitSelection =>
                    SemanticRenderer.WaitSelectionTimeoutMs,
                UiPresentationOperationKind.WaitChildCount =>
                    SemanticRenderer.WaitChildCountTimeoutMs,
                UiPresentationOperationKind.WaitText =>
                    SemanticRenderer.WaitTextTimeoutMs,
                UiPresentationOperationKind.WaitAccessibleName =>
                    SemanticRenderer.WaitAccessibleNameTimeoutMs,
                UiPresentationOperationKind.WaitAccessibleDescription =>
                    SemanticRenderer.WaitAccessibleDescriptionTimeoutMs,
                UiPresentationOperationKind.WaitFormField =>
                    SemanticRenderer.WaitFormFieldTimeoutMs,
                UiPresentationOperationKind.WaitFormFieldInputKind =>
                    SemanticRenderer.WaitFormFieldInputKindTimeoutMs,
                UiPresentationOperationKind.WaitFormFieldRequired =>
                    SemanticRenderer.WaitFormFieldRequiredTimeoutMs,
                UiPresentationOperationKind.WaitFormFieldMaxLength =>
                    SemanticRenderer.WaitFormFieldMaxLengthTimeoutMs,
                UiPresentationOperationKind.WaitFormFieldPlaceholder =>
                    SemanticRenderer.WaitFormFieldPlaceholderTimeoutMs,
                UiPresentationOperationKind.WaitFormValue =>
                    SemanticRenderer.WaitFormValueTimeoutMs,
                _ => throw new InvalidOperationException(
                    "unknown asynchronous presentation wait"),
            };
            var timeout = TimeSpan.FromMilliseconds(
                operation.TimeoutMs ?? defaultTimeoutMs);
            var elapsed = Stopwatch.GetElapsedTime(startedAt);
            if (elapsed >= timeout)
            {
                return new PresentationAutomationResult(
                    false,
                    operation.NodeId,
                    PresentationAutomationFailureCode.WaitTimedOut);
            }
            var delay = TimeSpan.FromMilliseconds(16);
            var remaining = timeout - elapsed;
            await Task.Delay(
                remaining < delay ? remaining : delay,
                cancellationToken).ConfigureAwait(false);
        }
    }

    private bool IsControlVisibleInSurface(Control control)
    {
        if (!control.IsEffectivelyVisible
            || control.Bounds.Width <= 0
            || control.Bounds.Height <= 0
            || Surface.Bounds.Width <= 0
            || Surface.Bounds.Height <= 0)
        {
            return false;
        }
        var origin = control.TranslatePoint(default, Surface);
        if (origin is not { } translated)
        {
            return false;
        }
        var controlBounds = new Rect(
            translated.X,
            translated.Y,
            control.Bounds.Width,
            control.Bounds.Height);
        var viewport = new Rect(0, 0, Surface.Bounds.Width, Surface.Bounds.Height);
        return viewport.Intersects(controlBounds);
    }

    private static string? NativeDisplayText(Control control) => control switch
    {
        TextBlock text => text.Text,
        Button { Content: string text } => text,
        _ => null,
    };

    private static ListBoxItem? NativeSelectionItem(Control control) =>
        control is ListBoxItem direct
            ? direct
            : control.GetVisualAncestors().OfType<ListBoxItem>().FirstOrDefault();

    private static UiSelectionState? NativeSelectionState(Control control) =>
        NativeSelectionItem(control) is { } item
            ? item.IsSelected
                ? UiSelectionState.Selected
                : UiSelectionState.Unselected
            : null;

    public UiEvent CreateFormSubmission(
        string nodeId,
        IReadOnlyDictionary<string, string> values) =>
        semanticRenderer.CreateFormSubmission(nodeId, values);

    public void SetActionAvailability(ActionKind kind, bool enabled, string? unavailableReason)
    {
        if (!enabled && string.IsNullOrWhiteSpace(unavailableReason))
        {
            throw new ArgumentException(
                "disabled actions require an unavailable reason",
                nameof(unavailableReason));
        }
        var availability = new ActionAvailability(enabled, unavailableReason);
        actionAvailability[kind] = availability;
        foreach (var node in nodes.Values)
        {
            if (node.ActionKind == kind
                && node.TryGetRealizedControl(out var control)
                && control is Button button)
            {
                ApplyActionAvailability(
                    button,
                    availability,
                    node.AutomationDescription);
            }
        }
    }

    public AccessibilityAudit AuditAccessibility()
    {
        var automationIds = new HashSet<string>(StringComparer.Ordinal);
        var realized = 0;
        var names = 0;
        var labels = 0;
        var actions = 0;
        var helpTexts = 0;
        foreach (var node in nodes.Values)
        {
            if (!node.TryGetRealizedControl(out var control))
            {
                continue;
            }
            realized++;
            var automationId = AutomationProperties.GetAutomationId(control!);
            if (automationId != node.Id || !automationIds.Add(automationId))
            {
                throw new InvalidDataException("realized control has an invalid or duplicate AutomationId");
            }
            var name = AutomationProperties.GetName(control!);
            if (name != node.AutomationName)
            {
                throw new InvalidDataException($"control '{node.Id}' has an invalid Automation Name");
            }
            names++;
            if (node.HasExplicitLabel)
            {
                labels++;
            }
            var helpText = AutomationProperties.GetHelpText(control!);
            if (helpText != node.AutomationDescription)
            {
                throw new InvalidDataException($"control '{node.Id}' has an invalid Automation HelpText");
            }
            if (node.AutomationDescription is not null)
            {
                helpTexts++;
            }
            if (node.ActionKind is not null)
            {
                if (!node.HasExplicitLabel || control is not Button)
                {
                    throw new InvalidDataException($"action '{node.Id}' is not an explicitly named button");
                }
                actions++;
            }
        }
        var minimumContrast = LeserpentTheme.MinimumTextContrastRatio;
        if (realized == 0 || names != realized || minimumContrast < 4.5)
        {
            throw new InvalidDataException("accessibility audit did not meet the control or contrast floor");
        }
        return new AccessibilityAudit(realized, names, labels, actions, helpTexts, minimumContrast);
    }

    public void Mount(UiDocument document)
    {
        var focusedNodeId = FocusedNodeId;
        pendingFocusNodeId = null;
        var candidate = new SemanticRenderer();
        candidate.Mount(document);
        EnsureRenderable(candidate.Document.Root);

        nodes.Clear();
        var root = BuildSubtree(candidate.Document.Root, null);
        Surface.Content = root.Control;
        semanticRenderer = candidate;
        LastAppliedOperationCount = 0;
        LastReusedNodeCount = 0;
        VerifyIndex();
        ScheduleFocusRestore(focusedNodeId);
    }

    public void Apply(UiPatch patch)
    {
        var focusedNodeId = FocusedNodeId;
        pendingFocusNodeId = null;
        var candidate = new SemanticRenderer();
        candidate.Mount(semanticRenderer.Document);
        candidate.Apply(patch);
        EnsureRenderable(candidate.Document.Root);
        var previousControls = new Dictionary<string, Control>(StringComparer.Ordinal);
        foreach (var pair in nodes)
        {
            if (pair.Value.TryGetRealizedControl(out var control))
            {
                previousControls.Add(pair.Key, control!);
            }
        }

        foreach (var operation in patch.Operations)
        {
            ApplyVisualOperation(operation);
        }
        semanticRenderer = candidate;
        LastAppliedOperationCount = patch.Operations.Count;
        LastReusedNodeCount = previousControls.Count(pair =>
            nodes.TryGetValue(pair.Key, out var node)
            && node.TryGetRealizedControl(out var control)
            && ReferenceEquals(pair.Value, control));
        VerifyIndex();
        ScheduleFocusRestore(focusedNodeId);
    }

    private void ApplyVisualOperation(UiPatchOperation operation)
    {
        switch (operation.Kind)
        {
            case PatchKind.Remove:
                Remove(operation.NodeId!);
                break;
            case PatchKind.Insert:
                Insert(operation.ParentId!, operation.Index!.Value, operation.Node!);
                break;
            case PatchKind.Move:
                Move(operation.NodeId!, operation.ParentId!, operation.Index!.Value);
                break;
            case PatchKind.Update:
                Update(operation.Node!);
                break;
            default:
                throw new InvalidDataException("unknown visual patch operation");
        }
    }

    private void Remove(string nodeId)
    {
        var node = RequireNode(nodeId);
        var parent = node.Parent ?? throw new InvalidDataException("visual root cannot be removed");
        var index = parent.Children.IndexOf(node);
        parent.Children.RemoveAt(index);
        parent.RealizedChildrenHost?.RemoveAt(index);
        Unregister(node);
    }

    private void Insert(string parentId, int index, UiNode node)
    {
        var parent = RequireContainer(parentId);
        var inserted = BuildSubtree(node, parent);
        parent.Children.Insert(index, inserted);
        parent.RealizedChildrenHost?.Insert(index, Hosted(inserted));
    }

    private void Move(string nodeId, string parentId, int index)
    {
        var moving = RequireNode(nodeId);
        var oldParent = moving.Parent
            ?? throw new InvalidDataException("visual root cannot be moved");
        var oldIndex = oldParent.Children.IndexOf(moving);
        oldParent.Children.RemoveAt(oldIndex);
        var hosted = oldParent.RealizedChildrenHost?.RemoveAt(oldIndex);

        var newParent = RequireContainer(parentId);
        moving.Parent = newParent;
        newParent.Children.Insert(index, moving);
        if (newParent.RealizedChildrenHost is { } newHost)
        {
            newHost.Insert(index, hosted ?? Hosted(moving));
        }
    }

    private void Update(UiNode node)
    {
        var previous = RequireNode(node.Id);
        var replacement = CreateShell(node, previous.Parent);
        if (previous.Children.Count > 0 && !replacement.CanContainChildren)
        {
            throw new InvalidDataException("updated visual node cannot contain children");
        }

        previous.RealizedChildrenHost?.Clear();
        foreach (var child in previous.Children)
        {
            child.Parent = replacement;
            replacement.Children.Add(child);
        }

        if (previous.Parent is { } parent)
        {
            var index = parent.Children.IndexOf(previous);
            parent.Children[index] = replacement;
            if (parent.RealizedChildrenHost is { } parentHost)
            {
                parentHost.RemoveAt(index);
                parentHost.Insert(index, Hosted(replacement));
            }
        }
        else
        {
            Surface.Content = replacement.Control;
        }
        nodes[node.Id] = replacement;
    }

    private RenderedNode BuildSubtree(UiNode node, RenderedNode? parent)
    {
        var rendered = CreateShell(node, parent);
        nodes.Add(node.Id, rendered);
        foreach (var child in node.Children)
        {
            var renderedChild = BuildSubtree(child, rendered);
            rendered.Children.Add(renderedChild);
        }
        return rendered;
    }

    private RenderedNode CreateShell(UiNode node, RenderedNode? parent)
    {
        return node.Kind switch
        {
            UiNodeKind.Heading => LazyLeaf(node, parent, () => BuildHeading(node)),
            UiNodeKind.Text or UiNodeKind.HistoryEntry =>
                LazyLeaf(node, parent, () => BuildText(node)),
            UiNodeKind.LogEntry => LazyLeaf(node, parent, () => BuildLogText(node)),
            UiNodeKind.DebuggerFrame =>
                LazyLeaf(node, parent, () => BuildDebuggerFrameText(node)),
            UiNodeKind.Action => LazyLeaf(node, parent, () => BuildAction(node)),
            UiNodeKind.RuntimeCard =>
                LazyContainer(node, parent, false, () => BuildContainer(true, false,
                    node.RuntimeId is { } runtimeId ? instancePanel?.Invoke(runtimeId) : null)),
            UiNodeKind.Section =>
                LazyContainer(node, parent, true, () => BuildContainer(false, true)),
            UiNodeKind.Column => LazyContainer(node, parent, true, () => BuildColumn(true)),
            UiNodeKind.RuntimeWorkspace =>
                LazyContainer(node, parent, false, () => BuildColumn(false)),
            UiNodeKind.DebuggerWorkspace =>
                LazyContainer(node, parent, false, () => BuildColumn(false)),
            _ => throw new InvalidDataException($"unsupported UI node kind: {node.Kind}"),
        };
    }

    private RenderedNode LazyLeaf(
        UiNode node,
        RenderedNode? parent,
        Func<Control> factory) => new(
            node.Id,
            node.Kind,
            () => (InitializeControl(factory(), node), null),
            parent,
            false,
            false,
            node.Action?.Kind,
            node.Selection?.State,
            AutomationName(node),
            node.Accessibility.Label is not null,
            Resolve(node.Accessibility.Description),
            FormFieldLabels(node),
            FormFieldInputKinds(node),
            FormFieldRequired(node),
            FormFieldMaxLengths(node),
            FormFieldPlaceholders(node));

    private RenderedNode LazyContainer(
        UiNode node,
        RenderedNode? parent,
        bool virtualized,
        Func<(Control Control, IChildrenHost ChildrenHost)> factory) => new(
            node.Id,
            node.Kind,
            () =>
            {
                var shell = factory();
                return (InitializeControl(shell.Control, node), shell.ChildrenHost);
            },
            parent,
            true,
            virtualized,
            node.Action?.Kind,
            node.Selection?.State,
            AutomationName(node),
            node.Accessibility.Label is not null,
            Resolve(node.Accessibility.Description),
            FormFieldLabels(node),
            FormFieldInputKinds(node),
            FormFieldRequired(node),
            FormFieldMaxLengths(node),
            FormFieldPlaceholders(node));

    private IReadOnlyDictionary<string, string>? FormFieldLabels(UiNode node) =>
        node.Action?.Form is { } form
            ? form.Fields.ToDictionary(
                field => field.Key,
                field => Resolve(field.Label)!,
                StringComparer.Ordinal)
            : null;

    private static IReadOnlyDictionary<string, UiFormInputKind>? FormFieldInputKinds(UiNode node) =>
        node.Action?.Form is { } form
            ? form.Fields.ToDictionary(
                field => field.Key,
                field => field.InputKind,
                StringComparer.Ordinal)
            : null;

    private static IReadOnlyDictionary<string, bool>? FormFieldRequired(UiNode node) =>
        node.Action?.Form is { } form
            ? form.Fields.ToDictionary(
                field => field.Key,
                field => field.Required,
                StringComparer.Ordinal)
            : null;

    private static IReadOnlyDictionary<string, int>? FormFieldMaxLengths(UiNode node) =>
        node.Action?.Form is { } form
            ? form.Fields.ToDictionary(
                field => field.Key,
                field => field.MaxLength,
                StringComparer.Ordinal)
            : null;

    private IReadOnlyDictionary<string, string?>? FormFieldPlaceholders(UiNode node) =>
        node.Action?.Form is { } form
            ? form.Fields.ToDictionary(
                field => field.Key,
                field => Resolve(field.Placeholder),
                StringComparer.Ordinal)
            : null;

    private TextBlock BuildHeading(UiNode node) => new()
    {
        Text = RequiredText(node),
        Foreground = LeserpentTheme.Primary,
        FontSize = node.Id.EndsWith("title", StringComparison.Ordinal) ? 30 : 19,
        FontWeight = FontWeight.Bold,
        Margin = new Thickness(0, 0, 0, 6),
        TextWrapping = TextWrapping.Wrap,
    };

    private TextBlock BuildText(UiNode node) => new()
    {
        Text = RequiredText(node),
        Foreground = node.Kind == UiNodeKind.HistoryEntry
            ? LeserpentTheme.Muted
            : LeserpentTheme.Body,
        FontSize = 14,
        LineHeight = 21,
        TextWrapping = TextWrapping.Wrap,
    };

    private TextBlock BuildLogText(UiNode node) => new()
    {
        Text = RequiredText(node),
        Foreground = LeserpentTheme.Body,
        FontFamily = new FontFamily("JetBrains Mono, Menlo, monospace"),
        FontSize = 13,
        LineHeight = 20,
        TextWrapping = TextWrapping.Wrap,
    };

    private TextBlock BuildDebuggerFrameText(UiNode node) => new()
    {
        Text = RequiredText(node),
        Foreground = LeserpentTheme.Muted,
        FontFamily = new FontFamily("JetBrains Mono, Menlo, monospace"),
        FontSize = 13,
        LineHeight = 20,
        TextWrapping = TextWrapping.Wrap,
    };

    private Button BuildAction(UiNode node)
    {
        var destructive = node.Action?.Kind is ActionKind.DebuggerCancel;
        var button = new Button
        {
            Content = RequiredText(node),
            Background = destructive ? LeserpentTheme.Destructive : LeserpentTheme.Accent,
            Foreground = destructive ? Brushes.White : Brushes.Black,
            FontWeight = FontWeight.SemiBold,
            Padding = new Thickness(18, 9),
            HorizontalAlignment = Avalonia.Layout.HorizontalAlignment.Left,
            CornerRadius = new CornerRadius(8),
        };
        button.Click += (_, _) => actionInvoked(new(this, node.Id));
        return button;
    }

    private void ApplyActionAvailability(Button button, UiNode node)
    {
        var availability = AvailabilityFor(node);
        ApplyActionAvailability(
            button,
            availability,
            Resolve(node.Accessibility.Description));
    }

    private ActionAvailability AvailabilityFor(UiNode node) =>
        node.Action is { } action
        && actionAvailability.TryGetValue(action.Kind, out var configured)
            ? configured
            : ActionAvailability.Enabled;

    private ActionAvailability AvailabilityFor(RenderedNode node) =>
        node.ActionKind is { } kind
        && actionAvailability.TryGetValue(kind, out var configured)
            ? configured
            : ActionAvailability.Enabled;

    private static void ApplyActionAvailability(
        Button button,
        ActionAvailability availability,
        string? defaultDescription)
    {
        button.IsEnabled = availability.IsEnabled;
        var description = availability.IsEnabled
            ? defaultDescription
            : availability.UnavailableReason;
        AutomationProperties.SetHelpText(button, description);
        ToolTip.SetTip(button, availability.IsEnabled ? null : description);
    }

    private static (Control, IChildrenHost) BuildContainer(bool emphasized, bool virtualized, Control? panel = null)
    {
        var children = panel == null ? BuildChildrenHost(virtualized)
            : new StackChildrenHost(new RuntimeCardLayout());
        if (virtualized)
        {
            children.Control.MaxHeight = 360;
        }
        return (new Border
        {
            Background = emphasized ? LeserpentTheme.Panel : Brushes.Transparent,
            BorderBrush = emphasized ? LeserpentTheme.PanelBorder : Brush.Parse("#332B1E"),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(14),
            Padding = new Thickness(20),
            Margin = new Thickness(0, 4, 0, 10),
            Child = panel == null ? children.Control
                : new StackPanel { Spacing = 12, Children = { children.Control, panel } },
        }, children);
    }

    private static (Control, IChildrenHost) BuildColumn(bool virtualized)
    {
        var children = BuildChildrenHost(virtualized);
        return (children.Control, children);
    }

    private static IChildrenHost BuildChildrenHost(bool virtualized) => virtualized
        ? new VirtualizedChildrenHost()
        : new StackChildrenHost();

    private void ApplyAutomation(Control control, UiNode node)
    {
        control.Tag = node.Id;
        AutomationProperties.SetAutomationId(control, node.Id);
        AutomationProperties.SetName(
            control,
            Resolve(node.Accessibility.Label)
                ?? Resolve(node.Text)
                ?? node.Id);
        if (node.Accessibility.Description is { } description)
        {
            AutomationProperties.SetHelpText(control, Resolve(description));
        }
    }

    private Control InitializeControl(Control control, UiNode node)
    {
        ApplyAutomation(control, node);
        if (control is Button button && node.Action is not null)
        {
            ApplyActionAvailability(button, node);
        }
        if (pendingFocusNodeId == node.Id)
        {
            Dispatcher.UIThread.Post(
                () => RestorePendingFocus(node.Id),
                DispatcherPriority.Loaded);
        }
        return control;
    }

    private void ScheduleFocusRestore(string? nodeId)
    {
        pendingFocusNodeId = nodeId is not null && nodes.ContainsKey(nodeId)
            ? nodeId
            : null;
        if (pendingFocusNodeId is not null
            && nodes[pendingFocusNodeId].TryGetRealizedControl(out var control))
        {
            if (control!.IsFocused)
            {
                pendingFocusNodeId = null;
                return;
            }
            Dispatcher.UIThread.Post(
                () => RestorePendingFocus(pendingFocusNodeId),
                DispatcherPriority.Loaded);
        }
    }

    private void RestorePendingFocus(string? nodeId)
    {
        if (nodeId is null
            || pendingFocusNodeId != nodeId
            || !nodes.TryGetValue(nodeId, out var node)
            || !node.TryGetRealizedControl(out var control))
        {
            return;
        }
        if (control!.Focus())
        {
            pendingFocusNodeId = null;
        }
    }

    private string AutomationName(UiNode node) =>
        Resolve(node.Accessibility.Label) ?? Resolve(node.Text) ?? node.Id;

    private static void EnsureRenderable(UiNode node)
    {
        if (node.Kind is UiNodeKind.Heading or UiNodeKind.Text or UiNodeKind.HistoryEntry
            or UiNodeKind.LogEntry or UiNodeKind.DebuggerFrame or UiNodeKind.Action
            && node.Children.Count > 0)
        {
            throw new InvalidDataException($"leaf UI node '{node.Id}' contains children");
        }
        foreach (var child in node.Children)
        {
            EnsureRenderable(child);
        }
    }

    private void VerifyIndex()
    {
        var visited = new HashSet<string>(StringComparer.Ordinal);
        var root = RequireNode(Document.Root.Id);
        if (!ReferenceEquals(Surface.Content, root.Control))
        {
            throw new InvalidDataException("visual surface does not contain the UI IR root");
        }
        VerifyNode(Document.Root, null, visited);
        if (visited.Count != nodes.Count)
        {
            throw new InvalidDataException("visual node index contains stale entries");
        }
    }

    private void VerifyNode(UiNode semantic, RenderedNode? parent, HashSet<string> visited)
    {
        var rendered = RequireNode(semantic.Id);
        if (!ReferenceEquals(rendered.Parent, parent)
            || rendered.Children.Count != semantic.Children.Count
            || (!rendered.CanContainChildren && semantic.Children.Count != 0)
            || (rendered.RealizedChildrenHost is { } host
                && host.Count != semantic.Children.Count)
            || !visited.Add(semantic.Id))
        {
            throw new InvalidDataException("visual node index diverged from UI IR");
        }
        for (var index = 0; index < semantic.Children.Count; index++)
        {
            if (rendered.Children[index].Id != semantic.Children[index].Id)
            {
                throw new InvalidDataException("visual child order diverged from UI IR");
            }
            if (rendered.RealizedChildrenHost is { } realizedHost)
            {
                var hosted = realizedHost[index];
                if (hosted.NodeId != rendered.Children[index].Id)
                {
                    throw new InvalidDataException("visual child item diverged from its index");
                }
                if (hosted.TryGetContent(out var content)
                    && (!rendered.Children[index].TryGetRealizedControl(out var control)
                        || !ReferenceEquals(content, control)))
                {
                    throw new InvalidDataException("realized child control diverged from its index");
                }
            }
            VerifyNode(semantic.Children[index], rendered, visited);
        }
    }

    private RenderedNode RequireNode(string nodeId) => nodes.TryGetValue(nodeId, out var node)
        ? node
        : throw new InvalidDataException($"visual node '{nodeId}' was not found");

    private RenderedNode RequireContainer(string nodeId)
    {
        var node = RequireNode(nodeId);
        return node.CanContainChildren
            ? node
            : throw new InvalidDataException($"visual parent '{nodeId}' cannot contain children");
    }

    private void Unregister(RenderedNode node)
    {
        foreach (var child in node.Children)
        {
            Unregister(child);
        }
        nodes.Remove(node.Id);
    }

    private string RequiredText(UiNode node) => Resolve(node.Text)
        ?? Resolve(node.Accessibility.Label)
        ?? throw new InvalidDataException($"node '{node.Id}' has no display text");

    private string? Resolve(LocalizedText? text)
    {
        if (text is null)
        {
            return null;
        }
        var value = localizedTextResolver(text);
        if (value.Length is <= 0 or > 1024 || value.Any(char.IsControl))
        {
            throw new InvalidDataException(
                $"localized UI text '{text.Key}' is outside the renderer boundary");
        }
        return value;
    }

    private sealed record ActionAvailability(bool IsEnabled, string? UnavailableReason)
    {
        public static ActionAvailability Enabled { get; } = new(true, null);
    }

    private static VirtualizedItemViewModel Hosted(RenderedNode node) => new(
        node.Id,
        node.SelectionState,
        () => node.Control);

    private sealed record RegisteredFormFields(
        ulong Generation,
        IReadOnlyDictionary<string, TextBox> Fields,
        Window FormWindow,
        Button SubmitButton,
        Button CancelButton);

    private sealed class FormFieldRegistration(
        AvaloniaDocumentRenderer owner,
        string nodeId,
        ulong generation) : IDisposable
    {
        private AvaloniaDocumentRenderer? owner = owner;

        public void Dispose()
        {
            Interlocked.Exchange(ref owner, null)?
                .UnregisterFormFields(nodeId, generation);
        }
    }

    private sealed class RenderedNode(
        string id,
        UiNodeKind kind,
        Func<(Control Control, IChildrenHost? ChildrenHost)> shellFactory,
        RenderedNode? parent,
        bool canContainChildren,
        bool usesVirtualizedHost,
        ActionKind? actionKind,
        UiSelectionState? selectionState,
        string automationName,
        bool hasExplicitLabel,
        string? automationDescription,
        IReadOnlyDictionary<string, string>? formFieldLabels,
        IReadOnlyDictionary<string, UiFormInputKind>? formFieldInputKinds,
        IReadOnlyDictionary<string, bool>? formFieldRequired,
        IReadOnlyDictionary<string, int>? formFieldMaxLengths,
        IReadOnlyDictionary<string, string?>? formFieldPlaceholders)
    {
        private Control? control;
        private IChildrenHost? childrenHost;

        public string Id { get; } = id;
        public UiNodeKind Kind { get; } = kind;
        public Control Control
        {
            get
            {
                if (control is null)
                {
                    var shell = shellFactory();
                    control = shell.Control;
                    childrenHost = shell.ChildrenHost;
                    if (childrenHost is { } host)
                    {
                        foreach (var child in Children)
                        {
                            host.Add(Hosted(child));
                        }
                    }
                }
                return control;
            }
        }
        public IChildrenHost? RealizedChildrenHost => childrenHost;
        public bool CanContainChildren { get; } = canContainChildren;
        public bool UsesVirtualizedHost { get; } = usesVirtualizedHost;
        public ActionKind? ActionKind { get; } = actionKind;
        public UiSelectionState? SelectionState { get; } = selectionState;
        public string AutomationName { get; } = automationName;
        public bool HasExplicitLabel { get; } = hasExplicitLabel;
        public string? AutomationDescription { get; } = automationDescription;
        public IReadOnlyDictionary<string, string>? FormFieldLabels { get; } = formFieldLabels;
        public IReadOnlyDictionary<string, UiFormInputKind>? FormFieldInputKinds { get; } =
            formFieldInputKinds;
        public IReadOnlyDictionary<string, bool>? FormFieldRequired { get; } = formFieldRequired;
        public IReadOnlyDictionary<string, int>? FormFieldMaxLengths { get; } =
            formFieldMaxLengths;
        public IReadOnlyDictionary<string, string?>? FormFieldPlaceholders { get; } =
            formFieldPlaceholders;
        public bool IsRealized => control is not null;
        public RenderedNode? Parent { get; set; } = parent;
        public List<RenderedNode> Children { get; } = [];

        public bool TryGetRealizedControl(out Control? realized)
        {
            realized = control;
            return realized is not null;
        }
    }

    private interface IChildrenHost
    {
        Control Control { get; }
        int Count { get; }
        int UnrealizedCount { get; }
        bool IsVirtualized { get; }
        bool IsVirtualizationActive { get; }
        VirtualizedItemViewModel this[int index] { get; }
        void Add(VirtualizedItemViewModel item);
        void Insert(int index, VirtualizedItemViewModel item);
        VirtualizedItemViewModel RemoveAt(int index);
        void Clear();
    }

    private sealed class StackChildrenHost(Panel? layout = null) : IChildrenHost
    {
        private readonly Panel panel = layout ?? new StackPanel { Spacing = 10 };
        private readonly List<VirtualizedItemViewModel> items = [];

        public Control Control => panel;
        public int Count => items.Count;
        public int UnrealizedCount => 0;
        public bool IsVirtualized => false;
        public bool IsVirtualizationActive => false;
        public VirtualizedItemViewModel this[int index] => items[index];

        public void Add(VirtualizedItemViewModel item)
        {
            items.Add(item);
            panel.Children.Add(item.Content);
        }

        public void Insert(int index, VirtualizedItemViewModel item)
        {
            items.Insert(index, item);
            panel.Children.Insert(index, item.Content);
        }

        public VirtualizedItemViewModel RemoveAt(int index)
        {
            var item = items[index];
            items.RemoveAt(index);
            panel.Children.RemoveAt(index);
            return item;
        }

        public void Clear()
        {
            items.Clear();
            panel.Children.Clear();
        }
    }

    private sealed class VirtualizedChildrenHost : IChildrenHost
    {
        private readonly ObservableCollection<VirtualizedItemViewModel> items = [];
        private readonly ListBox list;

        public VirtualizedChildrenHost()
        {
            list = new ListBox
            {
                ItemsSource = items,
                ItemTemplate = new FuncDataTemplate<VirtualizedItemViewModel>(
                    (item, _) => new VirtualizedItemView { DataContext = item }),
                ItemsPanel = new FuncTemplate<Panel?>(() => new VirtualizingStackPanel
                {
                    CacheLength = 0.75,
                }),
                Background = Brushes.Transparent,
                BorderThickness = new Thickness(0),
            };
        }

        public Control Control => list;
        public int Count => items.Count;
        public int UnrealizedCount => items.Count(item => !item.IsRealized);
        public bool IsVirtualized => true;
        public bool IsVirtualizationActive => list.ItemsPanelRoot is VirtualizingStackPanel;
        public VirtualizedItemViewModel this[int index] => items[index];
        public void Add(VirtualizedItemViewModel item)
        {
            items.Add(item);
            ApplySelection(item);
        }

        public void Insert(int index, VirtualizedItemViewModel item)
        {
            items.Insert(index, item);
            ApplySelection(item);
        }

        public VirtualizedItemViewModel RemoveAt(int index)
        {
            var item = items[index];
            items.RemoveAt(index);
            return item;
        }

        public void Clear() => items.Clear();

        private void ApplySelection(VirtualizedItemViewModel item)
        {
            if (item.SelectionState == UiSelectionState.Selected)
            {
                list.SelectedItem = item;
            }
            else if (ReferenceEquals(list.SelectedItem, item))
            {
                list.SelectedItem = null;
            }
        }
    }
}
