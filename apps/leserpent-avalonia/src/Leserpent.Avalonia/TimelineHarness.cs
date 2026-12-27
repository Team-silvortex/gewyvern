using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record HarnessProposal(string Action, string Target);
internal sealed record HarnessRequest(
    int SchemaVersion, string VisitId, string Card, HarnessProposal Proposal, string Value);
internal sealed record HarnessReceipt(
    int SchemaVersion, string VisitId, string Card, string Action, string Readback,
    int Effects, int Observations, int FuelRemaining);
internal sealed record HarnessReport(
    string Card, string Action, string Status, int Effects, int Observations, int FuelRemaining);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    AllowDuplicateProperties = false,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(SavedTimeline))]
[JsonSerializable(typeof(HarnessRequest))]
[JsonSerializable(typeof(HarnessReceipt))]
[JsonSerializable(typeof(HarnessReport))]
internal partial class HarnessJson : JsonSerializerContext;

// Only the selected anonymous control crosses this process boundary. The
// window retains ownership of the live selection and must check it again.
internal static class TimelineHarness
{
    internal static string Value(SavedTimeline view) =>
        JsonSerializer.Serialize(view, HarnessJson.Default.SavedTimeline);

    internal static HarnessRequest Approve(SavedTimeline view) =>
        new(1, Guid.NewGuid().ToString("N"), "timeline", new("observe", "timeline"), Value(view));

    internal static Task<ReadOnlyMemory<byte>> RunAsync(HarnessRequest visit, CancellationToken token) =>
        InvokeAsync("harness-v1", JsonSerializer.SerializeToUtf8Bytes(visit, HarnessJson.Default.HarnessRequest), token);

    internal static Task<ReadOnlyMemory<byte>> InvokeAsync(
        string operation, byte[] request, CancellationToken token) =>
        LocalReader.RunAsync(LocalOrchestraServiceSupervisor.ResolveLeseExecutable(), operation,
            request, 4096, 3, token, requireSilent: true);

    internal static HarnessReport Verify(
        HarnessRequest visit, ReadOnlySpan<byte> bytes, SavedTimeline current)
    {
        var reply = JsonSerializer.Deserialize(bytes, HarnessJson.Default.HarnessReceipt);
        if (reply == null || reply.Card != visit.Card || reply.Card != visit.Proposal.Target
            || reply.Action != visit.Proposal.Action || visit.Value != Value(current))
            throw new InvalidDataException("Unexpected timeline proposal");
        return Confirm(reply, visit.VisitId, visit.Value);
    }

    internal static HarnessReport Confirm(HarnessReceipt reply, string visitId, string expected)
    {
        if (reply is not { SchemaVersion: 1, Card: "timeline", Action: "observe",
                Effects: 2, Observations: 1, FuelRemaining: >= 0 and < 10_000 }
            || reply.VisitId != visitId || reply.Readback != expected)
            throw new InvalidDataException("Unconfirmed timeline readback");
        return new(reply.Card, reply.Action, "verified", reply.Effects, reply.Observations, reply.FuelRemaining);
    }
}
