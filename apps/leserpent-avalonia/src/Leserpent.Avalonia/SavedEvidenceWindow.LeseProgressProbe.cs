using System.Text.Json;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class SavedEvidenceWindow
{
    // One native Hub, three distinct modal lifetimes, one disposable progress slot.
    // Opening goes through the ordinary Hub action, not a directly constructed window.
    internal static async Task<HashSet<string>> VerifyLeseProgressAsync(HubWindow hub, DesktopLeseSession session,
        string examples)
    {
        static void Check(bool condition, string message)
        {
            if (!condition) throw new InvalidDataException("Desktop Lese progress: " + message);
        }
        var result = session.Start();
        var total = 0;
        var positive = new HashSet<string>(StringComparer.Ordinal);
        DesktopLeseReview Read() => result is { Window: "review", Review: { } state }
            ? state : throw new InvalidDataException("Expected a visible review");

        async Task<DesktopLeseReceipt> Send(string call, bool? startOnly = null)
        {
            var id = result.NextRequestId;
            var request = call == "" ? new DesktopLeseRequest(1, id, Observe: true, StartOnly: startOnly)
                : new DesktopLeseRequest(1, id, "fn main() = " + call, StartOnly: startOnly);
            result = await session.StepAsync(JsonSerializer.SerializeToUtf8Bytes(request,
                DesktopLeseJson.Default.DesktopLeseRequest), CancellationToken.None);
            var json = JsonSerializer.Serialize(result, DesktopLeseJson.Default.DesktopLeseReceipt);
            Check(result.RequestId == id && result.NextRequestId != id && result.NextRequestId.Length == 32,
                "request correlation");
            Check(!json.Contains("fixture-") && !json.Contains("Amber") && !json.Contains("local-orchestra")
                && !json.Contains("dns-saved") && !json.Contains("gui.find") && !json.Contains("manual revision")
                && !json.Contains(Path.GetFullPath(examples)), "private fields in reply");
            if (result.Status == "applied") positive.Add(result.Action);
            Console.WriteLine($"desktop lese review step={++total} action={result.Action} status={result.Status} " +
                $"checkpoint={result.Review?.Checkpoint} visit={result.Review?.Progress?.Visit?.Status}");
            return result;
        }

        async Task Step(string call, string action, string status = "applied", Action? intervene = null)
        {
            var task = Send(call);
            if (call.StartsWith("review.request_", StringComparison.Ordinal) && status != "disabled")
            {
                var owner = hub.LeseReview!;
                var deadline = Environment.TickCount64 + 5000;
                var answered = false;
                while (!task.IsCompleted && Environment.TickCount64 < deadline && !answered)
                {
                    await Task.Delay(10);
                    if (!owner.OwnedWindows.OfType<DesktopLeseConsent>().Any(w => w.IsVisible)) continue;
                    intervene?.Invoke();
                    intervene = null;
                    answered = DesktopLeseConsent.RespondForProbe(owner, action, status != "cancelled");
                }
                if (!answered)
                    foreach (var prompt in owner.OwnedWindows.OfType<DesktopLeseConsent>().ToArray()) prompt.Close(false);
                Check(answered, $"no confirmation for {action}");
            }
            var receipt = await task.WaitAsync(TimeSpan.FromSeconds(15));
            Check(receipt.Action == action && receipt.Status == status,
                $"expected {action}/{status}, got {receipt.Action}/{receipt.Status}");
        }

        async Task<SavedEvidenceWindow> Open()
        {
            await Step("hub.open_review()", "hub-open-review");
            var w = hub.LeseReview!;
            Check(w is { IsVisible: true } && w.TryGetPlatformHandle() is { } surface && surface.Handle != IntPtr.Zero
                && Read().Sources is { Live: true, A.Daemons.Total: 2, B.Daemons.Total: 2,
                    A.Instances.Total: 2, B.Instances.Total: 2 }, "native window or filtered selectors");
            return w;
        }
        async Task CloseReview(SavedEvidenceWindow w)
        {
            w.Close();
            await Dispatcher.Yield(DispatcherPriority.Background);
            hub.FreezeLeseSamples();
            Check(!w.IsVisible && hub.LeseReview == null && (await Send("")) is { Window: "hub", Status: "observed" },
                "window did not retire");
        }

        var window = await Open();
        var initial = Read().Sources!;
        var first = initial.A!.Daemons.Handles[1];
        await Step($"review.select_daemon(side: \"B\", value: \"{first}\")", "review-select-daemon", "stale");
        await Step($"review.select_daemon(side: \"A\", value: \"{first}\")", "review-select-daemon", "stale");
        first = Read().Sources!.A!.Daemons.Handles[1];
        await Step($"review.select_daemon(side: \"A\", value: \"{first}\")", "review-select-daemon");
        var instance = Read().Sources!.B!.Instances.Handles[1];
        await Step($"review.select_instance(side: \"B\", value: \"{instance}\")", "review-select-instance");
        Check(Read() is { DisabledReason: "connected", Sources: { A.Daemons.SelectedIndex: 1,
            B.Instances.SelectedIndex: 1, A.Instances.SelectedIndex: 0 } }
            && window.left.Daemons.SelectedIndex == 1 && window.right.Choices.SelectedIndex == 1, "selection readback");
        var connected = window.SnapshotReview(new(null, null, []));
        var store = window.reviewStore!;
        await Step("review.compare()", "review-compare", "disabled");
        await Step("review.live(value: \"off\")", "review-live");
        Check(Read() is { Checkpoint: "empty", Sources: { Live: false, A: null, B: null } }, "offline boundary");
        await Step("review.live(value: \"on\")", "review-live");
        await Step($"review.select_instance(side: \"B\", value: \"{instance}\")", "review-select-instance", "stale");
        await Step("review.live(value: \"off\")", "review-live");
        window.LeseTestPicker = key => Task.FromResult<string?>(Path.GetFullPath(Path.Combine(examples, key switch
        {
            "A" => "dns-saved-a.json",
            "B" => "dns-saved-b.json",
            _ => throw new InvalidDataException("Unexpected file selection"),
        })));
        await Step("review.pick_file(side: \"A\")", "review-pick-file");
        await Step("review.pick_file(side: \"B\")", "review-pick-file");
        Check((await Send("review.request_save()", true)) is { Status: "invalid_argument", Action: "" }
            && (await Send("", true)) is { Status: "invalid", Action: "" }, "invalid start_only");
        await Step("review.cancel()", "review-cancel", "disabled");
        await Step("review.cancel_run()", "review-cancel-run", "disabled");

        // Hold the actual local helper reply *after* it has completed. The
        // cancelled worker is still alive, and a second request must not slip in.
        async Task Hold(bool run, bool manual = false, bool covered = false)
        {
            var held = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            var harness = window.visitTimeline;
            async Task<T> Delay<T>(Task<T> original)
            {
                var answer = await original;
                held.TrySetResult();
                await release.Task;
                return answer;
            }
            if (run) window.visitTimeline = (request, _) => Delay(harness(request, CancellationToken.None));
            else window.LeseTestReader = (args, _) => Delay(SavedEvidenceClient.CompareAsync(args, CancellationToken.None));
            var requestId = result.NextRequestId;
            var action = run ? "review-run" : "review-compare";
            var button = run ? window.review : window.compare;
            try
            {
                if (manual) button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                else
                {
                    var launched = await Send(run ? "review.run()" : "review.compare()", true);
                    Check(launched.Status == "pending" && launched.Action == action
                        && Read().Progress?.Visit == new DesktopLeseVisit(requestId, action, "pending"), "pending read");
                }
                await held.Task.WaitAsync(TimeSpan.FromSeconds(10));
                await Send("");
                Check(Read() is { Busy: true, Draining: false, Progress: { } progress }
                    && progress.CanCancel == (!manual && !run) && progress.CanCancelRun == (!manual && run),
                    "wrong cancel owner");
                var other = window.LeseReadback(new LeseOffer(window, new object()));
                Check(other.Progress is { CanCancel: false, CanCancelRun: false, Visit: null }, "visit crossed channels");
                if (covered)
                {
                    var extra = new Window { Width = 300, Height = 150 };
                    extra.Show(window);
                    Check(extra.TryGetPlatformHandle() is { } surface && surface.Handle != IntPtr.Zero,
                        "transient native cover");
                    extra.Close();
                }
                else if (manual)
                {
                    await Step("review.cancel()", "review-cancel", "disabled");
                    Check(window.pendingComparison is { IsCancellationRequested: false }, "manual read interrupted");
                    window.cancelComparison.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                    await Send("");
                }
                else if (run)
                {
                    await Step("review.cancel()", "review-cancel", "disabled");
                    await Step("review.cancel_run()", "review-cancel-run");
                }
                else
                {
                    await Step("review.cancel_run()", "review-cancel-run", "disabled");
                    await Step("review.cancel()", "review-cancel");
                }
                if (!covered)
                {
                    Check(Read() is { Busy: true, Draining: true, FullReceipt: false,
                        Progress: { CanCancel: false, CanCancelRun: false } }, "cancellation reported worker exit");
                    await Step("review.compare()", "review-compare", "disabled");
                }
            }
            finally
            {
                release.TrySetResult();
                window.LeseTestReader = null;
                window.visitTimeline = harness;
            }
            await Settled();
            Check(Read() is { Busy: false, Draining: false, FullReceipt: false } && (run || covered) == (Read().Current != null)
                && (manual ? Read().Progress!.Visit == null :
                Read().Progress!.Visit == new DesktopLeseVisit(requestId, action, "superseded")), "late result credited");
        }
        async Task Settled()
        {
            var until = Environment.TickCount64 + 5000;
            while ((window.LeseBusy || window.deferredRead?.Receipt.Status == "pending")
                && Environment.TickCount64 < until) await Task.Delay(10);
            await Send("");
        }

        await Hold(run: false, manual: true);
        await Hold(run: false);
        await Hold(run: false, covered: true);
        var started = await Send("review.compare()", true);
        await Settled();
        Check(started.Status == "pending" && Read().Current != null
            && Read().Progress?.Visit == new DesktopLeseVisit(started.RequestId, "review-compare", "applied"),
            "normal deferred comparison");
        await Hold(run: true);
        started = await Send("review.run()", true);
        await Settled();
        Check(started.Status == "pending" && Read().FullReceipt
            && Read().Progress?.Visit == new DesktopLeseVisit(started.RequestId, "review-run", "applied"),
            "normal deferred review");
        await Step("review.since(value: \"1797163200136\")", "review-since");
        Check(Read() is { HasPrevious: true, Progress.Visit: null }, "changed input retained the old visit");
        await Step("review.clear_previous()", "review-clear-previous", "disabled");
        await Step("review.previous()", "review-previous");
        Check(Read() is { Previous: not null, Progress.CanClearPrevious: true }, "previous not displayed");
        await Step("review.clear_previous()", "review-clear-previous");
        Check(Read() is { HasPrevious: false, Previous: null, Progress.CanClearPrevious: false }, "previous retained");
        await Step("review.compare()", "review-compare");
        await window.VerifyLesePlannerAsync(source => Send(source));

        await Step("review.request_save()", "review-save", "disabled");
        await Step("review.restart()", "review-restart");
        Check(Read() is { Checkpoint: "empty", Progress: { RestartOpen: true, CanSave: true } }, "save unavailable");
        await Step("review.request_save()", "review-save", "cancelled");
        await Step("review.request_save()", "review-save", "superseded", () =>
        {
            window.restart.IsExpanded = false;
            window.restart.IsExpanded = true;
        });
        Check(Read().Checkpoint == "empty" && !window.attached, "declined or stale save");
        await Step("review.request_save()", "review-save");
        Check(Read() is { Checkpoint: "saved", DisabledReason: "remembered", Progress.CanForget: true },
            "save was not committed");
        await Step("review.since(value: \"42\")", "review-since", "disabled");
        await CloseReview(window);

        window = await Open();
        await Step("review.live(value: \"off\")", "review-live");
        Check(Read() is { Checkpoint: "available", Progress.CanRestore: true, Current: null }, "restore not offered");
        await Step("review.request_restore()", "review-restore", "cancelled");
        Check(!Read().FileA && !Read().FileB, "declined restore replaced inputs");
        await Step("review.request_restore()", "review-restore");
        Check(Read() is { Checkpoint: "restored", DisabledReason: "remembered", FileA: true, FileB: true,
            SinceMs: 1797163200136, FullReceipt: false, Current: null, Work: null, Progress.CanForget: true },
            "restoration was confused with verification");
        await Step("review.request_forget()", "review-forget", "cancelled");
        Check(Read() is { Checkpoint: "restored", FileA: true, FileB: true }, "declined removal");
        await Step("review.request_forget()", "review-forget");
        Check(Read() is { Checkpoint: "forgotten", DisabledReason: null, Progress.CanForget: false },
            "checkpoint was not forgotten");
        await CloseReview(window);
        window = await Open();
        await Step("review.live(value: \"off\")", "review-live");
        Check(Read() is { Checkpoint: "empty", FileA: false, FileB: false, Progress.CanRestore: false },
            "forgotten checkpoint returned");
        await CloseReview(window);

        // Restore selections only. The old source might not belong to the
        // current Hub. Never substitute its first choice, or trigger a read.
        var missing = connected with { B = connected.B with { Instance = ReviewSelection.LiveKey("absent", "b", 1) } };
        await Task.Run(() => store.Save(store.Inspect(), missing));
        window = await Open();
        await Step("review.live(value: \"off\")", "review-live");
        await Step("review.since(value: \"42\")", "review-since");
        await Step("review.request_restore()", "review-restore", "failed");
        Check(Read() is { Checkpoint: "requires_session", ValidSince: true, SinceMs: 42,
            Progress: { CanRestore: false, CanForget: true } } && window.SavedMode && !window.attached
            && window.left.Daemons.SelectedIndex == 0, "missing source partly replaced the form");
        await Step("review.request_forget()", "review-forget");
        await CloseReview(window);

        await Task.Run(() => store.Save(store.Inspect(), connected));
        window = await Open();
        await Step("review.live(value: \"off\")", "review-live");
        await Step("review.request_restore()", "review-restore");
        Check(Read() is { DisabledReason: "connected", Checkpoint: null, Current: null,
            Progress: null, Planner: null, Sources: null, FullReceipt: false }
            && window.attached && window.left.Daemons.SelectedIndex == 1 && window.right.Choices.SelectedIndex == 1,
            "restored source selections did not become an opaque connected form");
        await Step("review.compare()", "review-compare", "disabled");
        await CloseReview(window);
        foreach (var action in new[] { "hub-open-review", "review-compare", "review-since",
            "review-previous", "review-pick-file" }) positive.Remove(action);
        // At this point setup was deliberately cancelled in its own dialog.
        Check(positive.Count == 18 && !positive.Contains("review-set-key"), "positive route count");
        Console.WriteLine($"desktop lese review valid: applied={positive.Count} key_dialog=cancelled " +
            $"requests={total} native_windows=5 source_reads=0 late_replies=discarded transient_cover=true " +
            "checkpoint=forgotten source_restore=matched+missing");
        return positive;
    }
}
