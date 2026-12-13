using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record SavedComparison(
    int SchemaVersion, long? SinceMs, string Assessment, SavedSource Left, SavedSource Right,
    SavedRuleCheck? LeseCheck = null);
internal sealed record SavedRuleCheck(
    string Status, int? Reads = null, int? FuelRemaining = null, int? Line = null, int? Column = null);
internal sealed record SavedSource(string Authority, string Runtime, string Status, SavedCapture? Capture);
internal sealed record SavedCapture(
    string RunId, string ScopeSha256, int UdpPort, string State, SavedKernel Kernel,
    string Received, string Retained, string UserspaceDropped, string DecodeRejected,
    bool FinalAccounted, bool Incomplete, SavedFactSpan? Facts, bool? BeforeCutoff);
internal sealed record SavedKernel(
    string Matched, string RingDropped, string Unsupported, string Malformed, string NoCookie);
internal sealed record SavedFactSpan(int Count, long? FirstMs, long? LastMs);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(string[]))]
[JsonSerializable(typeof(SavedComparison))]
internal partial class SavedEvidenceJson : JsonSerializerContext;

internal static class SavedEvidenceClient
{
    // One local process per comparison. File paths go over stdin, never in the process list.
    public static async Task<SavedComparison> CompareAsync(
        string[] arguments, CancellationToken lifetime)
    {
        lifetime.ThrowIfCancellationRequested();
        var request = JsonSerializer.SerializeToUtf8Bytes(arguments, SavedEvidenceJson.Default.StringArray);
        if (request.Length > 16384)
            throw new InvalidDataException("Oversized comparison request");
        var response = await LocalReader.RunAsync(
            LocalOrchestraServiceSupervisor.ResolveDaemonExecutable(), "compare-saved-v1",
            request, 8192, 10, lifetime).ConfigureAwait(false);
        var result = JsonSerializer.Deserialize(
            response.Span, SavedEvidenceJson.Default.SavedComparison);
        var hasCutoff = arguments.Length >= 6 && arguments[4] == "--since-ms";
        var hasRule = arguments.Length >= 6 && arguments[^2] == "--lese-check";
        if (result is not { SchemaVersion: 1 }
            || result.Left.Authority + "/" + result.Left.Runtime != arguments[0]
            || result.Right.Authority + "/" + result.Right.Runtime != arguments[2]
            || result.SinceMs?.ToString(System.Globalization.CultureInfo.InvariantCulture)
                != (hasCutoff ? arguments[5] : null)
            || (result.LeseCheck != null) != hasRule)
            throw new InvalidDataException("Unexpected comparison binding");
        return result;
    }

    public static async Task VerifyAsync(string left, string right, string? rule = null)
    {
        string[] inputs = ["east/dns", left, "west/dns", right];
        var both = await CompareAsync(inputs, CancellationToken.None);
        if (both.Assessment != "overlapping_facts" || both.Left.Capture is not { } a
            || both.Right.Capture is not { } b || a.RunId != b.RunId
            || a.ScopeSha256 == b.ScopeSha256 || a.Facts?.Count != 2 || b.Facts?.Count != 2)
            throw new InvalidDataException("Unexpected offline comparison");
        var gap = await CompareAsync(["east/dns", left, "west/dns", "-"], CancellationToken.None);
        if (gap.Assessment != "gaps" || gap.Left != both.Left || gap.Right.Status != "missing"
            || gap.Right.Capture != null)
            throw new InvalidDataException("Missing source lost its peer");
        var stale = await CompareAsync([.. inputs, "--since-ms", "1797163200136"], CancellationToken.None);
        if (stale.Assessment != "gaps" || stale.Left.Capture?.BeforeCutoff != true
            || stale.Right.Capture?.BeforeCutoff != false)
            throw new InvalidDataException("Cutoff not preserved");
        if (rule is null) return;
        var pass = await CompareAsync([.. inputs, "--lese-check", rule], CancellationToken.None);
        var fail = await CompareAsync(
            [.. inputs, "--since-ms", "1797163200136", "--lese-check", rule], CancellationToken.None);
        if (pass.LeseCheck is not { Status: "passed", Reads: 3 }
            || fail.LeseCheck is not { Status: "rejected", Reads: 1 }
            || pass with { LeseCheck = null } != both || fail with { LeseCheck = null } != stale)
            throw new InvalidDataException("Lese check changed the evidence or missed its branch");
    }
}
