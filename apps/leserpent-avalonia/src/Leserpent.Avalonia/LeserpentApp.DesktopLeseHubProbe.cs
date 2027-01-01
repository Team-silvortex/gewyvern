using System.Text.Json;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.Threading;

internal sealed partial class LeserpentApp
{
    private sealed class HubAccountFixture : ISilvortexAccountActions
    {
        public SilvortexAccountSnapshot Snapshot { get; private set; } =
            new(SilvortexAccountPhase.Disabled, "", Status: SilvortexAccountStatus.VerificationDisabled);
        public event Action<SilvortexAccountSnapshot>? SnapshotChanged;
        public List<string> Requests { get; } = [];
        public void BeginRestore() { }

        internal void Present(SilvortexAccountPhase phase = SilvortexAccountPhase.SignedOut,
            SilvortexAccountStatus status = SilvortexAccountStatus.SignedOut)
        {
            Snapshot = new(phase, "", DisplayName: "fixture-private", Status: status);
            SnapshotChanged?.Invoke(Snapshot);
        }

        public Task SignInAsync()
        {
            Requests.Add("account-sign-in");
            Present(SilvortexAccountPhase.Working, SilvortexAccountStatus.AwaitingCallback);
            return Task.CompletedTask;
        }

        public void CancelSignIn()
        {
            Requests.Add("account-cancel-sign-in");
            Present();
        }

        public Task SignOutAsync()
        {
            Requests.Add("account-sign-out");
            Present();
            return Task.CompletedTask;
        }
    }

    private static async Task ExerciseDesktopLeseHubActionsAsync(IClassicDesktopStyleApplicationLifetime desktop,
        string examples, TimelineReviewStore reviews, HashSet<string> baseline)
    {
        if (desktop.Args is not ["--verify-desktop-lese", "--review", _]
            || desktop.MainWindow is not HubWindow { IsVisible: false } original
            || desktop.Windows.Any(window => window.IsVisible))
            throw new InvalidDataException("Hub verification requires the isolated review desktop");

        static void Check(bool ok, string what)
        {
            if (!ok) throw new InvalidDataException($"Desktop Lese Hub verification failed: {what}");
        }
        static void Native(Window window) =>
            Check(window.IsVisible && window.TryGetPlatformHandle() is { } surface && surface.Handle != IntPtr.Zero,
                window.GetType().Name);

        var locale = DesktopLocalization.ForVerification();
        var account = new HubAccountFixture();
        var peer = new DesktopDaemonConnection
        {
            DaemonId = "fixture-peer", DisplayName = "Amber",
            Profile = new() { SchemaVersion = 1, Endpoint = "fixture.invalid" },
        };
        var snapshot = new RemoteTopologySnapshot(1, new[] { "first", "second", "unavailable" }.Select((id, index) =>
            new RemoteRuntimeProjection
            {
                Id = "fixture-instance-" + id, Name = id, Revision = index == 2 ? 0UL : 7UL,
                RefreshStatus = RefreshStatus.Ready, Tags = new RuntimeTags { Environment = "sample" },
                Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
            }).ToArray(), Health: new RemoteHealth("ready", true, 1, null));
        var held = new TaskCompletionSource<RemoteTopologySnapshot>(TaskCreationOptions.RunContinuationsAsynchronously);
        var localLoads = 0;
        var peerLoads = 0;
        var unexpected = 0;
        InvalidOperationException Unexpected()
        {
            unexpected++;
            return new InvalidOperationException("Unexpected operation beyond the manual form");
        }
        BootstrapAuthorityOption[] choices = [new("fixture-peer", "Amber", "fixture.invalid", false)];
        var sample = new ProductFormFixture(Unexpected);
        var shutdown = desktop.ShutdownMode;
        var hub = new HubWindow([peer], true, null,
            () => throw Unexpected(), _ => throw Unexpected(),
            (_, _) => throw Unexpected(), (_, _, _) => throw Unexpected(),
            _ => { localLoads++; return Task.FromResult(snapshot); },
            (_, token) => ++peerLoads == 2 ? held.Task.WaitAsync(token) : Task.FromResult(snapshot),
            () => new BootstrapDeploymentWindow(choices, new(
                sample.BootstrapAsync, (_, _, _, _) => throw Unexpected(),
                (_, _, _, _) => throw Unexpected(), (_, _, _) => throw Unexpected()), locale).Show(desktop.MainWindow!),
            () => new DaemonRetirementWindow(choices, new(sample.RetireDaemonAsync), locale)
                .Show(desktop.MainWindow!),
            () => new GewyvernProvisioningWindow(choices, new(sample.ProvisionAsync), locale)
                .Show(desktop.MainWindow!),
            () => new GewyvernRetirementWindow(choices, new(sample.RetireRuntimeAsync), locale)
                .Show(desktop.MainWindow!),
            () => new DesktopConnectionWindow(null, null, _ => throw Unexpected(), (_, _) => throw Unexpected(), locale)
                .Show(desktop.MainWindow!),
            _ => throw Unexpected(), () => throw Unexpected(), () => throw Unexpected(), locale, account,
            captureReader: (_, _, _, _, _) => throw Unexpected(), reviews: reviews)
        { ProductFormSample = true };
        try
        {
            desktop.ShutdownMode = ShutdownMode.OnExplicitShutdown;
            desktop.MainWindow = hub;
            hub.Show();
            await hub.AwaitStartupTopologyAsync();
            hub.FreezeLeseSamples();
            await Dispatcher.Yield(DispatcherPriority.Background);
            Native(hub);
            using var session = new DesktopLeseSession(desktop, hub);
            var result = session.Start();
            var applied = 0;
            var requested = 0;
            var human = 0;
            var wizardCount = 0;
            var refreshCount = 0;
            var exercised = new HashSet<string>(StringComparer.Ordinal);
            var timeout = TimeSpan.FromSeconds(10);

            async Task Send(string? call, string action, string expected, bool? accept = null, Action? change = null)
            {
                var before = result.NextRequestId;
                var request = call == null ? new DesktopLeseRequest(1, before, Observe: true)
                    : new DesktopLeseRequest(1, before, "fn main() = " + call);
                var frame = JsonSerializer.SerializeToUtf8Bytes(request, DesktopLeseJson.Default.DesktopLeseRequest);
                var opened = new TaskCompletionSource<Window>(TaskCreationOptions.RunContinuationsAsynchronously);
                using var listener = accept == null ? null :
                    Window.WindowOpenedEvent.AddClassHandler<DesktopLeseConsent>((window, _) =>
                        opened.TrySetResult(window), RoutingStrategies.Direct | RoutingStrategies.Bubble, handledEventsToo: true);
                var pending = session.StepAsync(frame, CancellationToken.None);
                if (accept is { } answer)
                {
                    await Task.WhenAny(pending, opened.Task).WaitAsync(timeout);
                    await Dispatcher.Yield(DispatcherPriority.Background);
                    Check(!pending.IsCompleted && opened.Task.IsCompletedSuccessfully, "missing consent: " + action);
                    var modal = await opened.Task;
                    Native(modal);
                    Check(modal.Owner == hub && desktop.MainWindow == hub, "wrong consent owner");
                    change?.Invoke();
                    Check(DesktopLeseConsent.RespondForProbe(hub, action, answer), "consent response: " + action);
                }
                result = await pending.WaitAsync(timeout);
                Console.WriteLine($"desktop lese hub step action={result.Action} status={result.Status} window={result.Window}");
                Check(result.RequestId == before && result.NextRequestId != before
                    && result.Status == expected && result.Action == action, call ?? "observe");
                var json = JsonSerializer.Serialize(result, DesktopLeseJson.Default.DesktopLeseReceipt);
                Check(!json.Contains("fixture-private") && !json.Contains("fixture-peer")
                    && !json.Contains("fixture.invalid") && !json.Contains("Amber"), "non-opaque receipt");
            }

            Task Observe() => Send(null, "", "observed");
            async Task Step(string call, string action)
            {
                var accountAction = action.StartsWith("account-", StringComparison.Ordinal);
                var confirm = accountAction || action == "hub-close";
                var refreshAction = action is "hub-refresh" or "hub-refresh-all";
                var clicks = account.Requests.Count;
                await Send(call, action, accountAction || refreshAction ? "requested" : "applied", confirm ? true : null);
                Check(exercised.Add(result.Action), "duplicate positive action");
                if (result.Status == "requested") requested++;
                else applied++;
                if (confirm) human++;
                if (accountAction)
                    Check(account.Requests.Count == clicks + 1 && account.Requests[^1] == action, "account click");
                else if (refreshAction) refreshCount++;
                else if (action == "hub-close")
                    Check(!hub.IsVisible && !desktop.Windows.Contains(hub), "Hub still open");
                else
                {
                    var wizard = desktop.Windows.Single(window => window.Owner == hub && window.IsVisible);
                    Native(wizard);
                    Check(result.Window == "blocked" && wizard.Owner == hub && unexpected == 0
                        && result.Destination is { Kind: "manual-wizard", State: "open", Target.Length: 33 }
                        && result.Destination == hub.LeseWizardDestination(desktop),
                        "manual form not observed");
                    wizardCount++;
                    Console.WriteLine($"desktop lese hub wizard action={action} window={wizard.GetType().Name}");
                    await Send("hub.refresh_all()", "", "disabled");
                    wizard.Close();
                    await Observe();
                    Check(result is { Window: "hub", Destination: null } && hub.LeseWizardDestination(desktop) == null,
                        "form still active");
                }
            }

            Check(result is { Window: "hub", Advanced: false, Cards.Length: 2 }
                && localLoads == 1 && peerLoads == 1, "startup");
            var reviewActions = await SavedEvidenceWindow.VerifyLeseProgressAsync(hub, session, examples);
            result = session.Start();
            await Send("hub.retire_daemon()", "hub-retire-daemon", "disabled");
            await Send("hub.provision_runtime()", "hub-provision-runtime", "disabled");
            await Send("hub.retire_runtime()", "hub-retire-runtime", "disabled");
            await Step("hub.add_daemon()", "hub-add-daemon");
            await Step("hub.deploy_daemon()", "hub-deploy-daemon");
            await Send("hub.advanced()", "hub-advanced", "applied");
            await Step("hub.retire_daemon()", "hub-retire-daemon");
            await Step("hub.provision_runtime()", "hub-provision-runtime");
            await Step("hub.retire_runtime()", "hub-retire-runtime");
            result = await sample.VerifyAsync(desktop, hub, session, result);

            await Send("hub.refresh()", "hub-refresh", "disabled");
            await Send("hub.filter_set(text: \"Amber\")", "hub-filter-set", "applied");
            Check(result.Cards is [{ Local: false }], "unambiguous card");
            await Send("hub.request_close()", "hub-close", "disabled");
            hub.ReplaceLeseSample(false);
            await Send("hub.refresh()", "hub-refresh", "stale");
            await Step("hub.refresh()", "hub-refresh");
            Check(result.Cards is [{ Phase: "loading" }] && localLoads == 1 && peerLoads == 2, "held refresh");
            await Send("hub.refresh()", "hub-refresh", "disabled");
            var refresh = hub.LeseSingleRefresh?.Button ?? throw new InvalidDataException("Missing refresh button");
            var resumed = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
            void OnResume(object? sender, AvaloniaPropertyChangedEventArgs change)
            {
                if (change.Property == Button.IsEnabledProperty && refresh.IsEnabled) resumed.TrySetResult();
            }
            Check(!refresh.IsEnabled, "busy button still enabled");
            refresh.PropertyChanged += OnResume;
            try
            {
                held.SetException(new TimeoutException("Synthetic fixture timeout"));
                await resumed.Task.WaitAsync(timeout);
            }
            finally { refresh.PropertyChanged -= OnResume; }
            await Observe();
            Check(result.Cards is [{ Phase: "retained" }], "requested refresh is not a live result");
            await Step("hub.refresh_all()", "hub-refresh-all");
            await hub.AwaitStartupTopologyAsync();
            await Observe();
            Check(peerLoads == 3 && localLoads == 2 && hub.LiveTopologyCount == 2, "refresh-all readback");
            await Send("hub.filter_clear()", "hub-filter-clear", "applied");

            await Send("account.request_sign_in()", "account-sign-in", "disabled");
            account.Present();
            await Dispatcher.Yield(DispatcherPriority.Background);
            await Observe();
            await Send("account.request_sign_out()", "account-sign-out", "disabled");
            await Send("account.request_sign_in()", "account-sign-in", "cancelled", false);
            await Send("account.request_sign_in()", "account-sign-in", "stale", true, () =>
            {
                account.Present(SilvortexAccountPhase.Working, SilvortexAccountStatus.Restoring);
                account.Present();
            });
            Check(account.Requests.Count == 0, "declined or replaced account dispatch");
            await Step("account.request_sign_in()", "account-sign-in");
            await Send("account.request_sign_in()", "account-sign-in", "disabled");
            await Step("account.request_cancel_sign_in()", "account-cancel-sign-in");
            await Send("account.request_cancel_sign_in()", "account-cancel-sign-in", "disabled");
            account.Present(SilvortexAccountPhase.SignedIn, SilvortexAccountStatus.Authenticated);
            await Dispatcher.Yield(DispatcherPriority.Background);
            await Observe();
            await Step("account.request_sign_out()", "account-sign-out");
            await Send("hub.request_close()", "hub-close", "cancelled", false);
            Check(hub.IsVisible && account.Requests.Count == 3, "declined close or extra account click");
            var vetoed = false;
            void Veto(object? sender, WindowClosingEventArgs args) => args.Cancel = vetoed = true;
            hub.Closing += Veto;
            try { await Send("hub.request_close()", "hub-close", "closing", true); }
            finally { hub.Closing -= Veto; }
            Check(vetoed && hub.IsVisible, "vetoed close reported as exit");
            await Observe();
            await Step("hub.request_close()", "hub-close");
            Check(exercised.Count == 11 && applied == 6 && requested == 5 && human == 4
                && wizardCount == 5 && refreshCount == 2 && unexpected == 0, "action coverage");
            Console.WriteLine($"desktop lese hub valid: actions={exercised.Count} applied={applied} requested={requested} " +
                $"human={human} wizard_open={wizardCount} refresh_requested={refreshCount} " +
                $"account_requested={account.Requests.Count} unexpected={unexpected}");
            var all = baseline.Union(reviewActions).Union(exercised).ToHashSet(StringComparer.Ordinal);
            var delivered = baseline.Count + reviewActions.Count + applied;
            // The key editor was opened, not saved. Only count it after the
            // separate probe has verified a real dialog and an explicit cancel.
            Check(all.Add("review-set-key") && all.Count == 83 && delivered + requested + 1 == all.Count,
                "missing or double-counted action");
            Console.WriteLine($"desktop lese coverage valid: actions={all.Count} applied={delivered} " +
                $"requested={requested} key_dialog_cancelled=1 ids={string.Join(',', all.Order(StringComparer.Ordinal))}");
        }
        finally
        {
            desktop.MainWindow = original;
            try
            {
                held.TrySetCanceled();
                if (hub.IsVisible) hub.Close();
            }
            finally { desktop.ShutdownMode = shutdown; }
        }
    }
}
