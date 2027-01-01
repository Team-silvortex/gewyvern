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
                && !json.Contains("generation\"") && !json.Contains("synthetic.json")
                && !json.Contains("dns-review.json"), "private fields in public response");
            if (answer.Previous != null)
            {
                using var document = JsonDocument.Parse(json);
                var history = document.RootElement.GetProperty("review").GetProperty("previous");
                Require(history.EnumerateObject().Select(p => p.Name).ToHashSet()
                    .SetEquals(["assessment", "timeline"]), "history retained more than the rendered observation");
            }
            if (answer.Protocol?.Result is { } result)
            {
                using var document = JsonDocument.Parse(json);
                var frame = document.RootElement.GetProperty("review").GetProperty("protocol").GetProperty("result");
                var coverage = frame.GetProperty("review").GetProperty("coverage");
                var names = coverage.EnumerateObject().Select(p => p.Name).ToHashSet();
                Require(result.Review.Protocol == "dns"
                    ? names.SetEquals(["source", "udp", "tcp_candidates", "tcp_incomplete"])
                    : names.SetEquals(["source", "connections", "gap_connections", "incomplete", "comparable"]),
                    "coverage keys differ from the offline CLI");
                if (result.Origin == "saved")
                {
                    using var example = JsonDocument.Parse(File.ReadAllBytes(Path.Combine(examples, "dns-review.json")));
                    Require(JsonElement.DeepEquals(frame.GetProperty("review"), example.RootElement), "saved review changed");
                }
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
        await ProbeProtocolReviewAsync(root, Step, observe, Read);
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
        var original = displayed;
        await Step("review.protocol(value: \"saved\")", "review-protocol");
        Require(Read() is { Current: null, FullReceipt: false, Work: null, CanTakeOver: false,
            Protocol: { Report: false, Result: null } }, "hidden timeline leaked into report view");
        await Step("review.protocol(value: \"off\")", "review-protocol");
        Require(ReferenceEquals(displayed, original) && Read() is { Current.Rule: "passed", FullReceipt: true,
            FileA: true, FileB: true, Protocol: null }, "mode switch replaced timeline evidence");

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
        var selection = right.Selection;
        var draining = false;
        LeseTestPicker = async _ =>
        {
            await Task.Yield();
            ClickTakeOver();
            draining = LeseReadback() is { Owner: "human", Busy: true, Draining: true }
                && !handBack.IsEnabled && controlStatus.Text == Text("takeover_drain");
            return left.Path;
        };
        try { await step("review.pick_file(side: \"B\")", "review-pick-file", "superseded"); }
        finally { LeseTestPicker = null; }
        if (!draining || selection != right.Selection || !handBack.IsEnabled
            || last().Review is not { Owner: "human", Busy: false, Draining: false, Current: not null })
            throw new InvalidDataException("A withdrawn picker did not keep its slot until the late selection returned");
        endTakeover.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
        await observe();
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

        // The second window can be gone by the time the reader answers.
        // Returning to the original window doesn't reissue the interrupted offer.
        foreach (var valid in new[] { true, false })
        {
            var calls = 0;
            visitTimeline = async (request, token) =>
            {
                calls++;
                var response = await run(request, token);
                var transient = new Window { ShowInTaskbar = false, ShowActivated = false, Width = 240, Height = 120 };
                transient.Show(this);
                try { await Dispatcher.Yield(DispatcherPriority.Background); }
                finally { transient.Close(); }
                return valid ? response : ReadOnlyMemory<byte>.Empty;
            };
            try { await step("review.run()", "review-run", "superseded"); }
            finally { visitTimeline = run; }
            await observe();
            if (calls != 1 || last().Review is not { Owner: "ready", Busy: false, Current: not null } state
                || state.FullReceipt != valid || reviewResult.Text != Text(valid ? "harness_verified" : "harness_unverified"))
                throw new InvalidDataException("An intervening window lost or replayed the original check");
        }
    }

    internal async Task ProbeLeseRetakesAsync(DesktopStep step, Func<Task> observe,
        Func<DesktopLeseReceipt> last, Func<Task> reopen)
    {
        const string a = "timeline.gap_a", b = "timeline.gap_b";
        var visit = visitRow;
        // Start with a release by the original script. A person can take
        // control while the channel itself is still waiting for the reply.
        await step("review.since(value: \"1797163200136\")", "review-since");
        await step("review.compare()", "review-compare");
        await step("review.take_over()", "review-take-over");
        var paused = last().NextRequestId;
        var interrupted = false;
        visitRow = async (request, token) =>
        {
            var bytes = await visit(request, token);
            ClickTakeOver();
            since.Text = "1797163200152";
            interrupted = request.Target == a && token.IsCancellationRequested && !handBack.IsEnabled;
            return bytes;
        };
        try { await step("review.hand_back()", "review-hand-back", "superseded"); }
        finally { visitRow = visit; }
        if (!interrupted || last().Review is not { Owner: "human", SinceMs: 1797163200152, CanRelease: false,
                Busy: false, Draining: false, Current: null, FullReceipt: false } || !handBack.IsEnabled)
            throw new InvalidDataException("The interrupted script resumed over a human edit");
        await step("review.hand_back()", "", "stale", paused);
        await step("review.hand_back()", "review-hand-back", "disabled");

        // Two manual hand-backs with the new cutoff. A must be checked once;
        // only the interrupted B can be requested again.
        var rows = new List<string>();
        foreach (var replace in new[] { false, true })
        {
            var held = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            visitRow = async (request, token) =>
            {
                rows.Add(request.Target);
                var bytes = await visit(request, token);
                if (request.Target != b) return bytes;
                held.SetResult();
                await release.Task;
                if (replace) throw new InvalidDataException("Late row failure after close");
                return bytes;
            };
            var transfer = StartHandBack();
            try
            {
                if (await Task.WhenAny(held.Task, transfer) != held.Task)
                    throw new InvalidDataException("Expected a held B check");
                await observe();
                if (last().Review is not { Owner: "returning", Busy: true, Draining: false, Work.Pending: [b] })
                    throw new InvalidDataException("Lost pending row before a retake");

                var other = new Window { ShowInTaskbar = false, ShowActivated = false, Width = 240, Height = 120 };
                other.Show(this);
                try
                {
                    await step("review.take_over()", "", "stale");
                    await step("review.hand_back()", "", "disabled");
                    if (last() is not { Window: "blocked", Review: null })
                        throw new InvalidDataException("Competing window exposed the hand-back");
                }
                finally { other.Close(); }

                ClickTakeOver();
                await observe();
                await step("review.hand_back()", "review-hand-back", "disabled");
                if (last().Review is not { Owner: "human", Busy: true, Draining: true, CanRelease: false,
                        FullReceipt: false, Work.Pending: [b] } || handBack.IsEnabled || endTakeover.IsEnabled
                    || controlStatus.Text != Text("takeover_drain") || !progress.Text!.Contains(RowTitle(b)))
                    throw new InvalidDataException("Control and receipt diverged while draining");
                if (replace) await reopen();
            }
            finally
            {
                release.SetResult();
                await transfer;
                visitRow = visit;
            }
            if (replace) break;
            await observe();
            if (last().Review is not { Owner: "human", Busy: false, Draining: false, CanRelease: false,
                    Work: { CheckedNow: [a], Pending: [b] } } || !handBack.IsEnabled || !endTakeover.IsEnabled)
                throw new InvalidDataException("Late success displaced the retained prefix");
            since.Text = "1797163200135";
            since.Text = "1797163200152";
        }
        if (!rows.SequenceEqual([a, b, b])) throw new InvalidDataException("Retake replayed a confirmed row");
        Console.WriteLine("desktop lese retakes: script_interrupted=true manual_gap_a=1 manual_gap_b=2 " +
            "blocked=true late_success=true late_failure_after_close=true");
    }

    private async Task ProbeLeseRecordsAsync(DesktopStep Step, Func<DesktopLeseReview> read)
    {
        await Step("review.pick_record(side: \"A\")", "review-pick-record", "disabled");
        await Step("review.revision(side: \"B\", value: \"11\")", "review-revision", "disabled");
        await Step("review.verify_records(mode: \"on\")", "review-verify-records");
        await Step("review.compare()", "review-compare", "failed");
        if (read() is not { VerifyRecords: true, RevisionAValid: false, Current: null }
            || summary.Text != Text("revision_required"))
            throw new InvalidDataException("Missing revision did not fail the current comparison");

        // Validation finishes synchronously. Retire its error before the session's background readback.
        void ChangeBeforeReadback(object? sender, AvaloniaPropertyChangedEventArgs change)
        {
            if (change.Property == TextBlock.TextProperty && summary.Text == Text("revision_required"))
                Dispatcher.UIThread.Post(() => verifyRecords.IsChecked = false, DispatcherPriority.Normal);
        }
        summary.PropertyChanged += ChangeBeforeReadback;
        try { await Step("review.compare()", "review-compare", "superseded"); }
        finally { summary.PropertyChanged -= ChangeBeforeReadback; }
        if (read() is not { VerifyRecords: false, Busy: false, Current: null, FullReceipt: false }
            || verifyRecords.IsChecked != false || summary.IsVisible)
            throw new InvalidDataException("Retired revision error survived the change of conditions");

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
            await observe();
            if (read() is not { Owner: "returning", Busy: true, Draining: false, CanRelease: false })
                throw new InvalidDataException("A live row was presented as draining");
            cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            await observe();
            await Step("review.take_over()", "review-take-over", "disabled");
            if (read() is not { Owner: "returning", Busy: true, Draining: true, CanRelease: false, CanTakeOver: false })
                throw new InvalidDataException("A cancelled hand-back became a script pause");
            if (controlStatus.Text != Text("takeover_drain") || cancelReview.IsVisible)
                throw new InvalidDataException("Cancelled row still presented as a running check");
        }
        finally
        {
            release.SetResult();
            await handoff;
            visitRow = row;
        }
        await observe();
        if (read() is not { Owner: "human", Busy: false, Draining: false, CanRelease: false })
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

    private async Task ProbeProtocolReviewAsync(string root, DesktopStep Step, Func<Task> observe,
        Func<DesktopLeseReview> read)
    {
        CheckProtocolCountUnits();
        static void Expect(bool ok, string detail)
        {
            if (!ok) throw new InvalidDataException("Desktop protocol review: " + detail);
        }
        DesktopLeseProtocol View() => read() is { Protocol: { } state, Current: null, Work: null,
            FullReceipt: false, CanExplain: false, CanContinue: false, Checkpoint: null }
            ? state : throw new InvalidDataException("Wrong review mode");
        string Fixture(string name) => Path.GetFullPath(Path.Combine(root, "..", "fixtures",
            $"{name}-synthetic.json"));
        await Step("review.protocol(value: \"saved\")", "review-protocol");
        await AwaitReviewActivationAsync();
        Expect(View() is { Mode: "saved", Valid: false, Result: null } && !form.IsEffectivelyVisible,
            "saved summary initial state");
        await Step("review.run()", "review-run", "disabled");
        await Step("review.completed(value: \"1\")", "review-completed", "disabled");
        await Step("review.pick_report(value: \"tcp\")", "review-pick-report", "disabled");
        await Step("review.diagnose()", "review-diagnose", "failed");
        Expect(View().Feedback == "invalid", "missing selection");
        LeseTestPicker = _ => Task.FromResult<string?>(null);
        await Step("review.pick_report(value: \"report\")", "review-pick-report", "cancelled");
        LeseTestPicker = _ => Task.FromResult<string?>(Path.Combine(root, "dns-review.json"));
        await Step("review.pick_report(value: \"report\")", "review-pick-report");
        var missingHost = await DiagnoseAsync((_, _) => throw new FileNotFoundException("leserpentd"));
        Expect(missingHost == "failed" && ProtocolState() is { Feedback: "missing_host", Result: null }
            && protocolMessage.IsEffectivelyVisible && protocolMessage.Text == P("missing_host"),
            "missing local host suggested opening another summary");
        await observe();
        await Step("review.diagnose()", "review-diagnose");
        var saved = View().Result!;
        UpdateLayout();
        CheckInBody(protocolMessage, "saved review");
        CheckInBody(protocolResult.Children[0], "saved origin");
        Expect(saved is { Origin: "saved", Review: { Protocol: "dns", Assessment: "gaps",
            Completion: { Client: 1, Observed: 1 }, Coverage.Udp: { QueryOnly: 1, ResponseOnly: 1,
                AmbiguousId: 1, Incomplete: true } } } && protocolMessage.Text == P("gaps")
            && protocolResult.IsEffectivelyVisible, "matching counts did not repair gaps");
        await Step("review.clear_report(value: \"report\")", "review-clear-report");
        Expect(View() is { Valid: false, Result: null, Feedback: null } && !protocolResult.IsEffectivelyVisible,
            "cleared report retained a result");
        await Step("review.protocol(value: \"dns\")", "review-protocol");
        LeseTestPicker = _ => Task.FromResult<string?>(Fixture("dns-evidence-repeats"));
        await Step("review.pick_report(value: \"report\")", "review-pick-report");
        await Step("review.completed(value: \"1\")", "review-completed");
        await Step("review.timeouts(value: \"1\")", "review-timeouts");
        await Step("review.retransmissions(value: \"1\")", "review-retransmissions");
        await Step("review.secondary(value: \"0\")", "review-secondary", "disabled");
        Expect(View() is { Mode: "dns", Valid: true, Timeouts: "1", Retransmissions: "1" }, "DNS inputs");
        bool reader = File.Exists(Path.Combine(AppContext.BaseDirectory,
            OperatingSystem.IsWindows() ? "gewyvern.exe" : "gewyvern"));
        if (reader)
        {
            await Step("review.diagnose()", "review-diagnose");
            Expect(View().Result == (saved with { Origin = "recomputed" }), "DNS differs from portable summary");
        }
        else
        {
            await Step("review.diagnose()", "review-diagnose", "failed");
            Expect(View() is { Feedback: "unavailable", Result: null }, "missing reader");
        }
        protocolCompleted.Text = "not-a-counter";
        Expect(ProtocolState() is { Completed: null, Valid: false, Feedback: null, Result: null },
            "manual edit retained count or result");
        protocolCompleted.Text = "1";
        await Step("review.diagnose()", "", "stale");
        var late = new TaskCompletionSource<ProtocolReadback>(TaskCreationOptions.RunContinuationsAsynchronously);
        var pending = DiagnoseAsync((_, _) => late.Task);
        protocolCompleted.Text = "2";
        protocolCompleted.Text = "1";
        Expect(ReviewDraining && !diagnose.IsEffectivelyEnabled
            && protocolMessage.IsEffectivelyVisible && protocolMessage.Text == Text("takeover_drain")
            && ProtocolState() is { Feedback: "draining", Result: null }, "no feedback while old reader drained");
        late.SetResult(saved with { Origin = "recomputed" });
        Expect(await pending == "superseded" && !ReviewDraining && !protocolMessage.IsVisible
            && diagnose.IsEffectivelyEnabled && ProtocolState() is { Result: null, Feedback: null }, "late result");
        await observe();
        await Step("review.protocol(value: \"smtp\")", "review-protocol");
        await Step("review.secondary(value: \"1\")", "review-secondary");
        Expect(View() is { Report: false, Retransmissions: null, Completed: null, Secondary: "1" },
            "switch retained incompatible conditions");
        if (reader) await ProbeConnectionReportsAsync(Step, Fixture, View);
        await Step("review.protocol(value: \"off\")", "review-protocol");
        Expect(read().Protocol == null && !busy && form.IsEffectivelyVisible, "return to timeline");
        LeseTestPicker = null;
        Console.WriteLine($"desktop protocol review valid: saved=true recomputed={(reader ? 14 : 0)} " +
            "stale=discarded picker=fixture drain_feedback=true missing_host=simulated count_units=5");
    }

    private static void CheckProtocolCountUnits()
    {
        static ProtocolReadback Read(ProtocolReview review)
        {
            var input = new ProtocolReadback(1, "saved", review);
            var bytes = JsonSerializer.SerializeToUtf8Bytes(input, ProtocolReviewJson.Default.ProtocolReadback);
            return ProtocolReviewClient.Decode(bytes, null);
        }

        foreach (var protocol in new[] { "smtp", "otlp", "kafka", "amqp", "nats" })
        {
            var unit = ProtocolReviewClient.SecondaryFlag(protocol)!["--client-".Length..].Replace('-', '_');
            var claim = new ProtocolReview(1, "protocol_review", protocol, "observed", "observed",
                new(1, 1), new(unit, 2, 2), new("connections", 1, 0, null, true));
            var difference = claim with { Assessment = "gaps", Secondary = new(unit, 2, 1) };
            if (Read(difference).Review != difference)
                throw new InvalidDataException("Client disagreement must remain reviewable");
            var subset = protocol is "smtp" or "otlp";
            try { Read(claim); }
            catch (InvalidDataException) when (subset) { continue; }
            if (subset) throw new InvalidDataException("Accepted an impossible observed subset: " + protocol);
        }
    }

    private async Task ProbeConnectionReportsAsync(DesktopStep step, Func<string, string> fixture,
        Func<DesktopLeseProtocol> view)
    {
        (string Name, string File, ulong Count, ulong? Extra, string Verdict)[] cases =
        [
            ("http", "timing", 4, null, "observed"), ("http2", "ordered", 2, null, "observed"),
            ("grpc", "status", 3, null, "observed"), ("otlp", "grpc", 5, 2, "observed"),
            ("redis", "timing", 8, null, "gaps"), ("postgres", "pending", 1, null, "gaps"),
            ("mysql", "recovery", 11, null, "observed"), ("memcached", "pipeline", 8, null, "observed"),
            ("mqtt", "resume", 2, null, "observed"), ("kafka", "retry", 4, 1, "observed"),
            ("amqp", "channels", 6, 3, "observed"), ("nats", "requests", 3, 3, "observed"),
            ("smtp", "recovery", 3, 1, "observed"),
        ];
        foreach (var (name, sample, count, extra, verdict) in cases)
        {
            await step($"review.protocol(value: \"{name}\")", "review-protocol");
            LeseTestPicker = _ => Task.FromResult<string?>(fixture($"{name}-evidence-{sample}"));
            await step("review.pick_report(value: \"report\")", "review-pick-report");
            await step($"review.completed(value: \"{count}\")", "review-completed");
            if (extra != null) await step($"review.secondary(value: \"{extra}\")", "review-secondary");
            await step("review.diagnose()", "review-diagnose");
            if (view().Result is not { Origin: "recomputed", Review: { } review }
                || review.Protocol != name || review.Assessment != verdict || review.Evidence != verdict
                || review.Completion != new ProtocolCounts(count, count)
                || review.Secondary?.Observed != extra || review.Secondary?.Client != extra
                || !protocolMessage.IsEffectivelyVisible || protocolMessage.Text != P(verdict))
                throw new InvalidDataException($"Desktop protocol mismatch: {name}");
        }
        await step("review.secondary(value: \"0\")", "review-secondary");
        await step("review.diagnose()", "review-diagnose");
        if (view().Result?.Review is not { Protocol: "smtp", Assessment: "gaps", Evidence: "observed",
            Secondary: { Unit: "accepted_messages", Client: 0, Observed: 1 } }
            || !protocolMessage.IsEffectivelyVisible || protocolMessage.Text != P("mismatch"))
            throw new InvalidDataException("Lost protocol count disagreement");
        await step("review.protocol(value: \"http\")", "review-protocol");
        LeseTestPicker = _ => Task.FromResult<string?>(fixture("http-evidence-prefix"));
        await step("review.pick_report(value: \"report\")", "review-pick-report");
        await step("review.completed(value: \"1\")", "review-completed");
        await step("review.diagnose()", "review-diagnose", "failed");
        if (view() is not { Feedback: "limited", Result: null, Report: true, Completed: "1" })
            throw new InvalidDataException("Unsupported comparison misreported");
        await step("review.completed(value: \"\")", "review-completed");
        await step("review.diagnose()", "review-diagnose");
        if (view().Result?.Review is not { Assessment: "observed", Completion: null, Coverage.Comparable: false })
            throw new InvalidDataException("Failed to read the same file without a client count");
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
