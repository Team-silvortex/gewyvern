using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Threading;

internal sealed record DesktopLeseRequest(
    int SchemaVersion, string RequestId,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Source = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] bool? Observe = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] bool? StartOnly = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Profile = null);
internal sealed record DesktopLesePlan(int SchemaVersion, string RequestId, string Status, string Action,
    string Value, string? Side = null);
internal sealed record DesktopLeseRule(
    bool Bound, bool Busy, bool Example, int SourceBytes, string? Result, int? Observations);
internal sealed record DesktopLeseReceipt(
    int SchemaVersion, string RequestId, string Status, string Action, string NextRequestId,
    string Window, bool Advanced, int FilterLength, bool FilterFocused, int VisibleRows,
    int? Step, string Preference, string? Selected, string? PackSource, string[] PackSources,
    bool? Installed, bool? Busy, DesktopLeseCard[] Cards, DesktopLeseDestination? Destination, DesktopLeseRule? Rule,
    DesktopLeseReview? Review,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] DesktopProductView? Product = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] ProductResult? ProductResult = null);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    AllowDuplicateProperties = false,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(DesktopLeseRequest))]
[JsonSerializable(typeof(DesktopLesePlan))]
[JsonSerializable(typeof(DesktopLeseReceipt))]
internal partial class DesktopLeseJson : JsonSerializerContext;

// One local, explicitly opened channel. No listener or global input injection.
// The caller must read the previous result before it can issue another step.
internal sealed class DesktopLeseSession(IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub) : IDisposable
{
    private const int MaxFrame = 8192;
    private readonly IDisposable windows = hub.ObserveLeseWindows();
    private string next = "";
    private DesktopLeseRoutes? offered;
    private readonly object channel = new();
    private SavedEvidenceWindow.LeseOffer? reviewOffer;
    private HubWindow.LeseCards? cards;
    private HubWindow.LeseArrival? arrival;
    private IDesktopProductOffer? productOffer;
    private bool active;

    public void Dispose() => windows.Dispose();

    internal DesktopLeseReceipt Start() => Reply("", "ready", "");

    private DesktopLeseReceipt Reply(string requestId, string status, string action,
        bool product = false, ProductResult? result = null)
    {
        var view = DesktopLeseRoutes.Read(desktop, hub);
        offered = view;
        next = Guid.NewGuid().ToString("N");
        // A modeless child can leave focus in its owner. Only expose control
        // state for the unambiguous route that could accept the next command.
        var window = view.WindowKind;
        reviewOffer = window == "review" && view.Review != null ? new(view.Review, channel) : null;
        var form = window == "language" ? view.Language?.Form : null;
        cards = window == "hub" ? new HubWindow.LeseCards(hub) : null;
        var destination = arrival?.Read(desktop);
        if (destination == null) arrival = null;
        destination ??= hub.LeseWizardDestination(desktop);
        productOffer = product ? destination switch
        {
            { Kind: "daemon", State: "open" } => arrival?.ProductOwner?.OfferProduct(desktop, hub),
            null when window == "hub" => hub.OfferProductForms(desktop, view),
            _ => null,
        } : null;
        var editor = window == "rule" ? view.Rule : null;
        var rule = editor == null ? null : new DesktopLeseRule(
            editor.Observation != null, editor.LeseBusy, editor.LeseExample, editor.LeseSourceBytes,
            editor.LastResult?.Status, editor.LastResult?.Observations);
        return new(1, requestId, status, action, next, window, hub.LeseAdvanced, hub.LeseFilterLength,
            window == "hub" && hub.LeseFilterFocused, hub.LeseVisibleRows,
            window == "tutorial" ? view.Tutorial?.Lesson.LeseStep : null, hub.LesePreference,
            form?.LesePreference, form?.LeseSource, form?.LeseSources ?? [], form?.LeseInstalled, form?.LeseBusy,
            cards?.Visible ?? [], destination, rule, window == "review" ? view.Review?.LeseReadback(reviewOffer) : null,
            productOffer?.View, result);
    }

    internal async Task<DesktopLeseReceipt> StepAsync(ReadOnlyMemory<byte> frame, CancellationToken lifetime)
    {
        Dispatcher.UIThread.VerifyAccess();
        if (active || offered == null) throw new InvalidOperationException("Desktop Lese channel is not ready");
        var expected = offered;
        var id = next;
        offered = null;
        active = true;
        var accepted = false;
        var action = "";
        var dispatched = false;
        try
        {
            if (frame.Length is 0 or > MaxFrame) return Reply("", "invalid", "");
            var request = JsonSerializer.Deserialize(frame.Span, DesktopLeseJson.Default.DesktopLeseRequest);
            if (request is not { SchemaVersion: 1, RequestId.Length: 32 }
                || !request.RequestId.All(char.IsAsciiHexDigitLower))
                return Reply("", "invalid", "");
            var product = request.Profile == "product";
            if (request.Profile != null && !product || product && request.StartOnly != null)
                return Reply(request.RequestId, "invalid", "");
            // An observation renews the view, never a previous instruction.
            if (request.Observe is { } observe)
            {
                if (!observe || request.Source != null || request.StartOnly != null)
                    return Reply(request.RequestId, "invalid", "");
                return Reply(request.RequestId, request.RequestId == id ? "observed" : "stale", "",
                    product && request.RequestId == id);
            }
            if (request.StartOnly == false || string.IsNullOrWhiteSpace(request.Source)
                || Encoding.UTF8.GetByteCount(request.Source) > 1024)
                return Reply(request.RequestId, "invalid", "");
            if (request.RequestId != id || expected != DesktopLeseRoutes.Read(desktop, hub))
                return Reply(request.RequestId, "stale", "");
            var productTarget = productOffer;
            if (product ? productTarget == null : expected.Blocked) return Reply(id, "disabled", "");
            lifetime.ThrowIfCancellationRequested();
            accepted = true;
            // start_only changes how the local desktop waits. It is not part
            // of the VM proposal and cannot relax the one-call grammar.
            var planFrame = request.StartOnly == true || product
                ? JsonSerializer.SerializeToUtf8Bytes(request with { StartOnly = null, Profile = null },
                    DesktopLeseJson.Default.DesktopLeseRequest)
                : frame.ToArray();
            var helper = product ? LocalOrchestraServiceSupervisor.ResolveDaemonExecutable()
                : LocalOrchestraServiceSupervisor.ResolveLeseExecutable();
            var reply = await LocalReader.RunAsync(helper, product ? "product-plan-v1" : "desktop-plan-v1",
                planFrame, 2048, 5, lifetime, requireSilent: true);
            var plan = JsonSerializer.Deserialize(reply.Span, DesktopLeseJson.Default.DesktopLesePlan);
            if (plan is not { SchemaVersion: 1 } || plan.RequestId != id || product && plan.Side != null
                || (plan.Action is "review-alias" or "review-revision" or "review-select-daemon" or "review-select-instance"
                    ? plan.Side is not ("A" or "B") : plan.Side != null))
                return Reply(id, "invalid_response", "");
            if (plan.Status != "planned")
            {
                var reason = plan.Status is "compile_error" or "denied" or "invalid_argument" or "execution_error"
                    && plan.Action == "" && plan.Value == "" ? plan.Status : "invalid_response";
                return Reply(id, reason, "", product);
            }
            lifetime.ThrowIfCancellationRequested();
            action = plan.Action;
            if (request.StartOnly == true && action is not ("review-compare" or "review-run"))
                return Reply(id, "invalid_argument", "");
            dispatched = true;
            if (product)
            {
                var outcome = await productTarget!.DispatchAsync(plan, lifetime);
                return Reply(id, outcome.Status, action, true, outcome);
            }
            var dispatch = expected.DispatchAsync(desktop, cards, action, plan.Value, plan.Side, reviewOffer);
            if (request.StartOnly == true && !dispatch.IsCompleted && expected.Review is { } review
                && review.TrackLeseRead(channel, id, action, dispatch,
                    () => !expected.LostResultWindow(DesktopLeseRoutes.Read(desktop, hub), action)))
                return Reply(id, "pending", action);
            var status = await dispatch;
            var opened = cards?.Arrival;
            if (opened != null) arrival = opened;
            var committed = DesktopLeseRoutes.Read(desktop, hub);
            await Dispatcher.UIThread.InvokeAsync(() => { }, DispatcherPriority.Background);
            if (status == "pending")
                status = opened?.Read(desktop)?.State switch
                {
                    "open" => "applied",
                    "pending" => "pending",
                    _ => "superseded",
                };
            // Both success and failure belong to the original view. A hidden
            // result may still be observed later, but must never be replayed.
            else if ((status is "applied" or "failed")
                && (committed != DesktopLeseRoutes.Read(desktop, hub)
                || expected.LostResultWindow(committed, action)
                || opened != null && opened.Read(desktop) == null
                || (action is "hub-filter-focus" or "hub-filter-clear" && !hub.LeseFilterFocused)))
                status = "superseded";
            return Reply(id, status, action);
        }
        catch (JsonException)
        {
            if (!accepted) return Reply("", "invalid", "");
            return Reply(id, dispatched ? "unknown" : "invalid_response", action);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is OperationCanceledException or System.ComponentModel.Win32Exception)
        {
            return Reply(id, dispatched ? "unknown" : "unavailable", action);
        }
        finally { active = false; }
    }

    internal async Task RunAsync(Stream input, Stream output, CancellationToken lifetime)
    {
        await WriteAsync(Start(), lifetime);
        var buffer = new byte[MaxFrame + 1];
        var used = 0;
        while (!lifetime.IsCancellationRequested)
        {
            // A console read can block synchronously on macOS. Keep it off the UI thread.
            var count = await Task.Run(async () =>
                await input.ReadAsync(buffer.AsMemory(used), lifetime), lifetime).WaitAsync(lifetime);
            if (count == 0) return;
            used += count;
            var end = Array.IndexOf(buffer, (byte)'\n', 0, used);
            if (end < 0 && used < buffer.Length) continue;
            if (end < 0 || end + 1 != used)
            {
                // Reject an oversized or pipelined frame before any dispatch.
                await WriteAsync(Reply("", "invalid", ""), lifetime);
                return;
            }
            var response = await StepAsync(buffer.AsMemory(0, end), lifetime);
            // The Hub's Closed event cancels the reader, not its final receipt.
            // Never wait indefinitely for a vanished parent process on exit.
            if (response is { Action: "hub-close", Status: "applied" })
            {
                using var finish = new CancellationTokenSource(TimeSpan.FromSeconds(2));
                try { await Task.Run(() => WriteAsync(response, finish.Token), finish.Token).WaitAsync(finish.Token); }
                catch (OperationCanceledException) when (finish.IsCancellationRequested) { }
                return;
            }
            await WriteAsync(response, lifetime);
            if (response.Status == "unknown") return;
            used = 0;
        }

        async Task WriteAsync(DesktopLeseReceipt receipt, CancellationToken token)
        {
            var bytes = JsonSerializer.SerializeToUtf8Bytes(receipt, DesktopLeseJson.Default.DesktopLeseReceipt);
            await output.WriteAsync(bytes, token);
            await output.WriteAsync("\n"u8.ToArray(), token);
            await output.FlushAsync(token);
        }
    }

    internal static void Attach(IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub)
    {
        var lifetime = new CancellationTokenSource();
        hub.Closed += (_, _) => lifetime.Cancel();
        hub.Opened += async (_, _) =>
        {
            try
            {
                using var session = new DesktopLeseSession(desktop, hub);
                await session.RunAsync(Console.OpenStandardInput(), Console.OpenStandardOutput(), lifetime.Token);
            }
            catch (OperationCanceledException) when (lifetime.IsCancellationRequested) { }
            catch (IOException)
            {
                // A lost receipt is not permission to repeat the last action.
                Console.Error.WriteLine("Desktop Lese channel closed. Check the visible result before repeating.");
            }
        };
    }
}
