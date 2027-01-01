using System.Text;
using System.Text.Json;
using Avalonia;
using Avalonia.Controls;

// The preview is for the person. Do not echo a prompt, draft, key or program.
internal sealed record DesktopLesePlanner(bool Expanded, bool LocalWork, string? RequestId,
    string[] Controls, bool HasDraft, bool CanApprove);

internal sealed partial class SavedEvidenceWindow
{
    private sealed record PlannerLease(object Channel, Task<HarnessReport?> Run);
    private PlannerLease? lesePlan;
    private string? writingLeseDraft;
    private bool LeseOwnsPlan => lesePlan != null && ReferenceEquals(plannerTask, lesePlan.Run)
        && (offered != null || prepared != null || pendingReview != null);

    private void ObserveLesePlanner()
    {
        workDetails.PropertyChanged += (_, change) =>
        {
            if (change.Property == Expander.IsExpandedProperty) LeseChanged();
        };
        // TextChanged is posted. A human edit (even edit/undo) must immediately
        // withdraw the offer, including permission to cancel or collapse it.
        void Changed(object? sender, AvaloniaPropertyChangedEventArgs change)
        {
            if (change.Property != TextBox.TextProperty && change.Property != TextBlock.TextProperty) return;
            if ((offered != null || prepared != null)
                && !(sender == draft && writingLeseDraft != null && draft.Text == writingLeseDraft))
                lesePlan = null;
            LeseChanged();
        }
        draft.PropertyChanged += Changed;
        prompt.PropertyChanged += Changed;
        preview.PropertyChanged += Changed;
        planResult.PropertyChanged += Changed;
        draft.GotFocus += (_, _) =>
        {
            if (!LeseOwnsPlan) return;
            lesePlan = null;
            LeseChanged();
        };
    }

    private DesktopLesePlanner? LesePlannerState(object? channel = null)
    {
        if (LeseDisabledReason is not (null or "planner") || LeseBusy || !CanReview || !LeseControl(planner)
            || displayed is not { } view || checks == null || !ReferenceEquals(currentAnswer?.Timeline, view))
            return null;
        var card = offered ?? prepared?.Card;
        var hasDraft = !string.IsNullOrEmpty(draft.Text);
        if (card != null || hasDraft)
        {
            if (!LeseOwnsPlan || lesePlan?.Channel != channel || !planner.IsExpanded || card == null
                || card.RequestId.Length != 32 || !card.RequestId.All(char.IsAsciiHexDigitLower)) return null;
            try
            {
                CheckTimeline(view);
                var pending = checks.Pending;
                TimelinePlanner.CheckCard(view, card, pending.Length == 0
                    ? TimelinePlanner.Controls(view).ToArray() : pending);
            }
            catch (InvalidDataException) { return null; }
            if (offered != null)
            {
                if (!LeseControl(prompt) || prompt.Text != DisplayPrompt(card)) return null;
            }
            else if (prepared is not { } plan || !ReferenceEquals(plan.View, view)
                || !card.Controls.Contains(plan.Target) || !LeseControl(preview) || !LeseControl(planResult)
                || planResult.Text != plan.Target || preview.Text != plan.Source) return null;
        }
        return new(planner.IsExpanded, planner.IsExpanded && workDetails.IsExpanded,
            offered?.RequestId, offered?.Controls.ToArray() ?? [], hasDraft, prepared != null && LeseControl(approve));
    }

    private string WriteLeseDraft(string value)
    {
        if (offered is not { } card || draft.IsReadOnly || !LeseControl(draft)) return "disabled";
        if (value.Length is 0 or > 2048 || Encoding.UTF8.GetByteCount(value) > 2048) return "invalid_argument";
        try
        {
            var proposal = JsonSerializer.Deserialize(value, TimelinePlanJson.Default.ModelProposal);
            if (proposal == null || proposal.RequestId != card.RequestId
                || Encoding.UTF8.GetByteCount(proposal.Source) > card.SourceBytes) return "invalid_argument";
        }
        catch (JsonException) { return "invalid_argument"; }

        writingLeseDraft = value;
        try { draft.Text = value; }
        finally { writingLeseDraft = null; }
        return LeseOwnsPlan && draft.Text == value ? "applied" : "superseded";
    }

    private async Task<string> ApplyLesePlannerAsync(string action, string value, object channel)
    {
        if (value == null || action != "review-draft" && value != "") return "invalid_argument";
        if (LesePlannerState(channel) is not { } state) return "disabled";
        if (action == "review-planner") return ToggleReview(planner);
        if (!state.Expanded) return "disabled";
        if (action == "review-local-work") return ToggleReview(workDetails);
        if (action == "review-draft") return WriteLeseDraft(value);

        var card = offered;
        var plan = prepared;
        var ready = card == null && plan == null;
        Button? button = action switch
        {
            "review-set-key" when ready => setKey,
            "review-prepare" when ready && checks?.Pending.Length > 0 => prepare,
            "review-fresh" when ready && checks?.Pending.Length == 0 => fresh,
            "review-generate" when card != null => generate,
            "review-check" when card != null && state.HasDraft && LeseControl(draft) => checkDraft,
            "review-approve" when state.CanApprove => approve,
            _ => null,
        };
        if (button == null || !LeseControl(button)) return "disabled";
        var label = action switch
        {
            "review-set-key" => Text("planner_set_key"),
            "review-generate" => $"{Text("planner_generate")}\n{Text("planner_notice")}\n"
                + OpenAiTimelinePlanner.Describe(card!),
            "review-approve" => $"{Text("planner_approve")}\n{plan!.Target}\n{plan.Source}",
            _ => null,
        };
        if (label != null)
        {
            if (await ConfirmReviewLeseAsync(action, label) is { } refusal) return refusal;
            if (!ReferenceEquals(card, offered) || !ReferenceEquals(plan, prepared)
                || LesePlannerState(channel) is not { Expanded: true } || !LeseControl(button)) return "superseded";
        }

        var before = plannerTask;
        var retired = retiredReads;
        var click = new LeseClick();
        button.RaiseEvent(click);
        if (button == setKey) return click.Completion is Task<string> setup ? await setup : "disabled";
        // The real button consumes the previous offer and installs its own
        // task synchronously. Never adopt a later manual click on completion.
        if (plannerTask is not { } run || ReferenceEquals(run, before)) return "disabled";
        var lease = lesePlan = new(channel, run);
        var report = await run;
        if (retired != retiredReads || !ReferenceEquals(run, plannerTask) || !ReferenceEquals(lease, lesePlan)
            || lifetime.IsCancellationRequested || !IsVisible || LesePlannerState(channel) == null) return "superseded";
        if (button == approve)
            return report is { Status: "verified" } && planTarget == plan!.Target ? "applied" : "failed";
        if (button == prepare || button == fresh) return offered != null ? "applied" : "failed";
        if (planKey == "planner_failed") return "unknown";
        return prepared != null || planKey == "planner_abstained" ? "applied" : "failed";
    }
}
