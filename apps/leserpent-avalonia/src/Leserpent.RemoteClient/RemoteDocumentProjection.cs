public static class RemoteDocumentProjection
{
    public const int MaxFilterLength = RemoteRuntimeSearch.MaxFilterLength;

    public static string DisplayIdentity(RemoteRuntimeProjection runtime) =>
        $"[{runtime.Id}] {Safe(runtime.Name, 256)}";

    public static string RuntimeCardId(string runtimeId) =>
        NodePrefix("runtime", "r", runtimeId, ":capabilities-refresh".Length);
    internal static string WorkspaceId(string runtimeId) =>
        NodePrefix("workspace", "w", runtimeId, ":capabilities:extension:2147483647".Length);

    // In the short namespace, read exactly N characters after the length before any child suffix.
    private static string NodePrefix(string scope, string marker, string id, int reserve)
    {
        var prefix = id.Contains(':')
            ? FormattableString.Invariant($"{marker}:{id.Length}:{id}")
            : $"{scope}:{id}";
        return BoundedNodeId(prefix, reserve);
    }

    // Only the renderer's local key is bounded. Neither display nor action
    // routing may substitute this key for the authority's complete RuntimeId.
    internal static string BoundedNodeId(string key, int reserve = 0) => key.Length + reserve <= 128
        ? key
        : "node:" + Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(
            System.Text.Encoding.UTF8.GetBytes(key)));

    public static RemoteDocumentView Project(RemoteFeedState state, string? filter = null)
    {
        var normalizedFilter = RemoteRuntimeSearch.Normalize(filter);
        var runtimes = normalizedFilter.Length == 0
            ? state.Runtimes
            : state.Runtimes.Where(runtime => RemoteRuntimeSearch.Matches(runtime, normalizedFilter))
                .ToArray();
        var filterNodes = normalizedFilter.Length == 0
            ? Array.Empty<UiNode>()
            :
            [
                TextNode(
                    "remote-filter-summary",
                    UiNodeKind.Text,
                    "remote.filter.summary",
                    $"Showing {runtimes.Count} of {state.Runtimes.Count} runtimes"),
                .. runtimes.Count == 0
                    ?
                    [
                        TextNode(
                            "remote-filter-empty",
                            UiNodeKind.Text,
                            "remote.filter.empty",
                            "No runtimes match the current filter"),
                    ]
                    : Array.Empty<UiNode>(),
            ];
        var document = new UiDocument
        {
            SchemaVersion = 1,
            Revision = state.Revision ?? 0,
            Root = new UiNode
            {
                Id = "remote-fleet",
                Kind = UiNodeKind.Column,
                Accessibility = Accessibility("remote.fleet", "Remote runtime fleet"),
                Children =
                [
                    TextNode("remote-title", UiNodeKind.Heading, "remote.title", "Remote runtimes"),
                    TextNode("remote-state", UiNodeKind.Text, "remote.state", Safe(state.Detail)),
                    .. filterNodes,
                    .. runtimes.Select(RuntimeCard),
                ],
            },
        };
        return new RemoteDocumentView(document, runtimes.Count, state.Runtimes.Count);
    }

    public static void VerifyFilterContract()
    {
        RemoteRuntimeSearch.VerifyContract();
        var state = new RemoteFeedState(
            RemoteFeedPhase.Live,
            9,
            new[]
            {
                Runtime("runtime-a", "Payments API", "production", RefreshStatus.Ready),
                Runtime("runtime-b", "Queue Worker", "staging", RefreshStatus.Failed),
            },
            0,
            false,
            "Live at revision 9");
        RequireSingle(Project(state, "payments"), "runtime-a", "name filter");
        RequireSingle(Project(state, "RUNTIME-B"), "runtime-b", "ID filter");
        RequireSingle(Project(state, "PRODUCTION"), "runtime-a", "tag filter");
        RequireSingle(Project(state, "failed"), "runtime-b", "status filter");
        RequireSingle(Project(state, "prod\0uction"), "runtime-a", "sanitized filter");

        var all = Project(state, "  ");
        if (all.VisibleRuntimeCount != 2 || all.TotalRuntimeCount != 2)
        {
            throw new InvalidDataException("empty runtime filter did not restore all runtimes");
        }
        if (all.Document.Root.Children
            .Where(node => node.Kind == UiNodeKind.RuntimeCard)
            .Any(card => card.Children.All(node =>
                node.Action?.Kind != ActionKind.RuntimeCapabilitiesRefresh)))
        {
            throw new InvalidDataException(
                "runtime card omitted the capability discovery action");
        }
        var empty = Project(state, "does-not-exist");
        if (empty.VisibleRuntimeCount != 0
            || empty.Document.Root.Children.All(node => node.Id != "remote-filter-empty"))
        {
            throw new InvalidDataException("runtime filter did not expose its empty state");
        }

        string[] ids = ["team", "team:name", "team:", "team::name", "team:refresh", "r:9:team:name",
            new string('a', 128), new string('a', 127) + "b", new string(':', 128)];
        var sameName = Project(state with
        {
            Runtimes = ids.Select(id => Runtime(id, "Payments", "staging", RefreshStatus.Ready)).ToArray(),
        }).Document;
        new SemanticRenderer().Mount(sameName);
        foreach (var id in ids)
        {
            var card = sameName.Root.Children.Single(node => node.Id == RuntimeCardId(id));
            if (card.Kind != UiNodeKind.RuntimeCard || card.RuntimeId != id
                || card.Accessibility.Label?.Fallback != $"Runtime [{id}] Payments"
                || card.Children.Any(node => node.Action != null && node.Action.RuntimeId != id)
                || id == "team" && (card.Id != "runtime:team"
                    || card.Children.All(node => node.Id != "runtime:team:refresh")))
                throw new InvalidDataException("same-name runtime card lost its identity");
        }
    }

    private static void RequireSingle(
        RemoteDocumentView view,
        string expectedRuntimeId,
        string caseName)
    {
        var cards = view.Document.Root.Children
            .Where(node => node.Kind == UiNodeKind.RuntimeCard)
            .ToArray();
        if (view.VisibleRuntimeCount != 1
            || view.TotalRuntimeCount != 2
            || cards is not [{ RuntimeId: var runtimeId }]
            || runtimeId != expectedRuntimeId)
        {
            throw new InvalidDataException($"{caseName} did not select the expected runtime");
        }
    }

    private static RemoteRuntimeProjection Runtime(
        string id,
        string name,
        string environment,
        RefreshStatus refreshStatus) => new()
    {
        Id = id,
        Name = name,
        Revision = 9,
        RefreshStatus = refreshStatus,
        Tags = new RuntimeTags
        {
            Environment = environment,
        },
        Status = new RuntimeStatusSnapshot
        {
            StatusSource = "gewyvern",
        },
    };

    private static UiNode RuntimeCard(RemoteRuntimeProjection runtime)
    {
        var prefix = RuntimeCardId(runtime.Id);
        var identity = DisplayIdentity(runtime);
        var status = runtime.Status.StatusFetchError is { Length: > 0 } error
            ? $"Refresh failed: {error}"
            : $"{runtime.RefreshStatus} / source {runtime.Status.StatusSource}";
        var tags = new[]
        {
            runtime.Tags.Environment,
            runtime.Tags.Cluster,
            runtime.Tags.Role,
        }.Where(value => !string.IsNullOrWhiteSpace(value));
        var tagText = string.Join(" / ", tags);
        return new UiNode
        {
            Id = prefix,
            Kind = UiNodeKind.RuntimeCard,
            RuntimeId = runtime.Id,
            Accessibility = Accessibility("remote.runtime.card", $"Runtime {identity}"),
            Children =
            [
                TextNode(
                    $"{prefix}:name",
                    UiNodeKind.Heading,
                    "runtime.name",
                    Safe(runtime.Name)),
                TextNode(
                    $"{prefix}:status",
                    UiNodeKind.Text,
                    "runtime.status",
                    Safe(status)),
                TextNode(
                    $"{prefix}:revision",
                    UiNodeKind.Text,
                    "runtime.revision",
                    $"Revision {runtime.Revision} / refreshes {runtime.RefreshCount}"),
                TextNode(
                    $"{prefix}:tags",
                    UiNodeKind.Text,
                    "runtime.tags",
                    string.IsNullOrEmpty(tagText) ? "No deployment tags" : Safe(tagText)),
                new UiNode
                {
                    Id = $"{prefix}:inspect",
                    Kind = UiNodeKind.Action,
                    Text = new LocalizedText
                    {
                        Key = "runtime.inspect",
                        Fallback = "Inspect runtime",
                    },
                    Accessibility = new Accessibility
                    {
                        Label = new LocalizedText
                        {
                            Key = "runtime.inspect",
                            Fallback = $"Inspect runtime {identity}",
                        },
                        Description = new LocalizedText
                        {
                            Key = "runtime.inspect.description",
                            Fallback = "Open the read-only runtime workspace",
                        },
                    },
                    Action = new UiAction
                    {
                        Kind = ActionKind.RuntimeInspect,
                        RuntimeId = runtime.Id,
                    },
                    Children = [],
                },
                new UiNode
                {
                    Id = $"{prefix}:refresh",
                    Kind = UiNodeKind.Action,
                    Text = new LocalizedText
                    {
                        Key = "runtime.refresh",
                        Fallback = "Refresh runtime",
                    },
                    Accessibility = new Accessibility
                    {
                        Label = new LocalizedText
                        {
                            Key = "runtime.refresh",
                            Fallback = $"Refresh runtime {identity}",
                        },
                        Description = new LocalizedText
                        {
                            Key = "runtime.refresh.description",
                            Fallback = "Requires explicit confirmation before changing remote state",
                        },
                    },
                    Action = new UiAction
                    {
                        Kind = ActionKind.RuntimeRefresh,
                        RuntimeId = runtime.Id,
                    },
                    Children = [],
                },
                new UiNode
                {
                    Id = $"{prefix}:capabilities-refresh",
                    Kind = UiNodeKind.Action,
                    Text = new LocalizedText
                    {
                        Key = "runtime.capabilities.refresh",
                        Fallback = "Discover capabilities",
                    },
                    Accessibility = new Accessibility
                    {
                        Label = new LocalizedText
                        {
                            Key = "runtime.capabilities.refresh",
                            Fallback = $"Discover capabilities for {identity}",
                        },
                        Description = new LocalizedText
                        {
                            Key = "runtime.capabilities.refresh.description",
                            Fallback = "Requires explicit confirmation before querying the remote runtime",
                        },
                    },
                    Action = new UiAction
                    {
                        Kind = ActionKind.RuntimeCapabilitiesRefresh,
                        RuntimeId = runtime.Id,
                    },
                    Children = [],
                },
            ],
        };
    }

    private static UiNode TextNode(
        string id,
        UiNodeKind kind,
        string key,
        string fallback) => new()
    {
        Id = id,
        Kind = kind,
        Text = new LocalizedText { Key = key, Fallback = fallback },
        Accessibility = Accessibility(key, fallback),
        Children = [],
    };

    private static Accessibility Accessibility(string key, string fallback) => new()
    {
        Label = new LocalizedText { Key = key, Fallback = fallback },
    };

    private static string Safe(string value, int limit = 1024)
    {
        var sanitized = new string(value
            .Where(character => !char.IsControl(character))
            .Take(limit)
            .ToArray());
        return string.IsNullOrWhiteSpace(sanitized) ? "Unavailable" : sanitized;
    }
}

public sealed record RemoteDocumentView(
    UiDocument Document,
    int VisibleRuntimeCount,
    int TotalRuntimeCount);
