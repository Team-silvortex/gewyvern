using System.Text.Json;
using System.Text.Json.Serialization;

public sealed record RemoteCaptureSide(
    string RuntimeId, ulong ExpectedRevision, RemoteCaptureRead? Response, string? Failure);
public sealed record RemoteCaptureRead(RemoteCaptureCursor Cursor, RemotePublication? Publication);
public sealed record RemoteCaptureCursor(
    string Authority, string RuntimeId, ulong Revision, string ReadId);
public sealed record RemoteCaptureClock(ulong FirstMs, ulong LastMs);
public sealed record RemotePublication(
    string Generation, RemoteCaptureObservation Observation, RemoteCaptureClock? Clock = null);
public sealed record RemoteCaptureObservation(
    string RunId, string ScopeSha256, int UdpPort, string State, RemoteCaptureKernel Kernel,
    string Received, string Retained, string UserspaceDropped, string DecodeRejected,
    bool FinalAccounted, bool Incomplete, RemoteCaptureSpan? Facts, bool? BeforeCutoff);
public sealed record RemoteCaptureKernel(
    string Matched, string RingDropped, string Unsupported, string Malformed, string NoCookie);
public sealed record RemoteCaptureSpan(int Count, long? FirstMs, long? LastMs);

internal sealed record CaptureEnvelope(int SchemaVersion, CaptureRequest Request);
internal sealed record CaptureRequest(string Kind, CapturePayload Payload);
internal sealed record CapturePayload(RemotePrincipal Principal, string[] Capabilities,
    string RuntimeId, ulong ExpectedRevision, RemoteCaptureCursor? Cursor);
internal sealed record CaptureResultEnvelope(int SchemaVersion, CaptureResult Response);
internal sealed record CaptureResult(string Kind, JsonElement Payload);
internal sealed record CaptureError(string Code, string Message);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    AllowDuplicateProperties = false,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(CaptureEnvelope))]
[JsonSerializable(typeof(CaptureResultEnvelope))]
[JsonSerializable(typeof(CaptureError))]
[JsonSerializable(typeof(RemoteCaptureRead))]
internal partial class CaptureJson : JsonSerializerContext;

internal static class RemoteCaptureReader
{
    internal static async Task<RemoteCaptureSide> ReadAsync(
        RemoteWireTransport transport, string runtimeId, ulong revision, CancellationToken lifetime)
    {
        RemoteQueryValidation.RequireIdentifier(runtimeId, "runtime_id");
        if (revision == 0) throw new InvalidDataException("Missing runtime revision");
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
        deadline.CancelAfter(TimeSpan.FromSeconds(8));
        var token = deadline.Token;
        RemoteCaptureCursor? cursor = null;
        RemoteCaptureSide Gap(string code) => new(runtimeId, revision, null, code);
        try
        {
            while (true)
            {
                token.ThrowIfCancellationRequested();
                var envelope = new CaptureEnvelope(1, new CaptureRequest("capture_read",
                    new CapturePayload(new RemotePrincipal { Id = "avalonia-hub" },
                        ["runtime.read"], runtimeId, revision, cursor)));
                var bytes = JsonSerializer.SerializeToUtf8Bytes(envelope, CaptureJson.Default.CaptureEnvelope);
                var reply = await transport.PostCaptureReadAsync(bytes, token).ConfigureAwait(false);
                token.ThrowIfCancellationRequested();
                var wire = JsonSerializer.Deserialize(reply.AsSpan(), CaptureJson.Default.CaptureResultEnvelope);
                if (wire is not { SchemaVersion: 1 }) return Gap("invalid");
                if (wire.Response.Kind == "error")
                {
                    var code = wire.Response.Payload.Deserialize(CaptureJson.Default.CaptureError)?.Code;
                    return Gap(code switch
                    {
                        "unauthorized" or "forbidden" or "capture_denied" => "denied",
                        "invalid_request" or "capture_unsupported" => "unsupported",
                        "capture_not_registered" or "capture_busy" or "capture_timed_out"
                            or "capture_session_changed" or "capture_revision_mismatch"
                            or "capture_run_mismatch" or "capture_generation_mismatch"
                            or "capture_export_mismatch" or "capture_invalid" => code["capture_".Length..],
                        _ => "unavailable",
                    });
                }
                if (wire.Response.Kind != "capture_read") return Gap("invalid");
                var read = wire.Response.Payload.Deserialize(CaptureJson.Default.RemoteCaptureRead);
                if (read is null || read.Cursor.RuntimeId != runtimeId || read.Cursor.Revision != revision
                    || !read.Cursor.Authority.StartsWith("daemon-", StringComparison.Ordinal)
                    || !IsId(read.Cursor.Authority[7..]) || !IsId(read.Cursor.ReadId)
                    || (cursor is not null && read.Cursor != cursor))
                    return Gap("session_changed");
                if (read.Publication is { } publication)
                {
                    // Only a poll can yield a result. Never accept an unsolicited publication.
                    if (cursor is null || !IsId(publication.Generation)
                        || publication.Observation.BeforeCutoff is not null
                        || JsonSerializer.SerializeToUtf8Bytes(read, CaptureJson.Default.RemoteCaptureRead).Length > 4096)
                        return Gap("invalid");
                    return new(runtimeId, revision, read, null);
                }
                cursor = read.Cursor;
                await Task.Delay(80, token).ConfigureAwait(false);
            }
        }
        catch (OperationCanceledException) when (!lifetime.IsCancellationRequested)
        {
            return Gap("timed_out");
        }
        catch (Exception error) when (error is JsonException or InvalidDataException)
        {
            return Gap("invalid");
        }
        catch (Exception error) when (error is IOException or HttpRequestException or ObjectDisposedException)
        {
            return Gap("unavailable");
        }
    }

    private static bool IsId(string value) => value.Length == 32 && value.All(char.IsAsciiHexDigitLower);
}
