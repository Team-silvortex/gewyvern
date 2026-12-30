using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record TimelineCardRequest(int SchemaVersion, string RequestId, string Value);
internal sealed record TimelineCard(int SchemaVersion, string RequestId, string Card, string[] Controls,
    string Field, string Grant, int Effects, int Observations, int SourceBytes, int Retries);
internal sealed record TimelineDraft(int SchemaVersion, string RequestId, string Value, string Proposal);
internal sealed record TimelineCheck(int SchemaVersion, string RequestId, string Status, string? Target, string? Source);
internal sealed record ModelProposal(string RequestId, string Source);
internal sealed record TimelineExecution(int SchemaVersion, string RequestId, string Value,
    string Proposal, string Target, string VisitId);
internal sealed record TimelineReceipt(int SchemaVersion, string VisitId, string Card, string Action,
    string Readback, int Effects, int Observations, int FuelRemaining, string Target, string RequestId, string Source);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower, AllowDuplicateProperties = false,
    RespectNullableAnnotations = true, RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(TimelineCardRequest))]
[JsonSerializable(typeof(TimelineWork))]
[JsonSerializable(typeof(TimelineCard))]
[JsonSerializable(typeof(TimelineDraft))]
[JsonSerializable(typeof(TimelineCheck))]
[JsonSerializable(typeof(ModelProposal))]
[JsonSerializable(typeof(TimelineExecution))]
[JsonSerializable(typeof(TimelineReceipt))]
internal partial class TimelinePlanJson : JsonSerializerContext;

// Private, single-window state. Only Card may be offered to the provider.
internal sealed record TimelinePlan(SavedTimeline View, TimelineCard Card, string Target, string Source);

internal static class TimelinePlanner
{
    private static TimelinePlanJson Json => TimelinePlanJson.Default;

    internal static IEnumerable<string> Controls(SavedTimeline view)
    {
        if (view.Reported != "unavailable") yield return "timeline.recorded";
        if (view.ClockBMinusAMs != null) yield return "timeline.clock";
        if (view.LeftGap != null) yield return "timeline.gap_a";
        if (view.RightGap != null) yield return "timeline.gap_b";
    }

    internal static void CheckCard(SavedTimeline view, TimelineCard card, string[] scope)
    {
        if (card is not { SchemaVersion: 1, Card: "timeline", Field: "value", Grant: "gui.read",
                Effects: 2, Observations: 1, SourceBytes: 768, Retries: 0, Controls.Length: > 0 }
            || !card.Controls.SequenceEqual(scope)
            || !Controls(view).Where(scope.Contains).SequenceEqual(scope))
            throw new InvalidDataException("Unexpected timeline capability");
    }

    internal static async Task<TimelineCard> DescribeAsync(
        SavedTimeline view, string[] scope, CancellationToken token)
    {
        if (scope.Length == 0) throw new InvalidDataException("No rows to check");
        var id = Guid.NewGuid().ToString("N");
        var request = new TimelineCardRequest(1, id, TimelineHarness.Value(view));
        var bytes = await TimelineHarness.InvokeAsync("harness-card-v1",
            JsonSerializer.SerializeToUtf8Bytes(request, Json.TimelineCardRequest), token);
        var card = JsonSerializer.Deserialize(bytes.Span, Json.TimelineCard);
        if (card == null || card.RequestId != id)
            throw new InvalidDataException("Unexpected timeline capability");
        // Check discovery against the entire view before the host narrows the grant.
        CheckCard(view, card, Controls(view).ToArray());
        var offer = card with { Controls = [.. scope] };
        CheckCard(view, offer, scope);
        return offer;
    }

    internal static async Task<TimelinePlan?> CheckAsync(
        SavedTimeline view, TimelineCard card, string[] scope, string proposal, CancellationToken token)
    {
        CheckCard(view, card, scope);
        if (Encoding.UTF8.GetByteCount(proposal) > 2048)
            throw new InvalidDataException("Invalid timeline proposal");
        var response = JsonSerializer.Deserialize(proposal, Json.ModelProposal);
        if (response == null || response.RequestId != card.RequestId)
            throw new InvalidDataException("Mismatched timeline proposal");
        var request = new TimelineDraft(1, card.RequestId, TimelineHarness.Value(view), proposal);
        var bytes = await TimelineHarness.InvokeAsync("harness-preflight-v1",
            JsonSerializer.SerializeToUtf8Bytes(request, Json.TimelineDraft), token);
        var check = JsonSerializer.Deserialize(bytes.Span, Json.TimelineCheck);
        if (check is not { SchemaVersion: 1 } || check.RequestId != card.RequestId)
            throw new InvalidDataException("Unconfirmed timeline preflight");
        if (check is { Status: "abstained", Source: null, Target: null } && response.Source.Length == 0) return null;
        if (check is not { Status: "ready", Source.Length: > 0, Target: not null }
            || !card.Controls.Contains(check.Target) || check.Source != response.Source)
            throw new InvalidDataException("Timeline proposal not admitted");
        return new(view, card, check.Target, check.Source);
    }

    internal static TimelineExecution Approve(TimelinePlan plan, SavedTimeline current, string[] scope)
    {
        CheckCard(current, plan.Card, scope);
        if (!ReferenceEquals(current, plan.View) || !scope.Contains(plan.Target))
            throw new InvalidDataException("Replaced timeline");
        var proposal = JsonSerializer.Serialize(new ModelProposal(plan.Card.RequestId, plan.Source), Json.ModelProposal);
        return new(1, plan.Card.RequestId, TimelineHarness.Value(current), proposal,
            plan.Target, Guid.NewGuid().ToString("N"));
    }

    internal static Task<ReadOnlyMemory<byte>> ExecuteAsync(TimelineExecution request, CancellationToken token) =>
        TimelineHarness.InvokeAsync("harness-execute-v1",
            JsonSerializer.SerializeToUtf8Bytes(request, Json.TimelineExecution), token);

    // The local Continue action admits a fixed read, never previously offered source.
    internal static async Task<TimelinePlan> LocalReadAsync(
        SavedTimeline view, string row, CancellationToken token)
    {
        string[] scope = [row];
        var card = await DescribeAsync(view, scope, token);
        var source = $"fn main() = bind(item: gui.find(name: \"{row}\"), body: gui.observe(target: item, field: \"value\"))";
        var proposal = JsonSerializer.Serialize(new ModelProposal(card.RequestId, source), Json.ModelProposal);
        return await CheckAsync(view, card, scope, proposal, token)
            ?? throw new InvalidDataException("Local timeline read not admitted");
    }

    internal static string RowValue(SavedTimeline current, string target) => target switch
    {
        "timeline.recorded" when (current.OverlapMs ?? current.SeparationMs) is { } ms =>
            FormattableString.Invariant($"{current.Reported}:{ms}"),
        "timeline.clock" when current.ClockBMinusAMs is { } clock =>
            JsonSerializer.Serialize(clock, HarnessJson.Default.SavedClockBounds),
        "timeline.gap_a" when current.LeftGap != null => current.LeftGap,
        "timeline.gap_b" when current.RightGap != null => current.RightGap,
        _ => throw new InvalidDataException("Timeline row unavailable"),
    };

    internal static HarnessReport Verify(TimelinePlan plan, TimelineExecution request,
        ReadOnlySpan<byte> bytes, SavedTimeline current)
    {
        var reply = JsonSerializer.Deserialize(bytes, Json.TimelineReceipt);
        if (reply == null || !ReferenceEquals(plan.View, current) || request.Value != TimelineHarness.Value(current)
            || reply.RequestId != plan.Card.RequestId || reply.RequestId != request.RequestId
            || reply.Target != plan.Target || reply.Target != request.Target || reply.Source != plan.Source)
            throw new InvalidDataException("Unconfirmed model visit");
        return TimelineHarness.Confirm(new(reply.SchemaVersion, reply.VisitId, reply.Card, reply.Action,
            reply.Readback, reply.Effects, reply.Observations, reply.FuelRemaining), request.VisitId,
            RowValue(current, plan.Target));
    }
}
