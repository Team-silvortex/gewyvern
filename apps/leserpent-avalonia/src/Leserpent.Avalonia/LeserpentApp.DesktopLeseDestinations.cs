using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Threading;

internal sealed class DesktopLeseDestinations
{
    private const string UnknownConnection = "Unknown desktop sample connection.";
    private readonly IClassicDesktopStyleApplicationLifetime desktop;
    private readonly DesktopLocalization locale;
    private readonly RemoteClientOptions options;
    private readonly RemoteFeedState feed;
    private RemoteMainWindow? daemon;
    private DesktopConnectionWindow? manager;

    internal DesktopLeseDestinations(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopLocalization locale,
        string root,
        RemoteTopologySnapshot snapshot, bool local)
    {
        if (snapshot.IsStale)
            throw new ArgumentException("Expected a current sample topology.", nameof(snapshot));
        this.desktop = desktop;
        this.locale = locale;
        var directory = Directory.CreateDirectory(Path.Combine(root, local ? "local" : "remote")).FullName;
        options = RemoteClientOptions.Create(
            local ? "https://local.example:9443" : "https://sample.example:9443",
            LeserpentApp.CreateRemoteVerificationCertificate(directory),
            new string('r', 32),
            Path.Combine(directory, "snapshot.json"));
        Connection = DesktopDaemonConnection.FromProfile(new DesktopConnectionProfile
        {
            SchemaVersion = 1,
            Endpoint = options.Endpoint.ToString(),
            CertificateAuthorityPath = options.CertificateAuthorityPath,
        });
        feed = new RemoteFeedStateMachine().Accept(
            new RemoteEvent.Snapshot(snapshot.Revision, null, snapshot.Runtimes));
    }

    internal DesktopDaemonConnection Connection { get; }
    internal bool Owns(RemoteMainWindow window) => daemon == window;
    internal bool DeferRuntime { get; set; }
    internal bool CloseAfterRequest { get; set; }

    internal string? OpenDaemon(DesktopDaemonConnection connection)
    {
        if (connection != Connection) return UnknownConnection;
        ShowDaemon();
        return null;
    }

    internal string? OpenRuntime(
        DesktopDaemonConnection connection, RemoteRuntimeProjection runtime, ulong revision)
    {
        if (connection != Connection) return UnknownConnection;
        var window = ShowDaemon();
        var error = window.RequestRuntimeWorkspace(runtime.Id, revision);
        if (CloseAfterRequest)
            Dispatcher.UIThread.Post(window.Close, DispatcherPriority.Send);
        return error;
    }

    private RemoteMainWindow ShowDaemon()
    {
        if (daemon is null)
        {
            daemon = new RemoteMainWindow(options, RemoteTokenSource.PlatformStore,
                localization: locale, startRemoteClients: false);
            if (desktop.Args is ["--verify-desktop-lese", "--review", _] or ["--verify-desktop-lese", "--stdio"])
                daemon.EnableProductSample();
            daemon.Closed += (_, _) => daemon = null;
        }
        // Withhold the snapshot, not the request: the real coordinator owns the wait.
        var window = daemon;
        window.ApplyLeseFeed(DeferRuntime ? RemoteFeedState.Initial : feed);
        window.Show();
        window.Activate();
        return window;
    }

    internal void ResumeRuntime(RemoteMainWindow recipient, bool removed = false, bool advance = false)
    {
        // The synthetic reply belongs to the window that started the wait,
        // not whichever instance happens to be open when it is released.
        if (recipient != daemon || !desktop.Windows.Contains(recipient)) return;
        DeferRuntime = false;
        var next = removed ? feed with { Runtimes = [] } : feed;
        if (advance) next = next with
        {
            Revision = feed.Revision + 1,
            SnapshotGeneration = feed.SnapshotGeneration + 1,
            SnapshotRevision = feed.SnapshotRevision + 1,
        };
        recipient.ApplyLeseFeed(next);
    }

    internal void Manage(DesktopDaemonConnection connection)
    {
        if (connection != Connection) throw new InvalidOperationException(UnknownConnection);
        if (manager is null)
        {
            const string unavailable = "Offline desktop sample.";
            manager = new DesktopConnectionWindow(Connection.Profile, null,
                _ => unavailable, (_, _) => Task.FromResult<string?>(unavailable), locale);
            ((Control)manager.Content!).IsEnabled = false;
            manager.Closed += (_, _) => manager = null;
        }
        manager.Show(desktop.MainWindow!);
        manager.Activate();
    }
}
