internal sealed partial class RemoteOrchestraWorkspaceWindow
{
    private OrchestraSample? productSample;

    private OrchestraSample ProductSample => productSample
        ?? throw new InvalidOperationException("No offline Orchestra sample is active.");

    internal void EnableLeseProductSample()
    {
        if (startLoading || client != null || lifetime.IsCancellationRequested || productSample != null)
            throw new InvalidOperationException("Expected a new offline Orchestra workspace.");
        productSample = new OrchestraSample();
        LeseProductRevision++;
    }

    internal string? LeseProductSampleOutcome => productSample == null ? null : selectedRun?.Outcome;
    internal int LeseProductSampleWrites => ProductSample.Writes;
    internal int LeseProductSampleReads => ProductSample.Reads;
    internal void LoseNextLeseProductReply() => ProductSample.LoseReply = true;

    internal void ProbeLeseProductEditAndRestore()
    {
        _ = ProductSample;
        var original = runtimeFilterBox.Text;
        runtimeFilterBox.Text = original == "edited" ? "other" : "edited";
        runtimeFilterBox.Text = original;
    }

    // Per-window authority for the explicit offline fixture. The UI owns its
    // own selection: changing this history cannot mutate an issued projection.
    private sealed class OrchestraSample
    {
        private readonly Dictionary<string, List<RemoteOrchestraRun>> history = new(StringComparer.Ordinal);
        internal int Reads { get; private set; }
        internal int Writes { get; private set; }
        internal bool LoseReply { get; set; }

        private List<RemoteOrchestraRun> Runs(string id)
        {
            if (history.TryGetValue(id, out var rows)) return rows;
            var initial = SampleTerminalRun(id, SampleCatalog(id, 7).Plans.Single());
            initial.RunId = $"orun-sample-start-{history.Count}";
            return history[id] = [initial];
        }

        internal async Task<RemoteOrchestraHistoryPage> HistoryAsync(
            string? id, uint offset, CancellationToken token)
        {
            Reads++;
            await Task.Yield();
            token.ThrowIfCancellationRequested();
            IEnumerable<RemoteOrchestraRun> rows = id == null
                ? history.Values.SelectMany(group => group) : Runs(id);
            var page = rows.Skip((int)offset).Take(RemoteOrchestraClient.DefaultPageSize + 1).ToList();
            var more = page.Count > RemoteOrchestraClient.DefaultPageSize;
            if (more) page.RemoveAt(page.Count - 1);
            return new() { Runs = page, Events = [], NextOffset = more ? offset + (uint)page.Count : null };
        }

        internal async Task<RemoteOrchestraPlanCatalog> CatalogAsync(string id, CancellationToken token)
        {
            Reads++;
            await Task.Yield();
            token.ThrowIfCancellationRequested();
            return SampleCatalog(id, 7);
        }

        internal RemoteOrchestraHistoryPage Events()
        {
            Reads++;
            return new() { Runs = [], Events = [] };
        }

        internal Task<RemoteOrchestraRunReceipt> Queue(
            string id, RemoteOrchestraPlan plan, RemoteOrchestraRun? source)
        {
            var rows = Runs(id);
            var command = $"sample-{++Writes}";
            var run = new RemoteOrchestraRun
            {
                RunId = $"orun-{command}", RuntimeId = id, RequestId = command,
                PlanId = plan.PlanId, PlanRevision = plan.Revision, Outcome = "queued",
                RetriedFromRunId = source?.RunId, Attempt = checked((source?.Attempt ?? 0u) + 1u),
                ExecutedAt = "2026-08-26T08:01:00Z", Steps = [],
            };
            rows.Insert(0, run);
            if (rows.Count > RemoteOrchestraClient.DefaultPageSize) rows.RemoveAt(rows.Count - 1);
            return Task.FromResult(Reply(new RemoteOrchestraRunReceipt
            {
                CommandId = command, Operation = source == null ? "run" : "retry", Run = run,
            }));
        }

        internal Task<RemoteOrchestraRunReceipt> Cancel(RemoteOrchestraRun source)
        {
            var rows = Runs(source.RuntimeId);
            var index = rows.FindIndex(row => row.RunId == source.RunId && row.Outcome == "queued");
            if (index < 0) throw new RemoteOrchestraException("not_queued", "Sample run is no longer queued.");
            var run = new RemoteOrchestraRun
            {
                RunId = source.RunId, RuntimeId = source.RuntimeId, RequestId = source.RequestId,
                PlanId = source.PlanId, PlanRevision = source.PlanRevision, Outcome = "cancelled",
                Attempt = source.Attempt, RetriedFromRunId = source.RetriedFromRunId,
                ExecutedAt = source.ExecutedAt, CompletedAt = "2026-08-26T08:02:00Z", Steps = [],
            };
            rows[index] = run;
            return Task.FromResult(Reply(new RemoteOrchestraRunReceipt
            {
                CommandId = $"sample-{++Writes}", Operation = "cancel", Run = run,
            }));
        }

        internal RemoteOrchestraDeleteReceipt Delete(string id)
        {
            var rows = Runs(id);
            var count = rows.Count;
            rows.Clear();
            return Reply(new RemoteOrchestraDeleteReceipt
            {
                CommandId = $"sample-{++Writes}", OperationGeneration = (ulong)Writes, RuntimeIds = [id],
                DeletedRuntimeCount = 1, DeletedRunCount = (ulong)count, CommittedAtUnixMs = 1_700_000_000_000,
            });
        }

        private T Reply<T>(T receipt)
        {
            if (!LoseReply) return receipt;
            LoseReply = false;
            throw new IOException("Sample reply lost after commit.");
        }
    }
}
