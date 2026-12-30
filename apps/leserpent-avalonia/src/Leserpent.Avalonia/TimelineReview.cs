using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Serialization;

// File selections are private to the local profile. A live selection is only a
// lookup key for the newly authorized Hub: no URL, token, client or snapshot.
internal sealed record ReviewSelection(
    string? File, string? Alias, string? Record, string? Revision, string? Instance)
{
    internal static string LiveKey(HubCaptureChoice choice) =>
        LiveKey(choice.Group.DaemonId, choice.RuntimeId, choice.Revision);

    internal static string LiveKey(string daemon, string runtime, ulong revision) =>
        Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(
            FormattableString.Invariant($"{daemon.Length}:{daemon}:{runtime.Length}:{runtime}:{revision}"))));
}

internal sealed record TimelineReview(
    int SchemaVersion, bool Live, bool Bound, ReviewSelection A, ReviewSelection B,
    long? Cutoff, string? Rule, TimelineBasis Progress)
{
    internal void Validate()
    {
        static bool Digest(string? value) =>
            value is { Length: 64 } && value.All(char.IsAsciiHexDigitUpper);
        static bool Locator(string? path) => path == null || (path.Length is > 0 and <= 4096
            && Path.IsPathFullyQualified(path) && !path.Any(char.IsControl));
        // The local draft must not displace a usable checkpoint halfway through
        // typing a saved selector. The comparison helper still validates its inputs.
        bool Identifier(string value) => value.Length > 0 && value.Length <= (Bound ? 128 : 96)
            && (Bound || char.IsAsciiLetterOrDigit(value[0]))
            && value.All(c => char.IsAsciiLetterOrDigit(c) || c is '_' or '-' or '.' || Bound && c == ':');

        bool Valid(ReviewSelection side)
        {
            if (Live)
                return side is { File: null, Alias: null, Record: null, Revision: null } && Digest(side.Instance);
            return side.Instance == null && side.Alias is { Length: > 0 and <= 257 }
                && side.Alias.Split('/') is [var daemon, var runtime] && Identifier(daemon) && Identifier(runtime)
                && Locator(side.File)
                && (Bound ? Locator(side.Record) && side.Revision is { Length: > 0 and <= 20 } revision
                    && revision[0] != '0' && ulong.TryParse(revision, NumberStyles.None,
                        CultureInfo.InvariantCulture, out _) : side.Record == null && side.Revision == null);
        }

        if (SchemaVersion != 1 || Live && Bound || !Valid(A) || !Valid(B)
            || Cutoff is < 0 or > 253402300799999 || !Locator(Rule)
            || Progress.Left != null && !Digest(Progress.Left) || Progress.Right != null && !Digest(Progress.Right)
            || Progress.Rows.Length > 4
            || Progress.Rows.Length == 0 && (Progress.Left != null || Progress.Right != null))
            throw new InvalidDataException("Invalid local review");
        var seen = new HashSet<string>();
        foreach (var item in Progress.Rows)
        {
            if (item == null || !seen.Add(item.Row)
                || item.Row is not ("timeline.recorded" or "timeline.clock" or "timeline.gap_a" or "timeline.gap_b")
                || item.Basis != null && (!Digest(item.Basis)
                    || !TimelineAnchor.Applies(item.Row, Progress.Left != null, Progress.Right != null)))
                throw new InvalidDataException("Invalid review dependency");
        }
    }
}

[JsonSourceGenerationOptions(
    PropertyNamingPolicy = JsonKnownNamingPolicy.SnakeCaseLower,
    RespectNullableAnnotations = true,
    RespectRequiredConstructorParameters = true,
    UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow)]
[JsonSerializable(typeof(TimelineReview))]
internal partial class TimelineReviewJson : JsonSerializerContext;
