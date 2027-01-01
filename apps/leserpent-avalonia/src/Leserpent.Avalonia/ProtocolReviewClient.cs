using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed class ProtocolComparisonUnavailableException : IOException { }
internal sealed class ProtocolReaderUnavailableException : IOException { }

internal sealed record ProtocolReadback(int SchemaVersion, string Origin, ProtocolReview Review);
internal sealed record ProtocolReview(
    int SchemaVersion, string Kind, string Protocol, string Assessment, string Evidence,
    ProtocolCounts? Completion, ProtocolSecondary? Secondary,
    [property: JsonConverter(typeof(ProtocolCoverageConverter))] ProtocolCoverage Coverage);
internal sealed record ProtocolCounts(ulong Client, ulong Observed);
internal sealed record ProtocolSecondary(string Unit, ulong Client, ulong Observed);
internal sealed record ProtocolCoverage(
    string Source, ulong? Connections = null, ulong? GapConnections = null, bool? Incomplete = null,
    bool? Comparable = null, ProtocolUdp? Udp = null, ulong? TcpCandidates = null, bool? TcpIncomplete = null);
internal sealed record ProtocolUdp(
    ulong MatchedPairs, ulong QueryOnly, ulong ResponseOnly, ulong AmbiguousId, ulong QuestionMismatch,
    bool Incomplete, bool? SameMetadata, ulong? ClientTimeouts, ulong? ClientRetransmissions);

// Only the review property uses this converter. Decode still checks the original keys
// against the merged DTO; each output shape keeps its own explicit nulls.
internal sealed class ProtocolCoverageConverter : JsonConverter<ProtocolCoverage>
{
    internal sealed record DnsCoverage(string Source, ProtocolUdp? Udp, ulong? TcpCandidates, bool? TcpIncomplete);
    internal sealed record ConnectionCoverage(
        string Source, ulong Connections, ulong GapConnections, bool? Incomplete, bool Comparable);

    public override ProtocolCoverage Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>
        JsonSerializer.Deserialize(ref reader, ProtocolReviewJson.Default.ProtocolCoverage) ?? throw new JsonException();

    public override void Write(Utf8JsonWriter writer, ProtocolCoverage value, JsonSerializerOptions options)
    {
        var json = ProtocolReviewJson.Default;
        if (value.Source == "dns")
            JsonSerializer.Serialize(writer, new DnsCoverage(value.Source, value.Udp, value.TcpCandidates,
                value.TcpIncomplete), json.DnsCoverage);
        else if (value is { Source: "connections", Connections: { } total,
            GapConnections: { } gaps, Comparable: { } comparable })
            JsonSerializer.Serialize(writer, new ConnectionCoverage(value.Source, total, gaps, value.Incomplete,
                comparable), json.ConnectionCoverage);
        else throw new JsonException("Invalid protocol coverage");
    }
}

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    AllowDuplicateProperties = false,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(string[]))]
[JsonSerializable(typeof(ProtocolReadback))]
[JsonSerializable(typeof(ProtocolCoverage))]
[JsonSerializable(typeof(ProtocolCoverageConverter.DnsCoverage), TypeInfoPropertyName = "DnsCoverage")]
[JsonSerializable(typeof(ProtocolCoverageConverter.ConnectionCoverage), TypeInfoPropertyName = "ConnectionCoverage")]
internal partial class ProtocolReviewJson : JsonSerializerContext;

internal static class ProtocolReviewClient
{
    private const int RequestLimit = 16384;
    public static readonly string[] Protocols =
    [
        "dns", "http", "http2", "grpc", "otlp", "redis", "postgres", "mysql",
        "memcached", "mqtt", "kafka", "amqp", "nats", "smtp",
    ];
    private static readonly HashSet<string> KnownProtocols = new(Protocols, StringComparer.Ordinal);

    public static string? SecondaryFlag(string protocol) => protocol switch
    {
        "otlp" => "--client-rejected-exports",
        "kafka" => "--client-acknowledged-batches",
        "amqp" => "--client-settled-deliveries",
        "nats" => "--client-received-replies",
        "smtp" => "--client-accepted-messages",
        _ => null,
    };

    public static async Task<ProtocolReadback> ReadAsync(string[] arguments, CancellationToken lifetime)
    {
        lifetime.ThrowIfCancellationRequested();
        // At most six flag/value pairs (DNS). Bind the exact snapshot sent to the reader.
        if (arguments is not { Length: >= 2 and <= 14 }) throw Invalid();
        var args = arguments.ToArray();
        if (args.Any(s => string.IsNullOrEmpty(s) || s.Length > RequestLimit || s.Contains('\0'))
            || args.Sum(s => s.Length) > RequestLimit) throw Invalid();
        var expected = ParseArguments(args);
        var request = JsonSerializer.SerializeToUtf8Bytes(args, ProtocolReviewJson.Default.StringArray);
        if (request.Length > RequestLimit) throw Invalid();

        var name = OperatingSystem.IsWindows() ? "leserpentd.exe" : "leserpentd";
        var reader = LocalOrchestraServiceSupervisor.ResolveDaemonExecutable(Path.Combine(AppContext.BaseDirectory, name));
        try
        {
            var response = await LocalReader.RunAsync(reader, "review-protocol-v1", request,
                8192, 15, lifetime, requireSilent: true).ConfigureAwait(false);
            lifetime.ThrowIfCancellationRequested();
            return Decode(response, expected);
        }
        catch (OperationCanceledException error) when (!lifetime.IsCancellationRequested
            && error.CancellationToken.IsCancellationRequested)
        {
            throw new TimeoutException("Local protocol review timed out", error);
        }
        catch (JsonException) { throw Invalid(); }
    }

    internal sealed record Diagnosis(string Protocol, bool Udp, bool Tcp, bool Status,
        ulong? Completed, ulong? Secondary, ulong? Timeouts, ulong? Retransmissions);

    private static Diagnosis? ParseArguments(string[] args)
    {
        if (args is ["review", var file] && !file.StartsWith('-')) return null;
        var protocol = args[1];
        if (args[0] != "diagnose" || !KnownProtocols.Contains(protocol) || args.Length % 2 != 0)
            throw Invalid();
        var dns = protocol == "dns";
        var secondary = SecondaryFlag(protocol);
        var seen = new HashSet<string>(StringComparer.Ordinal);
        ulong? completed = null, extra = null, timeouts = null, retransmissions = null;
        for (var i = 2; i < args.Length; i += 2)
        {
            var flag = args[i];
            var value = args[i + 1];
            if (!seen.Add(flag) || value.StartsWith('-')) throw Invalid();
            if (dns ? flag is "--udp" or "--tcp" or "--status" : flag == "--report") continue;
            if (value.Length is < 1 or > 20 || (value.Length > 1 && value[0] == '0')
                || !value.All(char.IsAsciiDigit)
                || !ulong.TryParse(value, NumberStyles.None, CultureInfo.InvariantCulture, out var count))
                throw Invalid();
            if (flag == "--client-completed") completed = count;
            else if (flag == secondary) extra = count;
            else if (dns && flag == "--client-timeouts") timeouts = count;
            else if (dns && flag == "--client-retransmissions") retransmissions = count;
            else throw Invalid();
        }
        if (dns ? !seen.Contains("--udp") && !seen.SetEquals(["--tcp"]) : !seen.Contains("--report"))
            throw Invalid();
        return new(protocol, seen.Contains("--udp"), seen.Contains("--tcp"), seen.Contains("--status"),
            completed, extra, timeouts, retransmissions);
    }

    internal static ProtocolReadback Decode(ReadOnlyMemory<byte> bytes, Diagnosis? expected)
    {
        using var document = JsonDocument.Parse(bytes, new JsonDocumentOptions
        {
            MaxDepth = 8, AllowDuplicateProperties = false,
        });
        var root = document.RootElement;
        if (root.ValueKind != JsonValueKind.Object) throw Invalid();
        if (root.TryGetProperty("error", out var error))
        {
            if (root.EnumerateObject().Count() != 2 || !root.TryGetProperty("schema_version", out var version)
                || version.ValueKind != JsonValueKind.Number || !version.TryGetInt32(out var schema) || schema != 1
                || error.ValueKind != JsonValueKind.String) throw Invalid();
            if (error.ValueEquals("reader_unavailable") && expected != null)
                throw new ProtocolReaderUnavailableException();
            if (error.ValueEquals("comparison_unavailable") && expected != null
                && (expected.Completed.HasValue || expected.Secondary.HasValue))
                throw new ProtocolComparisonUnavailableException();
            throw Invalid();
        }

        var result = root.Deserialize(ProtocolReviewJson.Default.ProtocolReadback);
        if (result is not { SchemaVersion: 1, Review: { SchemaVersion: 1, Kind: "protocol_review", Coverage: not null } review }
            || result.Origin != (expected == null ? "saved" : "recomputed")
            || !KnownProtocols.Contains(review.Protocol) || !Verdict(review.Assessment) || !Verdict(review.Evidence)
            || !ValidCoverage(review, root.GetProperty("review").GetProperty("coverage")))
            throw Invalid();

        if (review.Secondary is { } secondary)
        {
            if (SecondaryFlag(review.Protocol) is not { } flag
                || secondary.Unit != flag["--client-".Length..].Replace('-', '_')) throw Invalid();
            if (review.Protocol is "smtp" or "otlp" && review.Completion is { } completed
                && secondary.Observed > completed.Observed) throw Invalid();
        }
        // A count difference can only add a gap, never clear the reader's evidence verdict.
        var mismatch = review.Completion?.Client != review.Completion?.Observed
            || review.Secondary?.Client != review.Secondary?.Observed;
        if (review.Assessment != (mismatch ? "gaps" : review.Evidence)) throw Invalid();

        var udp = review.Coverage.Udp;
        if (expected != null && (review.Protocol != expected.Protocol
            || review.Completion?.Client != expected.Completed || review.Secondary?.Client != expected.Secondary
            || (udp != null) != expected.Udp || review.Coverage.TcpCandidates.HasValue != expected.Tcp
            || (udp?.SameMetadata != null) != expected.Status || udp?.ClientTimeouts != expected.Timeouts
            || udp?.ClientRetransmissions != expected.Retransmissions))
            throw Invalid();
        return result;
    }

    private static bool ValidCoverage(ProtocolReview review, JsonElement fields)
    {
        // The merged DTO alone cannot distinguish a required null from an omitted or foreign field.
        bool Exact(params string[] names) => fields.EnumerateObject().Count() == names.Length
            && names.All(name => fields.TryGetProperty(name, out _));
        var c = review.Coverage;
        var gap = review.Evidence == "gaps";
        if (review.Protocol == "dns")
        {
            var observed = c.Udp?.MatchedPairs > 0 || c.TcpCandidates > 0;
            return c.Source == "dns" && Exact("source", "udp", "tcp_candidates", "tcp_incomplete")
                && (c.Udp != null || c.TcpCandidates.HasValue) && c.TcpCandidates.HasValue == c.TcpIncomplete.HasValue
                && (review.Completion == null || review.Completion.Observed == c.Udp?.MatchedPairs)
                && (gap || (review.Evidence == (observed ? "observed" : "no_observations")
                    && c.TcpIncomplete != true && c.Udp is null or { Incomplete: false, SameMetadata: not false,
                        QueryOnly: 0, ResponseOnly: 0, AmbiguousId: 0, QuestionMismatch: 0 }));
        }
        var counted = review.Completion?.Observed > 0 || review.Secondary?.Observed > 0;
        return c.Source == "connections" && Exact("source", "connections", "gap_connections", "incomplete", "comparable")
            && c.GapConnections <= c.Connections && c.Comparable is bool comparable
            && (c.Connections != 0 || (!counted && review.Evidence != "observed"))
            && (!counted || review.Evidence != "no_observations")
            && (review.Protocol != "smtp" || comparable)
            && (review.Protocol is not ("http" or "redis") || c.Incomplete != null)
            && (gap || (c.GapConnections == 0 && c.Incomplete != true))
            && (comparable || review.Completion == null && review.Secondary == null);
    }

    private static bool Verdict(string value) => value is "observed" or "gaps" or "no_observations";
    private static InvalidDataException Invalid() => new("Invalid local protocol review request or receipt");
}
