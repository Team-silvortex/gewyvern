using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;

internal sealed partial class SavedEvidenceWindow
{
    private readonly Border harness = new() { IsVisible = false };
    private readonly Button review = new();
    private readonly Button cancelReview = new() { IsVisible = false };
    private readonly TextBlock reviewResult = Label("", LeserpentTheme.Body);
    private SavedTimeline? displayed;
    private CancellationTokenSource? pendingReview;
    private Task<HarnessReport?>? reviewTask;
    private Func<HarnessRequest, CancellationToken, Task<ReadOnlyMemory<byte>>> visitTimeline =
        TimelineHarness.RunAsync;

    private Border HarnessPanel()
    {
        BindLabels(() =>
        {
            Identify(harness, "harness", Text("harness_title"));
            Identify(review, "harness-run", Text("harness_run"));
            Identify(cancelReview, "harness-cancel", locale.Text(DesktopTextKey.Cancel));
            AutomationProperties.SetHelpText(review, Text("harness_scope"));
            review.Content = Text("harness_run");
            cancelReview.Content = locale.Text(DesktopTextKey.Cancel);
        });
        Identify(reviewResult, "harness-result", "");
        review.Click += async (_, e) =>
        {
            if (CanReview) await (reviewTask = OnClick(e, ReviewTimelineAsync(visitTimeline)));
        };
        cancelReview.Click += (_, _) => CancelReview();
        harness.Background = LeserpentTheme.Panel;
        harness.BorderBrush = LeserpentTheme.PanelBorder;
        harness.BorderThickness = new Thickness(1);
        harness.CornerRadius = new CornerRadius(8);
        harness.Padding = new Thickness(14);
        harness.Child = new StackPanel
        {
            Spacing = 7,
            Children =
            {
                LocalLabel(() => Text("harness_title"), LeserpentTheme.Primary, 16),
                LocalLabel(() => Text("harness_scope"), LeserpentTheme.Muted),
                new WrapPanel { Children = { review, cancelReview } },
                reviewResult,
                PlannerPanel(),
            },
        };
        return harness;
    }

    private string reviewKey = "";

    private void SetReviewResult(string key)
    {
        reviewKey = key;
        var message = StatusText(key);
        reviewResult.Text = message;
        reviewResult.IsVisible = message.Length != 0;
        AutomationProperties.SetName(reviewResult, message);
    }

    private void BindHarness(SavedTimeline? view, TimelineChecks? progress = null)
    {
        if (!ReferenceEquals(view, displayed)) currentAnswer = null;
        displayed = view;
        checks = progress;
        ShowExplanation();
        harness.IsVisible = view != null;
        CancelReview();
    }

    private void CancelReview()
    {
        // A replacement comparison also cancels a visit, including same-value rereads.
        if (pendingReview is { IsCancellationRequested: false }) RetireLeseRead();
        // Even a valid late proposal is discarded. Cancellation cannot tell
        // us that the request never reached the provider.
        modelMayHaveRun |= generating;
        pendingReview?.Cancel();
        reviewTask = null;
        cancelReview.IsVisible = false;
        SetReviewResult("");
        ClearPlanner();
    }

    private async Task<HarnessReport?> ReviewTimelineAsync(
        Func<HarnessRequest, CancellationToken, Task<ReadOnlyMemory<byte>>> execute)
    {
        if (!CanReview || displayed is not { } view)
            return null;
        deferredRead = null;
        using var attempt = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingReview = attempt;
        ClearPlanner();
        cancelReview.IsVisible = true;
        SetReviewResult("lese.busy");
        // Numerical equality alone does not make a replacement the same visit.
        bool Current() => !attempt.IsCancellationRequested && ReferenceEquals(view, displayed);
        try
        {
            CheckTimeline(view);
            var request = TimelineHarness.Approve(view);
            var response = await execute(request, attempt.Token);
            // Process queued selection edits before committing a completed read.
            await Avalonia.Threading.Dispatcher.UIThread.InvokeAsync(
                () => { }, Avalonia.Threading.DispatcherPriority.Background);
            if (!Current()) return null;
            CheckTimeline(view);
            var report = TimelineHarness.Verify(request, response.Span, view);
            checks?.ConfirmTimeline();
            SaveConfirmedProgress();
            SetReviewResult("harness_verified");
            return report;
        }
        catch (Exception error) when (error is InvalidDataException or JsonException)
        {
            if (Current()) SetReviewResult("harness_unverified");
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            if (Current()) SetReviewResult("rule_unavailable");
        }
        finally
        {
            pendingReview = null;
            cancelReview.IsVisible = false;
            RefreshPlanner();
        }
        return null;
    }
}
