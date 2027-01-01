using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

public sealed record RemoteInstanceSessionReceipt(
    string CommandId, string RuntimeId, ulong RuntimeRevision, string PlanRevision,
    string SessionId, string RunId, string PipelineKind, string RequestedBy,
    string Status, string Outcome, bool Replayed);

public sealed record RemoteInstanceRemovalReceipt(
    string CommandId, RemoteUnregistrationReceipt Receipt, bool Replayed);

public sealed class RemoteInstancePanelClient(RemoteClientOptions options) : IDisposable
{
    private const string SessionKind = "orchestra_session_handoff";
    private const string RemovalKind = "runtime_unregister";
    private const string Pipeline = "diagnostic";
    private readonly RemoteWireTransport transport = new(options);

    public async Task<RemoteInstanceSessionReceipt> CreateSessionAsync(
        string runtimeId, ulong expectedRevision, string expectedPlanRevision, string commandId,
        string principal, bool confirmed, CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var request = EncodeSession(runtimeId, expectedRevision, expectedPlanRevision, commandId, principal, confirmed);
        var response = await transport.PostAsync(request, SessionKind, cancellationToken).ConfigureAwait(false);
        return DecodeSession(response, runtimeId, expectedRevision, expectedPlanRevision, commandId, principal);
    }

    public async Task<RemoteInstanceRemovalReceipt> UnregisterAsync(
        string runtimeId, ulong expectedRevision, string commandId, string principal, bool confirmed,
        CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        var request = EncodeRemoval(runtimeId, expectedRevision, commandId, principal, confirmed);
        var response = await transport.PostAsync(request, RemovalKind, cancellationToken).ConfigureAwait(false);
        return DecodeRemoval(response, runtimeId, expectedRevision, commandId);
    }

    public void Dispose() => transport.Dispose();

    private static void RequireTarget(
        string runtimeId, ulong revision, string commandId, string principal, bool confirmed)
    {
        if (!confirmed)
            throw new ArgumentException("Explicit confirmation is required.", nameof(confirmed));
        if (revision == 0) throw new ArgumentOutOfRangeException(nameof(revision));
        RemoteQueryValidation.RequireIdentifier(runtimeId ?? "", "runtime ID");
        RemoteQueryValidation.RequireIdentifier(commandId ?? "", "command ID");
        RemoteQueryValidation.RequireIdentifier(principal ?? "", "principal");
    }

    private static byte[] EncodeSession(
        string runtimeId, ulong revision, string planRevision, string commandId, string principal, bool confirmed)
    {
        RequireTarget(runtimeId, revision, commandId, principal, confirmed);
        if (commandId.Length > 96) throw new ArgumentException("Invalid session command ID.", nameof(commandId));
        if (principal.Length > 80) throw new ArgumentException("Invalid session requester.", nameof(principal));
        if (planRevision != FormattableString.Invariant($"orchestra-v1-{revision}-session_preparation"))
            throw new ArgumentException("Expected the current session preparation plan.", nameof(planRevision));
        var payload = new PanelSessionRequest(new RemotePrincipal { Id = principal }, ["orchestra.write"],
            commandId, runtimeId, revision, planRevision, confirmed, Pipeline);
        return JsonSerializer.SerializeToUtf8Bytes(
            new PanelEnvelope<PanelSessionRequest>(1, new(SessionKind, payload)), PanelJson.Default.SessionRequest);
    }

    private static byte[] EncodeRemoval(
        string runtimeId, ulong revision, string commandId, string principal, bool confirmed)
    {
        RequireTarget(runtimeId, revision, commandId, principal, confirmed);
        var payload = new PanelRemovalRequest(new RemotePrincipal { Id = principal }, ["runtime.unregister"],
            commandId, [new RemoteUnregistrationTarget(runtimeId, revision)], confirmed);
        return JsonSerializer.SerializeToUtf8Bytes(
            new PanelEnvelope<PanelRemovalRequest>(1, new(RemovalKind, payload)), PanelJson.Default.RemovalRequest);
    }

    // Match the two distinct durable identities in leserpentd's orchestra/session.rs.
    private static string SessionIdentity(string prefix, string commandId, string runtimeId)
    {
        var digest = SHA256.HashData(Encoding.UTF8.GetBytes($"{prefix}\0{commandId}\0{runtimeId}"));
        return $"{prefix}-{Convert.ToHexStringLower(digest.AsSpan(0, 16))}";
    }

    private static RemoteInstanceSessionReceipt DecodeSession(ReadOnlySpan<byte> response,
        string runtimeId, ulong revision, string planRevision, string commandId, string principal)
    {
        var receipt = Decode(response, "orchestra_session_receipt", PanelJson.Default.RemoteInstanceSessionReceipt);
        if (receipt.CommandId != commandId || receipt.RuntimeId != runtimeId
            || receipt.RuntimeRevision != revision || receipt.PlanRevision != planRevision
            || receipt.SessionId != SessionIdentity("session", commandId, runtimeId)
            || receipt.RunId != SessionIdentity("orun-session", commandId, runtimeId)
            || receipt.RequestedBy != principal || receipt.PipelineKind != Pipeline
            || receipt.Status != "running" || receipt.Outcome != "ok")
            throw new InvalidDataException("Session receipt does not match the confirmed request.");
        return receipt;
    }

    private static RemoteInstanceRemovalReceipt DecodeRemoval(
        ReadOnlySpan<byte> response, string runtimeId, ulong revision, string commandId)
    {
        var wire = Decode(response, "runtime_unregistered", PanelJson.Default.PanelRemovalResponse);
        if (wire.CommandId != commandId || wire.Removed is not [var target] || target is null
            || target.RuntimeId != runtimeId || target.ExpectedRevision != revision)
            throw new InvalidDataException("Removal receipt does not match the confirmed target.");

        var receipt = RemoteUnregistrationReceiptCodec.ValidateReceipt(new WireUnregistrationReceipt
        {
            OperationGeneration = wire.OperationGeneration,
            Removed = wire.Removed,
            DeletedOrchestraRuntimeCount = wire.DeletedOrchestraRuntimeCount,
            DeletedOrchestraRunCount = wire.DeletedOrchestraRunCount,
            DeletedOrchestraEventCount = wire.DeletedOrchestraEventCount,
            RemovedAtUnixMs = wire.RemovedAtUnixMs,
        });
        return new(wire.CommandId, receipt, wire.Replayed);
    }

    private static T Decode<T>(ReadOnlySpan<byte> response, string kind, JsonTypeInfo<T> shape) where T : class
    {
        if (response.Length > RemoteEventCodec.MaxMessageBytes)
            throw new InvalidDataException("Instance panel response exceeds the protocol limit.");
        try
        {
            var envelope = JsonSerializer.Deserialize(response, PanelJson.Default.WireResponseEnvelope);
            if (envelope is not { SchemaVersion: 1, Response.Payload.ValueKind: JsonValueKind.Object })
                throw new InvalidDataException("Invalid instance panel envelope.");
            var reply = envelope.Response;
            if (reply.Kind == "error")
            {
                var error = reply.Payload.Deserialize(PanelJson.Default.PanelError);
                if (error is not { Code.Length: > 0 and <= 128, Message.Length: > 0 and <= 4096 })
                    throw new InvalidDataException("Invalid instance panel error.");
                // Neither a service message nor an arbitrary error code belongs in the UI.
                throw new RemoteMutationException("instance_command_error", "The instance command returned an error.");
            }
            if (reply.Kind != kind) throw new InvalidDataException("Unexpected instance panel response kind.");
            return reply.Payload.Deserialize(shape) ?? throw new InvalidDataException("Missing instance receipt.");
        }
        catch (JsonException)
        {
            throw new InvalidDataException("Invalid instance panel response JSON.");
        }
    }

    public static void VerifyContract()
    {
        // Keep the revision above u32. No client, credentials or transport are needed.
        const ulong revision = 4294967303;
        const string plan = "orchestra-v1-4294967303-session_preparation";
        const string runtime = "runtime-a", principal = "operator-a", command = "panel-a";
        static void Exact(byte[] request, string expected)
        {
            using var actual = JsonDocument.Parse(request);
            using var fixture = JsonDocument.Parse(expected);
            if (!JsonElement.DeepEquals(actual.RootElement, fixture.RootElement))
                throw new InvalidDataException("Instance panel request contract drifted.");
        }

        static T Reject<T>(Action attempt) where T : Exception
        {
            try { attempt(); }
            catch (T expected) { return expected; }
            throw new InvalidDataException("An invalid instance panel fixture was accepted.");
        }

        Exact(EncodeSession(runtime, revision, plan, command, principal, true), """
            {"schema_version":1,"request":{"kind":"orchestra_session_handoff","payload":{
              "principal":{"id":"operator-a"},"capabilities":["orchestra.write"],"command_id":"panel-a",
              "runtime_id":"runtime-a","expected_revision":4294967303,
              "expected_plan_revision":"orchestra-v1-4294967303-session_preparation",
              "confirmed":true,"pipeline_kind":"diagnostic"}}}
            """);
        Exact(EncodeRemoval(runtime, revision, command, principal, true), """
            {"schema_version":1,"request":{"kind":"runtime_unregister","payload":{
              "principal":{"id":"operator-a"},"capabilities":["runtime.unregister"],"command_id":"panel-a",
              "targets":[{"runtime_id":"runtime-a","expected_revision":4294967303}],"confirmed":true}}}
            """);
        Reject<ArgumentException>(() => EncodeSession(runtime, revision, plan, command, principal, false));
        Reject<ArgumentException>(() => EncodeRemoval(runtime, revision, command, principal, false));
        Reject<ArgumentException>(() => EncodeRemoval(runtime, 0, command, principal, true));
        Reject<ArgumentException>(() => EncodeRemoval("two ids", revision, command, principal, true));
        Reject<ArgumentException>(() => EncodeRemoval(runtime, revision, command, "", true));
        Reject<ArgumentException>(() => EncodeSession(runtime, revision, plan, "bad/id", principal, true));
        Reject<ArgumentException>(() => EncodeSession(runtime, revision, plan, new string('a', 97), principal, true));
        Reject<ArgumentException>(() => EncodeSession(runtime, revision, plan, command, new string('a', 81), true));
        Reject<ArgumentException>(() => EncodeSession(runtime, revision + 1, plan, command, principal, true));
        Reject<ArgumentException>(() => EncodeSession(runtime, revision,
            "orchestra-v1-4294967303-runtime_triage", command, principal, true));

        const string session = """
            {"schema_version":1,"response":{"kind":"orchestra_session_receipt","payload":{
              "command_id":"panel-a","runtime_id":"runtime-a","runtime_revision":4294967303,
              "plan_revision":"orchestra-v1-4294967303-session_preparation",
              "session_id":"session-d1b2e6e18dcbc0cc88d57cfdef6ec2b9",
              "run_id":"orun-session-2782758293a1880bfde12fad58a10c05","pipeline_kind":"diagnostic",
              "requested_by":"operator-a","status":"running","outcome":"ok","replayed":false}}}
            """;
        const string removal = """
            {"schema_version":1,"response":{"kind":"runtime_unregistered","payload":{
              "command_id":"panel-a","operation_generation":9,
              "removed":[{"runtime_id":"runtime-a","expected_revision":4294967303}],
              "deleted_orchestra_runtime_count":1,"deleted_orchestra_run_count":2,
              "deleted_orchestra_event_count":6,"removed_at_unix_ms":1700000000000,"replayed":true}}}
            """;
        static RemoteInstanceSessionReceipt Session(string text) =>
            DecodeSession(Encoding.UTF8.GetBytes(text), runtime, revision, plan, command, principal);
        static RemoteInstanceRemovalReceipt Removal(string text) =>
            DecodeRemoval(Encoding.UTF8.GetBytes(text), runtime, revision, command);

        if (Session(session).Replayed
            || !Session(session.Replace("false", "true")).Replayed
            || Removal(removal) is not { Replayed: true, Receipt.OperationGeneration: 9,
                Receipt.DeletedOrchestraRunCount: 2, Receipt.DeletedOrchestraEventCount: 6 }
            || Removal(removal.Replace("true", "false")).Replayed)
            throw new InvalidDataException("Instance panel receipt contract drifted.");

        foreach (var (before, after) in new[]
        {
            ("\"schema_version\":1", "\"schema_version\":2"),
            ("orchestra_session_receipt", "runtime_unregistered"),
            ("panel-a", "panel-b"), ("runtime-a", "runtime-b"),
            ("\"runtime_revision\":4294967303", "\"runtime_revision\":7"),
            ("session_preparation", "runtime_triage"), ("operator-a", "operator-b"),
            ("diagnostic", "other"), ("running", "stopped"), ("\"ok\"", "\"queued\""),
            ("session-d1b2", "session-01b2"), ("orun-session-2782", "orun-session-0782"),
            (",\"replayed\":false", ""), ("false", "false,\"extra\":0"),
            ("false", "false,\"replayed\":true"),
        })
            Reject<InvalidDataException>(() => Session(session.Replace(before, after, StringComparison.Ordinal)));

        foreach (var (before, after) in new[]
        {
            ("runtime_unregistered", "runtime_unregistration_receipt"),
            ("panel-a", "panel-b"), ("runtime-a", "runtime-b"), ("4294967303", "7"),
            ("\"operation_generation\":9,", ""), ("\"operation_generation\":9", "\"operation_generation\":0"),
            ("[{", "[null,{"), ("[{", "[{\"runtime_id\":\"runtime-b\",\"expected_revision\":1},{"),
            ("runtime_count\":1", "runtime_count\":2"), ("run_count\":2", "run_count\":33"),
            ("event_count\":6", "event_count\":7"), ("1700000000000", "-1"),
            (",\"replayed\":true", ""), ("true", "true,\"extra\":0"),
        })
            Reject<InvalidDataException>(() => Removal(removal.Replace(before, after, StringComparison.Ordinal)));

        var rejected = Reject<RemoteMutationException>(() => Session("""
            {"schema_version":1,"response":{"kind":"error","payload":{"code":"private-code","message":"private-detail"}}}
            """));
        if (rejected.Code.Contains("private", StringComparison.Ordinal)
            || rejected.Message.Contains("private", StringComparison.Ordinal))
            throw new InvalidDataException("Instance command error exposed service details.");
    }
}

internal sealed record PanelEnvelope<T>(int SchemaVersion, PanelCommand<T> Request);
internal sealed record PanelCommand<T>(string Kind, T Payload);
internal sealed record PanelSessionRequest(RemotePrincipal Principal, string[] Capabilities,
    string CommandId, string RuntimeId, ulong ExpectedRevision, string ExpectedPlanRevision,
    bool Confirmed, string PipelineKind);
internal sealed record PanelRemovalRequest(RemotePrincipal Principal, string[] Capabilities,
    string CommandId, RemoteUnregistrationTarget[] Targets, bool Confirmed);
internal sealed record PanelRemovalResponse(string CommandId, ulong OperationGeneration,
    List<WireUnregistrationTarget> Removed, uint DeletedOrchestraRuntimeCount, ulong DeletedOrchestraRunCount,
    ulong DeletedOrchestraEventCount, long RemovedAtUnixMs, bool Replayed);
internal sealed record PanelError(string Code, string Message);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    AllowDuplicateProperties = false,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(PanelEnvelope<PanelSessionRequest>), TypeInfoPropertyName = "SessionRequest")]
[JsonSerializable(typeof(PanelEnvelope<PanelRemovalRequest>), TypeInfoPropertyName = "RemovalRequest")]
[JsonSerializable(typeof(WireResponseEnvelope))]
[JsonSerializable(typeof(RemoteInstanceSessionReceipt))]
[JsonSerializable(typeof(PanelRemovalResponse))]
[JsonSerializable(typeof(PanelError))]
internal partial class PanelJson : JsonSerializerContext;
