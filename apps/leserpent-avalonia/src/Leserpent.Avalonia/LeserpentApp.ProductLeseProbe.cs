using System.Text.Json;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Threading;

internal sealed partial class LeserpentApp
{
    private static async Task<DesktopLeseReceipt> ExerciseProductLeseAsync(
        IClassicDesktopStyleApplicationLifetime desktop, DesktopLeseSession session,
        RemoteMainWindow main, DesktopLeseReceipt initial, bool unrelatedReply = false)
    {
        static void Check(bool ok, string detail)
        {
            if (!ok) throw new InvalidDataException($"Product Lese verification failed: {detail}");
        }
        static void Native(Window window)
        {
            var surface = window.TryGetPlatformHandle();
            Check(window.IsVisible && surface is { Handle: var handle } && handle != IntPtr.Zero, "native window");
            Console.WriteLine($"desktop product window={window.GetType().Name} platform={surface?.HandleDescriptor}");
        }
        Check(desktop.Args is ["--verify-desktop-lese", "--review", _] && initial.Product == null, "sample only");
        Native(main);
        var result = initial;
        var total = 0;
        var applied = new HashSet<string>(StringComparer.Ordinal);
        var answers = 0;
        var refusals = 0;
        string Row() => result.Product!.Rows.Single();
        async Task AwaitAsync(Func<bool> ready, string what)
        {
            for (var i = 0; i < 500 && !ready(); i++) await Task.Delay(20);
            Check(ready(), what);
        }

        async Task Step(string? call, string action, string status = "applied", string? outcome = null,
            string? old = null, bool? startOnly = null, string? profile = "product")
        {
            var before = result.NextRequestId;
            var request = new DesktopLeseRequest(1, old ?? before, call == null ? null : "fn main() = " + call,
                Observe: call == null ? true : null, StartOnly: startOnly, Profile: profile);
            var frame = JsonSerializer.SerializeToUtf8Bytes(request, DesktopLeseJson.Default.DesktopLeseRequest);
            result = await session.StepAsync(frame, CancellationToken.None);
            var read = result.ProductResult;
            var group = unrelatedReply ? "guard" : "product";
            Console.WriteLine($"desktop {group} step={++total} action={result.Action} status={result.Status} " +
                $"outcome={read?.Outcome} count={read?.Count} more={read?.More} actions={result.Product?.Actions.Length}");
            Check(result.NextRequestId != before && result.RequestId == (old ?? before)
                && result.Status == status && result.Action == action && read?.Outcome == outcome
                && (action == "" ? read == null : read?.Status == status), $"step {total} expected {action}/{status}/{outcome}");
            Check(result.Window == "blocked" && result.Destination == initial.Destination && result.Cards.Length == 0,
                "desktop controls remain closed");
            var json = JsonSerializer.Serialize(result, DesktopLeseJson.Default.DesktopLeseReceipt);
            Check(!json.Contains("example") && !json.Contains("runtime-green") && !json.Contains("runtime-blue")
                && !json.Contains("session-sample") && !json.Contains("verification-principal")
                && !json.Contains("gui-unregister-") && !json.Contains("runtime_triage")
                && !json.Contains("orun-") && !json.Contains("recorded") && !json.Contains("fn main")
                && !json.Contains("sample-"), "only bounded readback");
            if (status == "applied") applied.Add(action);
        }
        async Task Observe()
        {
            await Step(null, "", "observed");
            Check(result.Product is { Sample: true, Rows.Length: 1, Truncated: false }, "current sample row");
        }

        async Task Instance(bool remove, int index, string status, bool edit = false)
        {
            var action = remove ? "runtime-unregister" : "rust-web-console";
            var name = remove ? "runtime.request_unregister" : "orchestra.request_session";
            var row = result.Product!.Rows[index];
            Check(result.Product.Actions.Contains(action), "instance offer");
            var outcome = status == "applied" ? remove ? "unregistered" : "session_created" : null;
            var visit = Step($"{name}(row: \"{row}\")", action, status, outcome);
            DesktopLeseConsent? Prompt() => desktop.Windows.OfType<DesktopLeseConsent>()
                .SingleOrDefault(w => w.Owner == main && w.IsVisible);
            await AwaitAsync(() => Prompt() != null || visit.IsCompleted, "instance review");
            if (visit.IsCompleted) await visit;
            Native(Prompt() ?? throw new InvalidDataException("missing instance review"));
            Check(main.SamplePanelShows(remove || unrelatedReply ? "runtime-blue" : "runtime-green",
                "instance.pending"), "pending panel is distinct from submitted");
            Check(desktop.Windows.Count(w => w.IsVisible) == 3, "inline instance card, no detached workspace");
            if (edit) main.EditAndRestoreProductFilter();
            if (remove)
            {
                Check(!DesktopLeseConsent.RespondForProbe(main, action, true), "no implicit confirmation");
                Check(!DesktopLeseConsent.RespondForProbe(main, action, true, "runtime-green"),
                    "another runtime cannot be confirmed");
            }
            Check(DesktopLeseConsent.RespondForProbe(main, action, status != "cancelled",
                remove ? "runtime-blue" : null), "instance decision");
            await visit.WaitAsync(TimeSpan.FromSeconds(8));
        }

        async Task ReadRemoval()
        {
            var command = main.SampleDisplayedCommand;
            await Step($"runtime.unregistration_receipt(command_id: \"{command}\")",
                "runtime-unregistration-receipt", outcome: "present");
            Check(main.SampleReceiptDisplayed("present"), "same removal receipt and displayed command");
        }

        if (unrelatedReply)
        {
            main.SetInstancePair(true);
            main.SampleDeferRemoval = true;
            await Step(null, "", "observed");
            Check(result.Product is { PanelEnabled: [true, true] }, "both panels available");
            await Instance(true, 1, "applied");
            Check(result.Product is { PanelEnabled: [true, false] }
                && main.SamplePanelShows("runtime-blue", "instance.removed"), "only the removed panel is disabled");
            await ReadRemoval();
            await Step($"runtime.request_unregister(row: \"{result.Product!.Rows[1]}\")",
                "runtime-unregister", "disabled");
            Check(main.SampleInstanceCalls == 1, "no repeated removal while awaiting the projection");
            main.ProjectSampleRemoval();
            await Observe();
            Check(result.Product is { PanelEnabled: [true] }, "only the active sibling remains");
            main.SetInstancePair(false);
            await Observe();
            main.SampleReplyUnrelated = true;
            await Instance(false, 0, "unknown");
            await Observe();
            Check(!result.Product!.Actions.Contains("runtime-unregister")
                && !result.Product.Actions.Contains("rust-web-console"), "unknown receipt disables both writes");
            await Step($"orchestra.request_session(row: \"{Row()}\")", "rust-web-console", "disabled");
            Check(main.SampleInstanceCalls == 2 && main.SamplePanelShows("runtime-blue", "instance.unknown")
                && result.Product is { PanelEnabled: [false] },
                "unrelated reply not accepted or repeated");
            Console.WriteLine("desktop instance guard valid: wrong_target=unknown receipt_first=true " +
                "sibling_enabled=true lookup_same_command=true replay=0 network=false");
            return result;
        }

        await Step("authority.health()", "", "disabled"); // explicit observation is mandatory
        await Observe();
        await Step("authority.health()", "", "invalid", startOnly: true);
        await Observe();
        await Step("authority.health()", "", "disabled", profile: null);
        await Observe();
        await Step("hub.close()", "", "denied");
        await Step("orchestra.request_run()", "orchestra-run", "disabled");
        var obsolete = Row();
        var previous = result.NextRequestId;
        await Observe();
        Check(Row() != obsolete, "rotated reference");
        await Step($"orchestra.history(row: \"{obsolete}\")", "orchestra-history", "stale");
        await Step("authority.health()", "", "stale", old: previous);
        await Observe();
        main.EditAndRestoreProductFilter();
        await Step("authority.health()", "health", "stale");
        Check(main.ProductHealthChecks == 0, "no load on stale/invalid requests");
        await Task.Delay(350);
        await Observe();
        await Step("authority.health()", "health", outcome: "ready");
        Check(main.ProductHealthDisplayed && result.ProductResult is { AuthorityOwned: true, Saturated: null },
            "no invented queue values");
        main.ObserveProductHeartbeat();
        main.FailSampleHealth();
        await Step("authority.health()", "health", "failed");
        Check(!main.ProductHealthDisplayed, "previous health is not a new result");
        var held = main.HoldSampleHealth();
        var late = Step("authority.health()", "health", "superseded");
        try
        {
            await AwaitAsync(() => main.ProductHealthChecks == 3, "held read");
            main.EditAndRestoreProductFilter();
        }
        finally { held.TrySetResult(); }
        await late;
        await Task.Delay(350);
        await Observe();
        await Step("authority.health()", "health", outcome: "ready");

        await Step("runtime.unregistration_receipt(command_id: \"recorded\")",
            "runtime-unregistration-receipt", outcome: "present");
        Check(main.SampleReceiptDisplayed("present"), "retained receipt displayed");
        await Step("runtime.unregistration_receipt(command_id: \"missing\")",
            "runtime-unregistration-receipt", outcome: "missing");
        Check(main.SampleReceiptDisplayed("missing"), "absent in retained history is not failure");
        await Step("runtime.unregistration_receipt(command_id: \"unavailable\")",
            "runtime-unregistration-receipt", "failed");
        Check(main.SampleReceiptDisplayed("failed"), "a failed lookup cannot leave an old success");

        async Task Registration(bool update, bool? submit, bool edit = false)
        {
            var action = update ? "runtime-registration-update" : "runtime-register";
            var call = update ? $"runtime.request_registration_update(row: \"{Row()}\")"
                : "runtime.request_register()";
            Check(result.Product!.Actions.Contains(action), $"offered {action}");
            var visit = Step(call, action, edit ? "superseded" : submit == true ? "applied" : "cancelled",
                submit == true && !edit ? (update ? "updated" : "registered") : null);
            DesktopLeseConsent? Prompt() => desktop.Windows.OfType<DesktopLeseConsent>()
                .SingleOrDefault(w => w.Owner == main && w.IsVisible);
            await AwaitAsync(() => Prompt() != null || visit.IsCompleted, "registration consent");
            if (visit.IsCompleted) await visit;
            Native(Prompt() ?? throw new InvalidDataException("missing registration consent"));
            if (edit) main.EditAndRestoreProductFilter();
            Check(DesktopLeseConsent.RespondForProbe(main, action, submit != null), "registration prompt");
            if (submit is { } apply && !edit)
            {
                RuntimeRegistrationWindow? Form() => desktop.Windows.OfType<RuntimeRegistrationWindow>()
                    .SingleOrDefault(w => w.Owner == main && w.IsVisible);
                await AwaitAsync(() => Form() != null || visit.IsCompleted, "registration form");
                if (visit.IsCompleted) await visit;
                var form = Form() ?? throw new InvalidDataException("missing registration form");
                Native(form);
                main.ObserveProductHeartbeat();
                await form.VerifyProductInputAsync(apply);
            }
            await visit.WaitAsync(TimeSpan.FromSeconds(8));
            Check(!desktop.Windows.OfType<RuntimeRegistrationWindow>().Any(), "form closed");
            if (submit == true && !edit)
                Check(main.SampleRegistrationDisplayed(update), "registration notice matches the selected mode");
        }
        await Registration(false, null);
        await Registration(false, false);
        await Registration(false, true);
        await Registration(true, null);
        await Registration(true, true, edit: true);
        await Task.Delay(350);
        await Observe();
        await Registration(true, false);
        await Registration(true, true);
        var oldRow = Row();
        main.SetInstancePair(true);
        await Step($"orchestra.request_session(row: \"{oldRow}\")", "rust-web-console", "stale");
        await main.VerifyInstanceLayoutsAsync();
        await Step(null, "", "observed");
        Check(result.Product is { Rows.Length: 2 }, "two runtimes with identical names");
        var beforeManual = result.Product!.Rows[1];
        await main.OpenSampleSessionPromptAsync("runtime-green");
        await AwaitAsync(() => desktop.Windows.OfType<DesktopLeseConsent>()
            .Any(w => w.Owner == main && w.IsVisible), "manual review");
        Check(DesktopLeseConsent.RespondForProbe(main, "rust-web-console", false), "manual cancellation");
        await AwaitAsync(() => main.SamplePanelShows("runtime-green", "instance.cancelled"), "cancelled panel");
        Check(!main.SamplePanelShows("runtime-blue", "instance.cancelled"), "sibling inherited cancellation");
        await Step($"runtime.request_unregister(row: \"{beforeManual}\")", "", "stale");
        await Step(null, "", "observed");
        await Step($"runtime.request_unregister(row: \"{oldRow}\")", "runtime-unregister", "stale");
        await Step("runtime.request_unregister(confirmed: true)", "", "invalid_argument");
        main.SamplePlanChanged = true;
        await Step($"orchestra.request_session(row: \"{result.Product!.Rows[0]}\")", "rust-web-console", "disabled");
        main.SamplePlanChanged = false;
        await Instance(false, 0, "cancelled");
        await Instance(true, 1, "cancelled");
        await Instance(true, 1, "superseded", edit: true);
        Check(main.SampleInstanceCalls == 0, "wrong ID, rejection, plan drift and edit do not submit");
        await Task.Delay(350);
        await Step(null, "", "observed");
        await Instance(false, 0, "applied");
        Check(main.SampleSessionOwner == "runtime-green" && main.SampleInstanceCalls == 1
            && main.SamplePanelShows("runtime-green", "instance.created"), "session in first card");
        await Instance(true, 1, "applied");
        Check(main.SampleRemovalOwner == "runtime-blue" && main.SampleInstanceCalls == 2
            && main.SampleRemovalDisplayed && result.Product is { Rows.Length: 1 },
            "removal matched despite snapshot arriving before receipt");
        await ReadRemoval();
        main.SetInstancePair(false);
        await Observe();
        Console.WriteLine("desktop instance valid: embedded=2 same_name=true typed_id=true " +
            "manual_cancel=stale plan_drift=disabled stale=superseded removal_first=true writes=2 network=false");
        await Step($"leselang.export_refresh(row: \"{Row()}\")", "leselang-export", outcome: "preview");
        Native(desktop.Windows.Single(w => w.Owner == main && w.IsVisible));
        Check(main.HasProductRefreshPreview("runtime-green") && result.Product == null
            && result.ProductResult is { Count: > 0 }, "visible read-only export");
        await Step(null, "", "observed");
        Check(result.Product == null, "no offers through the preview");
        main.CloseProductRefreshPreview();
        await Observe();
        await Step($"orchestra.history(row: \"{Row()}\")", "orchestra-history", outcome: "history");
        var work = desktop.Windows.OfType<RemoteOrchestraWorkspaceWindow>().Single();
        Native(work);
        Check(work.Owner == main && result.ProductResult is { Count: 1, More: false }
            && work.LeseProductRuntime == "runtime-green", "history matches row");
        await Step($"orchestra.plan_catalog(row: \"{Row()}\")", "orchestra-plan-catalog", outcome: "catalog");
        Check(result.ProductResult is { Count: 1 }, "one plan");
        async Task Confirm(string verb, string status, string? outcome = null, bool edit = false)
        {
            var id = "orchestra-" + verb;
            Check(result.Product!.Actions.Contains(id), $"offered {id}");
            var accept = status != "cancelled";
            var visit = Step($"orchestra.request_{verb}()", id, status, outcome);
            DesktopLeseConsent? Prompt() => desktop.Windows.OfType<DesktopLeseConsent>()
                .SingleOrDefault(w => w.Owner == work && w.IsVisible);
            await AwaitAsync(() => Prompt() != null || visit.IsCompleted, "consent pending");
            if (visit.IsCompleted) await visit;
            var modal = Prompt() ?? throw new InvalidDataException("missing product consent");
            Native(modal);
            if (edit) work.ProbeLeseProductEditAndRestore();
            Check(DesktopLeseConsent.RespondForProbe(work, id, accept), "real prompt answered");
            if (accept) answers++; else refusals++;
            await visit;
        }
        await Step("orchestra.request_run(confirmed: true)", "", "invalid_argument");
        await Confirm("run", "cancelled");
        await Confirm("run", "superseded", edit: true);
        Check(work.LeseProductSampleWrites == 0, "consent is specific to the unchanged choice");
        await Confirm("run", "applied", "queued");
        Check(work.LeseProductSampleOutcome == "queued", "run queued, not executed");
        await Confirm("cancel", "cancelled");
        await Confirm("cancel", "applied", "cancelled");
        Check(work.LeseProductSampleOutcome == "cancelled", "cancelled run");
        await Confirm("retry", "cancelled");
        await Confirm("retry", "applied", "queued");
        Check(work.LeseProductSampleOutcome == "queued", "retry queued");
        await Confirm("cancel", "applied", "cancelled");
        await Confirm("delete", "cancelled");
        await Confirm("delete", "applied", "deleted");
        Check(result.ProductResult is { Count: 3 } && work.LeseProductSampleOutcome == null, "three removed");
        await Step($"orchestra.history(row: \"{Row()}\")", "orchestra-history", outcome: "history");
        Check(work.LeseProductSampleWrites == 5 && work.LeseProductSampleReads == 3
            && result.ProductResult is { Count: 0, More: false }, "fresh empty history");

        work.LoseNextLeseProductReply();
        await Confirm("run", "unknown");
        await Observe();
        await Step("orchestra.request_run()", "orchestra-run", "disabled");
        Check(work.LeseProductSampleWrites == 6, "no repeated dispatch");
        await Step($"orchestra.history(row: \"{Row()}\")", "orchestra-history", outcome: "history");
        Check(work.LeseProductSampleOutcome == "queued" && result.ProductResult is { Count: 1 }
            && !result.Product!.Actions.Contains("orchestra-cancel"), "reconcile without renewing command rights");
        work.Close();
        await Observe();
        Check(applied.Count == 13 && answers == 7 && refusals == 4, "session coverage");
        Console.WriteLine($"desktop product valid: calls={applied.Count} steps={total} orchestra_yes={answers} " +
            $"orchestra_no={refusals} unknown=1 replay=0 network=false ids={string.Join(",", applied.Order())}");
        return result;
    }
}
