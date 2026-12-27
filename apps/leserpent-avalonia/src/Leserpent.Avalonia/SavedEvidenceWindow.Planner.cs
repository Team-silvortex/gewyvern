using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    private enum PlannerStep { Prepare, Generate, Paste, Approve }

    private readonly Expander planner = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly Button prepare = new();
    private readonly Button setKey = new();
    private readonly Button generate = new();
    private readonly Button checkDraft = new();
    private readonly Button approve = new();
    private readonly TextBox prompt = PlannerText(readOnly: true);
    private readonly TextBox draft = PlannerText(readOnly: false);
    private readonly TextBox preview = PlannerText(readOnly: true);
    private readonly TextBlock planResult = Label("", LeserpentTheme.Body);
    private TimelineCard? offered;
    private TimelinePlan? prepared;
    private Task<HarnessReport?>? plannerTask;
    private Func<TimelineCard, CancellationToken, Task<string>> propose = OpenAiTimelinePlanner.GenerateAsync;

    private static TextBox PlannerText(bool readOnly) => new()
    {
        IsReadOnly = readOnly, IsUndoEnabled = false, AcceptsReturn = true,
        TextWrapping = TextWrapping.Wrap, FlowDirection = FlowDirection.LeftToRight,
        // A 2049th character makes even a truncated paste fail the 2048-byte check.
        MinHeight = 52, MaxHeight = readOnly ? 154 : 90, MaxLength = readOnly ? 0 : 2049,
    };

    private Control PlannerPanel()
    {
        void ActionButton(Button button, string key, PlannerStep action)
        {
            var label = Text("planner_" + key);
            Identify(button, "planner-" + key, label);
            button.Content = label;
            button.Click += async (_, _) =>
            {
                if (button.IsVisible && button.IsEnabled && pendingReview == null)
                    await (plannerTask = RunPlannerAsync(action));
            };
        }

        var title = Text("planner_title");
        planner.Header = Label(title, LeserpentTheme.Primary);
        Identify(planner, "planner", title);
        planner.PropertyChanged += (_, change) =>
        {
            if (change.Property == Expander.IsExpandedProperty && !planner.IsExpanded
                && (plannerTask != null || offered != null || prepared != null))
                CancelReview();
        };
        setKey.Content = Text("planner_set_key");
        Identify(setKey, "planner-set-key", Text("planner_set_key"));
        setKey.Click += async (_, _) =>
        {
            if (pendingReview != null || offered != null || prepared != null || !planner.IsExpanded) return;
            PlanStatus("");
            var setup = new TimelineKeyWindow(locale);
            if (await setup.ShowDialog<bool>(this) && !lifetime.IsCancellationRequested)
                PlanStatus(Text("planner_key_saved"));
        };
        ActionButton(prepare, "prepare", PlannerStep.Prepare);
        ActionButton(generate, "generate", PlannerStep.Generate);
        ActionButton(checkDraft, "check", PlannerStep.Paste);
        ActionButton(approve, "approve", PlannerStep.Approve);
        Identify(prompt, "planner-card", Text("planner_prepare"));
        Identify(draft, "planner-input", Text("planner_input"));
        draft.PlaceholderText = Text("planner_input");
        Identify(preview, "planner-preview", "Lese");
        Identify(planResult, "planner-status", "");
        planner.Content = new StackPanel
        {
            Spacing = 8,
            Children =
            {
                Label($"{OpenAiTimelinePlanner.Model} · {Text("planner_notice")}", LeserpentTheme.Muted),
                new WrapPanel { Children = { prepare, setKey } },
                prompt, generate, draft, checkDraft, planResult, preview, approve,
            },
        };
        ClearPlanner();
        return planner;
    }

    private void PlanStatus(string message)
    {
        planResult.Text = message;
        planResult.IsVisible = message.Length != 0;
        AutomationProperties.SetName(planResult, message);
    }

    private static string DisplayPrompt(TimelineCard card) =>
        OpenAiTimelinePlanner.Describe(card) + "\n" + OpenAiTimelinePlanner.Instructions;

    private void ClearPlanner()
    {
        offered = null;
        prepared = null;
        plannerTask = null;
        prompt.Text = draft.Text = preview.Text = "";
        PlanStatus("");
        RefreshPlanner();
    }

    private void RefreshPlanner()
    {
        var free = displayed != null && pendingReview == null;
        prepare.IsVisible = offered == null && prepared == null;
        prepare.IsEnabled = free;
        setKey.IsVisible = prepare.IsVisible;
        setKey.IsEnabled = free;
        prompt.IsVisible = generate.IsVisible = draft.IsVisible = checkDraft.IsVisible = offered != null;
        generate.IsEnabled = checkDraft.IsEnabled = free && offered != null;
        preview.IsVisible = approve.IsVisible = prepared != null;
        approve.IsEnabled = free && prepared != null;
        if (pendingReview == null)
            cancelReview.IsVisible = offered != null || prepared != null;
    }

    private async Task<HarnessReport?> RunPlannerAsync(PlannerStep step,
        Func<TimelineExecution, CancellationToken, Task<ReadOnlyMemory<byte>>>? execute = null)
    {
        if (busy || !planner.IsExpanded || pendingReview != null || lifetime.IsCancellationRequested
            || displayed is not { } view)
            return null;
        var card = offered;
        var plan = prepared;
        if (step switch
            {
                PlannerStep.Prepare => card != null || plan != null,
                PlannerStep.Generate or PlannerStep.Paste => card == null,
                PlannerStep.Approve => plan == null,
                _ => true,
            }) return null;

        // Consume each offer/approval before yielding. A late result cannot reopen a card.
        var pasted = step == PlannerStep.Paste ? draft.Text : null;
        var visibleOffer = prompt.Text;
        var visibleTarget = planResult.Text;
        var visibleSource = preview.Text;
        using var attempt = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingReview = attempt;
        reviewTask = null;
        review.IsEnabled = false;
        cancelReview.IsVisible = true;
        SetReviewResult("");
        ClearPlanner();
        PlanStatus(DesktopHubCatalogs.Resolve(locale, "lese.busy"));
        bool Current() => !attempt.IsCancellationRequested && ReferenceEquals(view, displayed);
        try
        {
            CheckTimeline(view);
            TimelineExecution? visit = null;
            ReadOnlyMemory<byte> receipt = default;
            if (step == PlannerStep.Prepare)
                card = await TimelinePlanner.DescribeAsync(view, attempt.Token);
            else if (step == PlannerStep.Approve)
            {
                if (visibleSource != plan!.Source || visibleTarget != plan.Target)
                    throw new InvalidDataException("Changed preview");
                visit = TimelinePlanner.Approve(plan!, view);
                receipt = await (execute ?? TimelinePlanner.ExecuteAsync)(visit, attempt.Token);
            }
            else
            {
                TimelinePlanner.CheckCard(view, card!);
                if (visibleOffer != DisplayPrompt(card!))
                    throw new InvalidDataException("Changed offer");
                var proposal = step == PlannerStep.Paste ? pasted ?? "" : await propose(card!, attempt.Token);
                if (!Current()) return null;
                CheckTimeline(view);
                plan = await TimelinePlanner.CheckAsync(view, card!, proposal, attempt.Token);
            }

            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
            if (!Current()) return null;
            CheckTimeline(view);
            if (visit != null)
            {
                var report = TimelinePlanner.Verify(plan!, visit, receipt.Span, view);
                PlanStatus($"{plan!.Target} · {Text("harness_verified")}");
                return report;
            }
            if (step == PlannerStep.Prepare)
            {
                offered = card;
                prompt.Text = DisplayPrompt(card!);
                prompt.CaretIndex = 0;
                PlanStatus("");
            }
            else if (plan != null)
            {
                prepared = plan;
                PlanStatus(plan.Target);
                preview.Text = plan.Source;
                preview.CaretIndex = 0;
            }
            else PlanStatus(Text("planner_abstained"));
        }
        catch (MissingPlannerKeyException)
        {
            if (Current()) PlanStatus(Text("planner_key"));
        }
        catch (Exception error) when (error is InvalidDataException or JsonException)
        {
            if (Current()) PlanStatus(Text(step == PlannerStep.Approve ? "harness_unverified" : "planner_invalid"));
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is HttpRequestException or OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            if (Current()) PlanStatus(Text(step == PlannerStep.Generate ? "planner_failed" : "rule_unavailable"));
        }
        finally
        {
            pendingReview = null;
            review.IsEnabled = displayed != null;
            RefreshPlanner();
        }
        return null;
    }
}
