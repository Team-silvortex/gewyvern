using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    internal delegate Task DesktopStep(string source, string action, string status = "applied", string? old = null);

    // Only the selection replies are supplied here. The host still raises the
    // real clicks, reads the files and checks receipts using its local helpers.
    internal async Task ProbeDesktopLeseReviewAsync(string examples, DesktopStep Step,
        Func<Task> observe, Func<DesktopLeseReceipt> last)
    {
        static void Require(bool ok, string detail)
        {
            if (!ok) throw new InvalidDataException($"Desktop review: {detail}");
        }

        DesktopLeseReview Read()
        {
            if (last() is not { Window: "review", Review: { } answer } receipt)
                throw new InvalidDataException("Missing desktop review");
            var json = JsonSerializer.Serialize(receipt, DesktopLeseJson.Default.DesktopLeseReceipt);
            Require(!json.Contains("dns-saved") && !json.Contains("dns-overlap") && !json.Contains("runtime")
                && !json.Contains("dns-binding") && !json.Contains("east/dns") && !json.Contains("west/dns")
                && !json.Contains(Path.GetFullPath(examples)) && !json.Contains("sha256")
                && !json.Contains("generation\""), "private fields in public response");
            if (answer.Previous != null)
            {
                using var document = JsonDocument.Parse(json);
                var history = document.RootElement.GetProperty("review").GetProperty("previous");
                Require(history.EnumerateObject().Select(p => p.Name).ToHashSet()
                    .SetEquals(["assessment", "timeline"]), "history retained more than the rendered observation");
            }
            return answer;
        }

        Width = MinWidth;
        Height = MinHeight;
        var root = Path.GetFullPath(examples);
        Task<string?> Pick(string key) => Task.FromResult<string?>(Path.Combine(root, key switch
        {
            "A" => "dns-saved-a.json",
            "B" => "dns-saved-b.json",
            "record-A" => "dns-binding-a.json",
            "record-B" => "dns-binding-b.json",
            "rule" => "dns-overlap.lese",
            _ => throw new InvalidDataException("Unexpected picker"),
        }));
        Require(Read() is { DisabledReason: null, Owner: "ready", FileA: false, FileB: false,
            RuleSelected: false, Current: null, CanTakeOver: false }, "unexpected initial state");
        await Step("review.run()", "review-run", "disabled");
        await Step("review.why()", "review-why", "disabled");
        await Step("review.hand_back()", "review-hand-back", "disabled");
        await Step("review.clear_file(side: \"B\")", "review-clear-file", "disabled");
        await Step("review.pick_file(side: \"file.json\")", "", "invalid_argument");
        await Step("review.since(value: \"-1\")", "", "invalid_argument");
        LeseTestPicker = _ => Task.FromResult<string?>(null);
        await Step("review.pick_file(side: \"A\")", "review-pick-file", "cancelled");
        Require(!Read().FileA && !busy, "cancelled file selection");
        LeseTestPicker = async key =>
        {
            since.Text = "1";
            since.Text = "";
            return await Pick(key);
        };
        await Step("review.pick_file(side: \"A\")", "review-pick-file", "superseded");
        Require(!Read().FileA && !busy, "late selection after same-value edit");
        LeseTestPicker = Pick;
        await Step("review.pick_file(side: \"A\")", "review-pick-file");
        Require(Read() is { FileA: true, FileB: false } && left.File.Text == "dns-saved-a.json", "pick A");
        await Step("review.pick_file(side: \"B\")", "review-pick-file");
        await Step("review.clear_file(side: \"B\")", "review-clear-file");
        Require(Read() is { FileA: true, FileB: false }, "clear only B");
        await Step("review.pick_file(side: \"B\")", "review-pick-file");
        await Step("review.pick_rule()", "review-pick-rule");
        Require(Read() is { FileA: true, FileB: true, RuleSelected: true }, "saved files and rule");
        await Step("review.clear_rule()", "review-clear-rule");
        Require(!Read().RuleSelected && !ruleFile.IsVisible, "clear rule");
        await Step("review.pick_rule()", "review-pick-rule");
        await Step("review.since(value: \"1797163200135\")", "review-since");
        await Step("review.compare_verify()", "review-compare-verify");
        Require(Read() is { SinceMs: 1797163200135, FullReceipt: true, Current: { Assessment: "overlapping_facts",
            Rule: "passed", Timeline: { Reported: "overlap", OverlapMs: 19, Causality: "not_established" } },
            Work: { CheckedNow: ["timeline.recorded"], Pending: [] } }
            && summary.Text == Text("overlapping_facts") && ruleResult.Text == Text("rule_passed"), "first receipt");
        CheckTimeline(displayed!);

        await Step("review.since(value: \"1797163200136\")", "review-since");
        Require(Read() is { Current: null, FullReceipt: false, Work: null, HasPrevious: true,
            Previous: null, CanContinue: true } && !summary.IsVisible
            && AutomationProperties.GetLiveSetting(summary) == AutomationLiveSetting.Off, "retired comparison");
        reviewBody.ScrollToHome();
        await Step("review.previous()", "review-previous");
        UpdateLayout();
        Require(previous.Bounds.Height > reviewBody.Viewport.Height
            && previous.TranslatePoint(default, reviewBody) is { Y: >= -1 and <= 1 },
            $"long history must start at its header: {previous.TranslatePoint(default, reviewBody)}" +
            $" height={previous.Bounds.Height} viewport={reviewBody.Viewport}");
        Require(Read() is { Current: null, Previous.Assessment: "overlapping_facts" }
            && previousText.IsEffectivelyVisible && previousText.Text!.Contains(Text("overlapping_facts")),
            "previous is not current");
        await Step("review.compare()", "review-compare");
        Require(Read() is { SinceMs: 1797163200136, FullReceipt: false, BeforeCutoffA: 1, BeforeCutoffB: null,
            Current: { Assessment: "gaps", Rule: "rejected", Timeline: { OverlapMs: 19, LeftGap: "before_cutoff" } },
            Work: { StillSupported: ["timeline.recorded"], Pending: ["timeline.gap_a"], CheckedNow: [] },
            CanExplain: true, Explanation: null, Previous: null } && summary.Text == Text("gaps")
            && ruleResult.Text == Text("rule_rejected"), "one-millisecond change");
        CheckTimeline(displayed!);
        var before = localWork.Text;
        reviewBody.ScrollToHome();
        await Step("review.why()", "review-why");
        UpdateLayout();
        CheckInBody(whyText, "Lese reason");
        Require(Read().Explanation is [{ Row: "timeline.recorded", Reason: "same_span" },
                { Row: "timeline.gap_a", Reason: "added" }] && localWork.Text == before
            && whyText.IsEffectivelyVisible && whyText.Text!.Contains(Text("why_span"))
            && whyText.Text.Contains(Text("why_new")) && cutoffExplanation.IsEffectivelyVisible, "explanation");
        await Step("review.continue()", "review-continue");
        Require(Read() is { Work: { CheckedNow: ["timeline.gap_a"], Pending: [], StillSupported: ["timeline.recorded"] },
            CanContinue: false, FullReceipt: false, Explanation.Length: 2, Current.Assessment: "gaps" }
            && progress.Text!.Contains(Text("review_complete")), "row receipts are not a full visit");
        await Step("review.continue()", "review-continue", "disabled");
        await Step("review.run()", "review-run");
        Require(Read() is { Current.Assessment: "gaps", FullReceipt: true }, "verified gap");
        await Step("review.take_over()", "review-take-over");
        Require(Read() is { Owner: "paused", CanRelease: true, CanExplain: false, CanContinue: false,
            CanTakeOver: false } && handBack.IsEffectivelyEnabled
            && controlStatus.Text == Text("script_pause")
            && AutomationProperties.GetName(controlStatus) == controlStatus.Text, "pause");
        await Step("review.run()", "review-run", "disabled");
        var old = displayed;
        await Step("review.end_takeover()", "review-end-takeover");
        Require(Read().Owner == "ready" && ReferenceEquals(old, displayed), "end without reread");
        await AwaitReviewActivationAsync();
        await Step("review.take_over()", "review-take-over");
        Require(since.IsFocused, "pause did not expose the editable cutoff");
        await Step("review.hand_back()", "review-hand-back");
        await Dispatcher.Yield(DispatcherPriority.Background);
        UpdateLayout();
        CheckInBody(progress, "Lese hand-back feedback");
        Require(Read() is { Owner: "ready", Busy: false, FullReceipt: false,
            Work: { StillSupported.Length: 2, Pending: [], CheckedNow: [] } }
            && !ReferenceEquals(old, displayed), "hand-back must reread even an unchanged pair");
        await ProbeLeseInterventionAsync(Step, observe, Read);
        await ProbeReviewRacesAsync(Step, observe, Read);
        await ProbeLeseRecordsAsync(Step, Read);
        LeseTestPicker = null;
        await ProbeLeseRoutingAsync(Step, observe, last);
        Console.WriteLine("desktop lese review valid: picker=fixture actual_readers=true overlap_ms=19 " +
            "cutoff_delta_ms=1 remaining=gap_a human_control=true retained=true late_withdrawn=true " +
            "cancel_drain=true replaced=true independent=true binding=matched-mismatched-restored " +
            "history=observation_only blocked_readback=true paused_offers=true model_requests=0");
    }

    private async Task ProbeLeseRoutingAsync(DesktopStep step, Func<Task> observe,
        Func<DesktopLeseReceipt> last)
    {
        await step("review.compare()", "review-compare");
        var run = visitTimeline;
        var other = new Window { ShowInTaskbar = false, ShowActivated = false, Width = 240, Height = 120 };
        visitTimeline = async (request, token) =>
        {
            var response = await run(request, token);
            other.Show(this);
            return response;
        };
        try
        {
            await step("review.run()", "review-run", "superseded");
            if (last() is not { Window: "blocked", Review: null })
                throw new InvalidDataException("A blocked review exposed an answer");
        }
        finally
        {
            visitTimeline = run;
            other.Close();
        }
        await observe();
        if (last().Review is not { Owner: "ready", FullReceipt: true })
            throw new InvalidDataException("Lost the completed observation behind a temporary window");
    }

    private async Task ProbeLeseRecordsAsync(DesktopStep Step, Func<DesktopLeseReview> read)
    {
        await Step("review.pick_record(side: \"A\")", "review-pick-record", "disabled");
        await Step("review.revision(side: \"B\", value: \"11\")", "review-revision", "disabled");
        await Step("review.verify_records(mode: \"on\")", "review-verify-records");
        await Step("review.alias(side: \"A\", value: \"east/dns\")", "review-alias");
        await Step("review.alias(side: \"B\", value: \"west/dns\")", "review-alias");
        await Step("review.revision(side: \"A\", value: \"7\")", "review-revision");
        await Step("review.revision(side: \"B\", value: \"11\")", "review-revision");
        await Step("review.pick_record(side: \"A\")", "review-pick-record");
        await Step("review.pick_record(side: \"B\")", "review-pick-record");
        if (read() is not { VerifyRecords: true, RevisionAValid: true, RevisionBValid: true, RecordA: true,
            RecordB: true, Current: null } || left.Selector(true) != "east/dns@7" || right.Selector(true) != "west/dns@11")
            throw new InvalidDataException("Record selectors did not reach the correct inputs");
        await Step("review.compare_verify()", "review-compare-verify");
        if (read() is not { Current: { Assessment: "overlapping_facts", BindingA: "consistent",
            BindingB: "consistent", Rule: "passed" }, FullReceipt: true })
            throw new InvalidDataException("Missing saved source agreement");
        await Step("review.revision(side: \"B\", value: \"12\")", "review-revision");
        await Step("review.compare()", "review-compare");
        if (read() is not { Current: { Assessment: "gaps", BindingA: "consistent",
            BindingB: "revision_mismatch", Rule: "rejected" }, FullReceipt: false }
            || right.Result.Children.OfType<TextBlock>().Single().Text != Text("revision_mismatch"))
            throw new InvalidDataException("Wrong revision did not isolate B");
        await Step("review.clear_record(side: \"B\")", "review-clear-record");
        if (read() is not { RecordA: true, RecordB: false, FileA: true, FileB: true, Current: null })
            throw new InvalidDataException("Clearing record B disturbed the other selections");
        await Step("review.revision(side: \"B\", value: \"11\")", "review-revision");
        await Step("review.compare()", "review-compare");
        if (read().Current is not { BindingA: "consistent", BindingB: "missing_record" })
            throw new InvalidDataException("Missing record B was silently ignored");
        await Step("review.pick_record(side: \"B\")", "review-pick-record");
        await Step("review.compare_verify()", "review-compare-verify");
        if (read() is not { FullReceipt: true, Current: { BindingA: "consistent", BindingB: "consistent" } })
            throw new InvalidDataException("Fresh sources could not recover");
        await Step("review.verify_records(mode: \"off\")", "review-verify-records");
        if (read() is not { VerifyRecords: false, RecordA: false, RecordB: false, Current: null, FullReceipt: false })
            throw new InvalidDataException("Hidden records remained current");
    }

    private async Task ProbeReviewRacesAsync(DesktopStep Step, Func<Task> observe, Func<DesktopLeseReview> read)
    {
        // Keep a real reply in flight while the person cancels the hand-back.
        ClickTakeOver();
        since.Text = "1797163200137";
        var row = visitRow;
        var arrived = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        visitRow = async (request, token) =>
        {
            var bytes = await row(request, token);
            arrived.SetResult();
            await release.Task;
            return bytes;
        };
        var handoff = StartHandBack();
        try
        {
            if (await Task.WhenAny(arrived.Task, handoff) != arrived.Task || !cancelReview.IsEnabled)
                throw new InvalidDataException("Expected an interruptible row");
            cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            await observe();
            await Step("review.take_over()", "review-take-over", "disabled");
            if (read() is not { Owner: "returning", Busy: true, CanRelease: false, CanTakeOver: false })
                throw new InvalidDataException("A cancelled hand-back became a script pause");
        }
        finally
        {
            release.SetResult();
            await handoff;
            visitRow = row;
        }
        await observe();
        if (read() is not { Owner: "human", Busy: false, CanRelease: false })
            throw new InvalidDataException("The cancellation did not return control to the person");
        await Step("review.hand_back()", "review-hand-back", "disabled");
        endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        await observe();

        var run = visitTimeline;
        SavedComparison? replacement = null;
        visitTimeline = async (request, token) =>
        {
            var bytes = await run(request, token);
            replacement = await CompareFromFormAsync(false);
            return bytes;
        };
        try { await Step("review.compare_verify()", "review-compare-verify", "superseded"); }
        finally { visitTimeline = run; }
        if (replacement == null || !ReferenceEquals(displayed, replacement.Timeline) || read().FullReceipt)
            throw new InvalidDataException("A replaced comparison inherited the withdrawn whole visit");

        // Reselecting B leaves only the recorded span to check, with no inherited
        // rows. Clearing unrelated history cannot withdraw that independent read.
        await Step("review.since(value: \"1797163200135\")", "review-since");
        await Step("review.pick_file(side: \"B\")", "review-pick-file");
        await Step("review.compare()", "review-compare");
        if (read() is not { HasPrevious: true, Work: { StillSupported: [], Pending: ["timeline.recorded"] } })
            throw new InvalidDataException("Expected a check independent of history");
        await Step("review.previous()", "review-previous");
        visitRow = async (request, token) =>
        {
            var bytes = await row(request, token);
            clearPrevious.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            return bytes;
        };
        try { await Step("review.continue()", "review-continue"); }
        finally { visitRow = row; }
        if (read() is not { HasPrevious: false, Work: { Pending: [], CheckedNow: ["timeline.recorded"] } })
            throw new InvalidDataException("History hid an independently confirmed read");
    }

    private async Task ProbeLeseInterventionAsync(DesktopStep Step, Func<Task> observe,
        Func<DesktopLeseReview> read)
    {
        await Step("review.take_over()", "review-take-over");
        since.Text = "1797163200135";
        since.Text = "1797163200136";
        await Step("review.hand_back()", "", "stale");
        await Step("review.hand_back()", "review-hand-back", "disabled");
        await Step("review.end_takeover()", "review-end-takeover", "disabled");
        await Step("review.since(value: \"\")", "review-since", "disabled");
        if (read() is not { Owner: "human", CanRelease: false, SinceMs: 1797163200136, Current: null }
            || controlStatus.Text != Text("in_control") || AutomationProperties.GetName(controlStatus) != controlStatus.Text)
            throw new InvalidDataException("An A-B-A edit did not retire the script's pause");
        await StartHandBack();
        await observe();
        if (read() is not { Owner: "ready", Work.Pending: [] })
            throw new InvalidDataException("Cannot resume from the manual hand-back");

        await Step("review.since(value: \"1797163200135\")", "review-since");
        var run = visitTimeline;
        try
        {
            // A valid comparison alone cannot stand in for a failed visit.
            visitTimeline = (_, _) => Task.FromResult(ReadOnlyMemory<byte>.Empty);
            await Step("review.compare_verify()", "review-compare-verify", "failed");
            if (read() is not { FullReceipt: false, Current.Assessment: "overlapping_facts" }
                || reviewResult.Text != Text("harness_unverified"))
                throw new InvalidDataException("Failed visit reported as successful");

            visitTimeline = async (request, token) =>
            {
                var bytes = await run(request, token);
                ClickTakeOver();
                since.Text = "1797163200136";
                if (pendingReview is not { IsCancellationRequested: true } || handBack.IsEnabled)
                    throw new InvalidDataException("Control returned before the previous read drained");
                return bytes;
            };
            await Step("review.run()", "review-run", "superseded");
        }
        finally { visitTimeline = run; }
        if (read() is not { Owner: "human", Current: null, FullReceipt: false, Busy: false }
            || reviewResult.IsVisible || !handBack.IsEnabled)
            throw new InvalidDataException("Retired visit displaced the human edit");
        await Step("review.hand_back()", "review-hand-back", "disabled");
        await StartHandBack();
        await observe();
        if (read() is not { Owner: "ready", Work.Pending: [], BeforeCutoffA: 1,
                FullReceipt: false, Current.Assessment: "gaps" })
            throw new InvalidDataException("The hand-back did not use the operator's condition");
        await Step("review.run()", "review-run");
        if (!read().FullReceipt) throw new InvalidDataException("No fresh whole receipt after hand-back");
    }
}
