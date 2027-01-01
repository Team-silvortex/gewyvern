using System.Text.Json;
using System.Text.Json.Serialization;

internal sealed record SavedComparison(
    int SchemaVersion, long? SinceMs, string Assessment, SavedSource Left, SavedSource Right,
    SavedTimeline Timeline, SavedRuleCheck? LeseCheck = null);
internal sealed record SavedTimeline(
    string Reported, long? OverlapMs, long? SeparationMs, string? LeftGap, string? RightGap,
    SavedClockBounds? ClockBMinusAMs, string Aligned, string Causality);
internal sealed record SavedClockBounds(long Min, long Max, string Direction, long ReadElapsedMs);
internal sealed record SavedRuleCheck(
    string Status, int? Reads = null, int? FuelRemaining = null, int? Line = null, int? Column = null);
internal sealed record SavedSource(
    string Authority, string Runtime, string Status, RemoteCaptureObservation? Capture,
    SavedBinding? Binding = null, string? Session = null);
internal sealed record SavedBinding(string ExpectedRevision, string Status, string? Generation = null);
internal sealed record ObservedComparison(
    RemoteCaptureSide Left, RemoteCaptureSide Right, bool SameSession, long ElapsedMs, long? SinceMs, string? Rule);

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(string[]))]
[JsonSerializable(typeof(SavedComparison))]
[JsonSerializable(typeof(ObservedComparison))]
internal partial class SavedEvidenceJson : JsonSerializerContext;

internal static class SavedEvidenceClient
{
    // One local process per comparison. File paths go over stdin, never in the process list.
    public static async Task<SavedComparison> CompareAsync(
        string[] arguments, CancellationToken lifetime)
    {
        lifetime.ThrowIfCancellationRequested();
        var request = JsonSerializer.SerializeToUtf8Bytes(arguments, SavedEvidenceJson.Default.StringArray);
        var result = await RunAsync("compare-saved-v1", request, lifetime).ConfigureAwait(false);
        var hasCutoff = arguments.Length >= 6 && arguments[4] == "--since-ms";
        var bindingIndex = hasCutoff ? 6 : 4;
        var bound = arguments.Length >= bindingIndex + 3 && arguments[bindingIndex] == "--bindings";
        var hasRule = arguments.Length >= 6 && arguments[^2] == "--lese-check";
        if (result is not { SchemaVersion: 1 }
            || !Matches(result.Left, arguments[0], bound, result.Assessment)
            || !Matches(result.Right, arguments[2], bound, result.Assessment)
            || result.SinceMs?.ToString(System.Globalization.CultureInfo.InvariantCulture)
                != (hasCutoff ? arguments[5] : null)
            || (result.LeseCheck != null) != hasRule)
            throw new InvalidDataException("Unexpected comparison binding");
        return result;
    }

    private static bool Matches(SavedSource side, string selector, bool bound, string assessment)
    {
        if (side.Session is not null) return false;
        var name = $"{side.Authority}/{side.Runtime}";
        if (!bound) return side.Binding is null && name == selector;
        if (side.Binding is not { } record || $"{name}@{record.ExpectedRevision}" != selector)
            return false;
        if (record.Status == "consistent")
            return record.Generation is { Length: 32 } id && id.All(char.IsAsciiHexDigitLower)
                && side.Capture?.Facts is not null;
        return assessment == "gaps" && side.Capture is null && record.Generation is null
            && side.Status is "missing" or "unreadable" or "invalid"
            && record.Status is "export_required" or "missing_record" or "unreadable_record"
                or "invalid_record" or "source_mismatch" or "revision_mismatch"
                or "run_mismatch" or "generation_mismatch" or "export_mismatch";
    }

    private static async Task<SavedComparison> RunAsync(
        string operation, byte[] request, CancellationToken lifetime)
    {
        if (request.Length > 16384)
            throw new InvalidDataException("Oversized comparison request");
        ReadOnlyMemory<byte> response;
        try
        {
            response = await LocalReader.RunAsync(
                LocalOrchestraServiceSupervisor.ResolveDaemonExecutable(), operation,
                request, 8192, 10, lifetime).ConfigureAwait(false);
        }
        catch (OperationCanceledException error) when (!lifetime.IsCancellationRequested
            && error.CancellationToken.IsCancellationRequested)
        {
            // LocalReader links just the visit lifetime and its own deadline.
            throw new TimeoutException("Local comparison timed out", error);
        }
        return JsonSerializer.Deserialize(response.Span, SavedEvidenceJson.Default.SavedComparison)
            ?? throw new InvalidDataException("Missing comparison result");
    }

    internal static bool TryParseCutoff(string? cutoff, out long? milliseconds)
    {
        milliseconds = null;
        if (string.IsNullOrEmpty(cutoff)) return true;
        var culture = System.Globalization.CultureInfo.InvariantCulture;
        if (!long.TryParse(cutoff, System.Globalization.NumberStyles.None, culture, out var value)
            || value < 0 || value > 253402300799999 || value.ToString(culture) != cutoff)
            return false;
        milliseconds = value;
        return true;
    }

    public static async Task<SavedComparison> CompareLiveAsync(
        HubCaptureChoice left, HubCaptureChoice right, string? cutoff, string? rule,
        CancellationToken lifetime)
    {
        lifetime.ThrowIfCancellationRequested();
        if (!TryParseCutoff(cutoff, out var since)) throw new InvalidDataException("Invalid cutoff");
        async Task<RemoteCaptureSide> Fetch(HubCaptureChoice choice)
        {
            try
            {
                return await choice.Read(lifetime);
            }
            catch (Exception error) when (StartupFailure.IsExpected(error)
                || error is TimeoutException or TaskCanceledException)
            {
                lifetime.ThrowIfCancellationRequested();
                return new(choice.RuntimeId, choice.Revision, null, "unavailable");
            }
        }
        var started = System.Diagnostics.Stopwatch.GetTimestamp();
        var sides = await Task.WhenAll(Fetch(left), Fetch(right));
        var elapsed = System.Diagnostics.Stopwatch.GetElapsedTime(started);
        lifetime.ThrowIfCancellationRequested();
        var input = new ObservedComparison(sides[0], sides[1], left.Group.DaemonId == right.Group.DaemonId,
            (long)elapsed.TotalMilliseconds, since, rule);
        var bytes = JsonSerializer.SerializeToUtf8Bytes(input, SavedEvidenceJson.Default.ObservedComparison);
        var result = await RunAsync("compare-observed-v1", bytes, lifetime).ConfigureAwait(false);
        if (result.SchemaVersion != 1 || result.SinceMs != since
            || (result.LeseCheck is null) != (rule is null)
            || !MatchesLive(result.Left, input.Left, result.Assessment)
            || !MatchesLive(result.Right, input.Right, result.Assessment))
            throw new InvalidDataException("Unexpected daemon observation binding");
        return result;
    }

    private static bool MatchesLive(SavedSource side, RemoteCaptureSide input, string assessment)
    {
        if (side.Runtime != input.RuntimeId) return false;
        if (side.Session != "observed")
            return assessment == "gaps" && side.Capture is null && side.Binding is null
                && side.Status is "missing" or "invalid"
                && (side.Session is "session_changed" or "invalid" || side.Session == input.Failure);
        return input.Response is { Publication: { } publication, Cursor: var cursor }
            && input.Failure is null
            && side.Authority == cursor.Authority
            && cursor.Revision == input.ExpectedRevision && cursor.RuntimeId == input.RuntimeId
            && side.Binding is { Status: "consistent" } binding
            && binding.ExpectedRevision == cursor.Revision.ToString(System.Globalization.CultureInfo.InvariantCulture)
            && binding.Generation == publication.Generation
            && side.Capture is { Facts: not null } capture
            && (capture with { BeforeCutoff = null }) == publication.Observation;
    }

    public static async Task VerifyRecordsAsync(
        string left, string right, string first, string second, string? rule)
    {
        string[] args = ["east/dns@7", left, "west/dns@11", right,
            "--since-ms", "1797163200135", "--bindings", first, second];
        if (rule != null) args = [.. args, "--lese-check", rule];
        var both = await CompareAsync(args, CancellationToken.None);
        if (both.Assessment != "overlapping_facts"
            || both.Left.Binding?.Status != "consistent" || both.Right.Binding?.Status != "consistent"
            || (rule != null && both.LeseCheck?.Status != "passed"))
            throw new InvalidDataException("Unexpected saved source records");
        args[2] = "west/dns@12";
        var gap = await CompareAsync(args, CancellationToken.None);
        if (gap.Left != both.Left || gap.Right.Binding?.Status != "revision_mismatch"
            || (rule != null && gap.LeseCheck?.Status != "rejected"))
            throw new InvalidDataException("Stale revision did not isolate the affected side");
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
