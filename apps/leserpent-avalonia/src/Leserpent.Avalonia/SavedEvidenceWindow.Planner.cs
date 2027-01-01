using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    private enum PlannerStep { Prepare, Fresh, Generate, Paste, Approve }

    private readonly Expander planner = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly Button prepare = new();
    private readonly Button fresh = new();
    private readonly Button setKey = new();
    private readonly Button generate = new();
    private readonly Button checkDraft = new();
    private readonly Button approve = new();
    private readonly TextBox prompt = PlannerText(readOnly: true);
    private readonly TextBox draft = PlannerText(readOnly: false);
    private readonly TextBox preview = PlannerText(readOnly: true);
    private readonly TextBox localWork = PlannerText(readOnly: true);
    private Expander workDetails = null!;
    private readonly TextBlock planResult = Label("", LeserpentTheme.Body);
    private TimelineCard? offered;
    private TimelinePlan? prepared;
    private Task<HarnessReport?>? plannerTask;
    // A disposable desktop must not inherit a provider or a credential store.
    private static bool LeseFixture => Application.Current?.ApplicationLifetime is
        IClassicDesktopStyleApplicationLifetime { Args: ["--verify-desktop-lese", ..] };
    private Func<TimelineCard, CancellationToken, Task<string>>? propose =
        LeseFixture ? null : OpenAiTimelinePlanner.GenerateAsync;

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
            var label = new TextBlock { TextWrapping = TextWrapping.Wrap };
            button.Content = label;
            BindLabels(() =>
            {
                label.Text = Text("planner_" + key);
                Identify(button, "planner-" + key, label.Text);
            });
            button.Click += async (_, _) =>
            {
                if (button.IsVisible && button.IsEnabled && pendingReview == null)
                    await (plannerTask = RunPlannerAsync(action));
            };
        }

        planner.Header = LocalLabel(() => Text("planner_title"), LeserpentTheme.Primary);
        BindLabels(() =>
        {
            Identify(planner, "planner", Text("planner_title"));
            setKey.Content = Text("planner_set_key");
            Identify(setKey, "planner-set-key", Text("planner_set_key"));
            Identify(prompt, "planner-card", Text("planner_prepare"));
            Identify(draft, "planner-input", Text("planner_input"));
            draft.PlaceholderText = Text("planner_input");
            Identify(localWork, "planner-work", Text("review_work"));
        });
        planner.PropertyChanged += (_, change) =>
        {
            if (change.Property == Expander.IsExpandedProperty && !planner.IsExpanded
                && (plannerTask != null || offered != null || prepared != null))
                CancelReview();
        };
        setKey.Click += async (_, e) => await OnClick(e, ShowPlannerKeyAsync());
        ActionButton(prepare, "prepare", PlannerStep.Prepare);
        ActionButton(fresh, "fresh", PlannerStep.Fresh);
        ActionButton(generate, "generate", PlannerStep.Generate);
        ActionButton(checkDraft, "check", PlannerStep.Paste);
        ActionButton(approve, "approve", PlannerStep.Approve);
        Identify(preview, "planner-preview", "Lese");
        Identify(planResult, "planner-status", "");
        workDetails = new Expander
        {
            Header = LocalLabel(() => Text("review_work"), LeserpentTheme.Primary), Content = localWork,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        ObserveLesePlanner();
        planner.Content = new StackPanel
        {
            Spacing = 8,
            Children =
            {
                LocalLabel(() => $"{OpenAiTimelinePlanner.Model} · {Text("planner_notice")}", LeserpentTheme.Muted),
                new WrapPanel { Children = { prepare, fresh, setKey } },
                prompt, generate, draft, checkDraft, planResult, preview, approve,
                workDetails,
            },
        };
        ClearPlanner();
        return planner;
    }

    private async Task<string> ShowPlannerKeyAsync()
    {
        if (!CanReview || offered != null || prepared != null || !planner.IsExpanded) return "disabled";
        PlanStatus("");
        var revision = LeseRevision;
        var setup = LeseFixture ? TimelineKeyWindow.ForVerification(locale) : new TimelineKeyWindow(locale);
        var saved = await setup.ShowDialog<bool>(this);
        if (lifetime.IsCancellationRequested || revision != LeseRevision) return "superseded";
        if (!saved) return "cancelled";
        PlanStatus("planner_key_saved");
        return "applied";
    }

    private string planKey = "";
    private string? planTarget;

    private void PlanStatus(string key, string? target = null)
    {
        planKey = key;
        planTarget = target;
        var message = StatusText(key);
        if (target != null) message = key.Length == 0 ? target : $"{target} · {message}";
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
        lesePlan = null;
        plannerTask = null;
        prompt.Text = draft.Text = preview.Text = "";
        PlanStatus("");
        RefreshPlanner();
    }

    private void RefreshPlanner()
    {
        RefreshComparisonActions();
        var free = displayed != null && CanReview;
        review.IsEnabled = free;
        var complete = checks is { Pending.Length: 0 };
        var ready = offered == null && prepared == null;
        prepare.IsVisible = ready && !complete;
        fresh.IsVisible = ready && complete;
        prepare.IsEnabled = free && !complete;
        fresh.IsEnabled = free && complete;
        setKey.IsVisible = ready;
        setKey.IsEnabled = free;
        prompt.IsVisible = generate.IsVisible = draft.IsVisible = checkDraft.IsVisible = offered != null;
        checkDraft.IsEnabled = free && offered != null;
        generate.IsEnabled = checkDraft.IsEnabled && propose != null;
        preview.IsVisible = approve.IsVisible = prepared != null;
        approve.IsEnabled = free && prepared != null;
        if (pendingReview == null)
            cancelReview.IsVisible = offered != null || prepared != null;
    }

    private async Task<HarnessReport?> RunPlannerAsync(PlannerStep step,
        Func<TimelineExecution, CancellationToken, Task<ReadOnlyMemory<byte>>>? execute = null)
    {
        if (!CanReview || !planner.IsExpanded || displayed is not { } view)
            return null;
        var card = offered;
        var plan = prepared;
        var pending = checks?.Pending ?? TimelinePlanner.Controls(view).ToArray();
        var complete = pending.Length == 0;
        // An empty remainder cannot create a new card. Starting over is an explicit action.
        var scope = complete ? TimelinePlanner.Controls(view).ToArray() : pending;
        if (step switch
            {
                PlannerStep.Prepare or PlannerStep.Fresh =>
                    card != null || plan != null || (step == PlannerStep.Fresh) != complete,
                PlannerStep.Generate or PlannerStep.Paste => card == null,
                PlannerStep.Approve => plan == null,
                _ => true,
            }) return null;

        // Consume each offer/approval before yielding. A late result cannot reopen a card.
        deferredRead = null;
        var pasted = step == PlannerStep.Paste ? draft.Text : null;
        var visibleOffer = prompt.Text;
        var visibleTarget = planResult.Text;
        var visibleSource = preview.Text;
        using var attempt = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingReview = attempt;
        reviewTask = null;
        cancelReview.IsVisible = true;
        SetReviewResult("");
        ClearPlanner();
        PlanStatus("lese.busy");
        bool Current() => !attempt.IsCancellationRequested && ReferenceEquals(view, displayed);
        try
        {
            CheckTimeline(view);
            TimelineExecution? visit = null;
            ReadOnlyMemory<byte> receipt = default;
            if (step is PlannerStep.Prepare or PlannerStep.Fresh)
                card = await TimelinePlanner.DescribeAsync(view, scope, attempt.Token);
            else if (step == PlannerStep.Approve)
            {
                if (visibleSource != plan!.Source || visibleTarget != plan.Target)
                    throw new InvalidDataException("Changed preview");
                visit = TimelinePlanner.Approve(plan!, view, scope);
                receipt = await (execute ?? TimelinePlanner.ExecuteAsync)(visit, attempt.Token);
            }
            else
            {
                TimelinePlanner.CheckCard(view, card!, scope);
                if (visibleOffer != DisplayPrompt(card!))
                    throw new InvalidDataException("Changed offer");
                generating = step == PlannerStep.Generate;
                string proposal;
                if (step == PlannerStep.Paste) proposal = pasted ?? "";
                else if (propose is { } provider) proposal = await provider(card!, attempt.Token);
                else return null;
                if (!Current()) return null;
                CheckTimeline(view);
                plan = await TimelinePlanner.CheckAsync(view, card!, scope, proposal, attempt.Token);
            }

            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
            if (!Current()) return null;
            CheckTimeline(view);
            if (visit != null)
            {
                var report = TimelinePlanner.Verify(plan!, visit, receipt.Span, view);
                checks?.Confirm(plan!.Target);
                SaveConfirmedProgress();
                PlanStatus("harness_verified", plan!.Target);
                return report;
            }
            if (step is PlannerStep.Prepare or PlannerStep.Fresh)
            {
                prompt.Text = DisplayPrompt(card!);
                prompt.CaretIndex = 0;
                PlanStatus("");
                offered = card;
            }
            else if (plan != null)
            {
                PlanStatus("", plan.Target);
                preview.Text = plan.Source;
                preview.CaretIndex = 0;
                prepared = plan;
            }
            else PlanStatus("planner_abstained");
        }
        catch (MissingPlannerKeyException)
        {
            if (Current()) PlanStatus("planner_key");
        }
        catch (Exception error) when (error is InvalidDataException or JsonException)
        {
            if (Current()) PlanStatus(step == PlannerStep.Approve ? "harness_unverified" : "planner_invalid");
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is HttpRequestException or OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            // The timeout can reach the UI just before the user takes over.
            // Clearing the planner must not erase the uncertain delivery notice.
            modelMayHaveRun |= generating;
            if (Current()) PlanStatus(step == PlannerStep.Generate ? "planner_failed" : "rule_unavailable");
        }
        finally
        {
            generating = false;
            pendingReview = null;
            RefreshPlanner();
        }
        return null;
    }
}
