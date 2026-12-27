internal delegate Task<RemoteCaptureSide> HubCaptureReader(
    string daemonId, RemoteTopologySnapshot snapshot, string runtimeId, ulong revision,
    CancellationToken cancellationToken);

internal sealed record HubCaptureGroup(
    string DaemonId, string Label, IReadOnlyList<RemoteRuntimeProjection> Runtimes,
    Func<string, ulong, CancellationToken, Task<RemoteCaptureSide>> Read)
{
    public override string ToString() => Label;

    // Build options only for the selected daemon, not the entire fleet.
    public HubCaptureChoice[] Choices() => Runtimes.Where(item => item.Revision > 0)
        .Select(item => new HubCaptureChoice(this, item.Id, item.Revision)).ToArray();
}

internal sealed record HubCaptureChoice(HubCaptureGroup Group, string RuntimeId, ulong Revision)
{
    public override string ToString() => $"{RuntimeId}@{Revision}";
    public Task<RemoteCaptureSide> Read(CancellationToken lifetime) =>
        Group.Read(RuntimeId, Revision, lifetime);
}

// Only the Hub that loaded a live topology owns its transport. No token,
// session handle or cached snapshot is passed to the comparison process.
internal sealed class HubEvidenceSessions : IDisposable
{
    private sealed record Entry(
        RemoteTopologySnapshot Snapshot, RemoteTopologyClient Client, Func<bool> StillRegistered);

    private readonly Dictionary<string, Entry> live = new(StringComparer.Ordinal);
    private bool disposed;

    public void Forget(string id)
    {
        if (live.Remove(id, out var previous)) previous.Client.Dispose();
    }

    public void Remember(string id, RemoteTopologySnapshot snapshot, RemoteTopologyClient client,
        Func<bool> stillRegistered)
    {
        ObjectDisposedException.ThrowIf(disposed, this);
        Forget(id);
        live.Add(id, new(snapshot, client, stillRegistered));
    }

    public async Task<RemoteCaptureSide> ReadAsync(
        string id, RemoteTopologySnapshot snapshot, string runtimeId, ulong revision,
        CancellationToken cancellationToken)
    {
        RemoteCaptureSide Changed() => new(runtimeId, revision, null, "session_changed");
        if (!live.TryGetValue(id, out var entry) || !ReferenceEquals(snapshot, entry.Snapshot)
            || !entry.StillRegistered())
            return Changed();
        var result = await entry.Client.ReadCaptureAsync(runtimeId, revision, cancellationToken);
        return live.TryGetValue(id, out var current) && ReferenceEquals(entry, current)
            && current.StillRegistered() ? result : Changed();
    }

    public void Dispose()
    {
        disposed = true;
        foreach (var entry in live.Values) entry.Client.Dispose();
        live.Clear();
    }
}
