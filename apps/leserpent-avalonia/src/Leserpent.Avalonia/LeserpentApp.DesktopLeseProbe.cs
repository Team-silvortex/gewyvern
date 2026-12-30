using System.Security.Cryptography;
using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Threading;

internal sealed partial class LeserpentApp
{
    // Real desktop windows, synthetic input. Never start the normal Orchestra,
    // read the user's settings or resolve an actual download endpoint here.
    private static void ConfigureDesktopLeseVerification(IClassicDesktopStyleApplicationLifetime desktop,
        string? examples = null)
    {
        var finish = BeginWindowVerification(desktop);
        var root = Directory.CreateTempSubdirectory("leserpent-actions-").FullName;
        var prefs = new DesktopLanguagePreferenceStore(Path.Combine(root, "language.json"));
        prefs.Save("en");
        var packs = Path.Combine(root, "packs");
        var locale = DesktopLocalization.ForLanguagePackVerification(packs, preferenceStore: prefs);
        var snapshot = new RemoteTopologySnapshot(7, new[] { "blue", "green" }.Select(id =>
            new RemoteRuntimeProjection
            {
                Id = "runtime-" + id, Name = "Sample " + id, Revision = 7,
                RefreshStatus = RefreshStatus.Ready, Tags = new RuntimeTags { Environment = "sample" },
                Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
            }).ToArray(), Health: new RemoteHealth("ready", true, 1,
                new RemoteEffectQueueHealth(2, 1, 4, 0, 3, 4, 16, false)));
        var sources = new[]
        {
            new DesktopLanguagePackSource("demo-a", "Sample A", new Uri("https://a.example/"), "/sample/a"),
            new DesktopLanguagePackSource("demo-b", "Sample B", new Uri("https://b.example/"), "/sample/b"),
        };
        var downloads = 0;
        async Task<DesktopLanguagePackDownload> Download(
            DesktopLanguagePackSource source, string language, CancellationToken token)
        {
            await Task.Yield();
            token.ThrowIfCancellationRequested();
            if (source != sources[1] || language != "pt-BR")
                throw new InvalidDataException("Unexpected desktop sample selection");
            downloads++;
            var bytes = DesktopLanguagePackStore.OfficialVerificationPayload(language);
            return new(source.SourceId, language, DesktopLanguagePackStore.OfficialPackVersion,
                Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant(), bytes);
        }
        var local = snapshot with { Runtimes = [snapshot.Runtimes[0]] };
        var remote = snapshot with { Runtimes = [snapshot.Runtimes[1]] };
        var localTargets = new DesktopLeseDestinations(desktop, locale, root, local, local: true);
        var destinations = new DesktopLeseDestinations(desktop, locale, root, remote, local: false);
        var hub = new HubWindow([destinations.Connection], true, null,
            () => localTargets.OpenDaemon(localTargets.Connection), destinations.OpenDaemon,
            (runtime, revision) => localTargets.OpenRuntime(localTargets.Connection, runtime, revision),
            destinations.OpenRuntime,
            _ => Task.FromResult(local), (_, _) => Task.FromResult(remote),
            () => { }, () => { }, () => { }, () => { }, () => { }, destinations.Manage,
            () => DesktopApplicationLifecycle.ShowTutorial(desktop, locale),
            () => DesktopApplicationLifecycle.ShowLanguageSettings(desktop, locale, sources, Download),
            locale, SilvortexAccountSession.DisabledForVerification());
        desktop.MainWindow = hub;
        hub.Width = hub.MinWidth;
        hub.Height = hub.MinHeight;
        hub.Opened += (_, _) => Dispatcher.UIThread.Post(async () =>
        {
            try
            {
                await hub.AwaitStartupTopologyAsync();
                hub.FreezeLeseSamples();
                using var session = new DesktopLeseSession(desktop, hub);
                if (desktop.Args is ["--verify-desktop-lese", "--stdio"])
                {
                    // Same protocol as --desktop-lese, but with disposable preferences.
                    var sample = Path.Combine(root, "language-pt-BR.json");
                    await File.WriteAllBytesAsync(sample, DesktopLanguagePackStore.VerificationPayload("pt-BR"));
                    Console.Error.WriteLine($"Sample language pack: {sample}");
                    await session.RunAsync(Console.OpenStandardInput(), Console.OpenStandardOutput(), CancellationToken.None);
                }
                else
                {
                    await ExerciseDesktopLeseAsync(desktop, hub, session, prefs, packs, () => downloads,
                        localTargets, destinations, examples);
                }
                finish();
            }
            catch (Exception error)
            {
                ReportVerificationFailure(desktop, "desktop Lese", error);
            }
            finally
            {
                Directory.Delete(root, recursive: true);
            }
        }, DispatcherPriority.Background);
    }

    private static async Task ExerciseDesktopLeseAsync(
        IClassicDesktopStyleApplicationLifetime desktop, HubWindow hub, DesktopLeseSession session,
        DesktopLanguagePreferenceStore prefs, string packs, Func<int> downloads,
        DesktopLeseDestinations localTargets, DesktopLeseDestinations destinations, string? examples)
    {
        var applied = new HashSet<string>(StringComparer.Ordinal);
        var total = 0;
        static void Check(bool ok, string detail)
        {
            if (!ok) throw new InvalidDataException($"Lese readback failed: {detail}");
        }
        static void Native(Window window)
        {
            var surface = window.TryGetPlatformHandle();
            Check(window.IsVisible && surface != null && surface.Handle != IntPtr.Zero, window.GetType().Name);
            Console.WriteLine($"desktop lese window={window.GetType().Name} platform={surface?.HandleDescriptor}");
        }
        DesktopLanguageForm Language() => desktop.Windows.OfType<DesktopLanguageWindow>().Single().Form;
        bool Installed() => DesktopLocalization.ForLanguagePackVerification(packs).IsLanguagePackInstalled("pt-BR");
        var result = session.Start();
        DesktopLeseCard Local() => result.Cards.Single(c => c.Local);
        DesktopLeseCard Remote() => result.Cards.Single(c => !c.Local);
        void VerifyPublicView()
        {
            Check(result.Window == "hub" || !result.FilterFocused, "filter focus outside the Hub route");
            Check(result.Window == "tutorial" || result.Step == null, "lesson outside the tutorial route");
            Check(result.Window == "language" || result is { Selected: null, PackSource: null, PackSources.Length: 0,
                Installed: null, Busy: null }, "pack selection outside the language route");
            Check(result.Window == "rule" || result.Rule == null, "draft outside the rule route");
            Check(result.Window == "review" || result.Review == null, "answer outside the review route");
            Check(result.Window == "hub" || result.Cards.Length == 0, "cards outside the Hub route");
            var json = JsonSerializer.Serialize(result, DesktopLeseJson.Default.DesktopLeseReceipt);
            Check(!json.Contains(".example") && !json.Contains("runtime-green")
                && !json.Contains("runtime-blue") && !json.Contains("gui.find"), "opaque target and rule");
        }
        async Task Observe(string? previous = null, string? source = null)
        {
            var before = result.NextRequestId;
            var frame = JsonSerializer.SerializeToUtf8Bytes(new DesktopLeseRequest(1, previous ?? before, source, Observe: true),
                DesktopLeseJson.Default.DesktopLeseRequest);
            result = await session.StepAsync(frame, CancellationToken.None);
            Console.WriteLine($"desktop lese step={++total} action= status={result.Status} window={result.Window} " +
                $"target={result.Destination?.Kind} arrival={result.Destination?.State}");
            var expected = source != null ? "invalid" : previous == null ? "observed" : "stale";
            Check(result.Status == expected && result.Action == "" && result.RequestId == (previous ?? before)
                && result.NextRequestId != before, "independent observation");
            VerifyPublicView();
        }
        async Task Step(string call, string action, string status = "applied", string? old = null)
        {
            var before = result.NextRequestId;
            var frame = JsonSerializer.SerializeToUtf8Bytes(new DesktopLeseRequest(1, old ?? before,
                "fn main() = " + call), DesktopLeseJson.Default.DesktopLeseRequest);
            result = await session.StepAsync(frame, CancellationToken.None);
            total++;
            Console.WriteLine($"desktop lese step={total} action={result.Action} status={result.Status} " +
                $"window={result.Window} page={result.Step} rows={result.VisibleRows} language={result.Preference} " +
                $"rule={result.Rule?.Result} target={result.Destination?.Kind} arrival={result.Destination?.State}");
            VerifyPublicView();
            Check(result.NextRequestId != before && result.RequestId == (old ?? before), "request correlation");
            Check(result.Status == status && result.Action == action, call);
            if (status == "applied") applied.Add(result.Action);
        }
        async Task RejectFrame(string json)
        {
            var before = result.NextRequestId;
            result = await session.StepAsync(System.Text.Encoding.UTF8.GetBytes(json), CancellationToken.None);
            total++;
            Console.WriteLine($"desktop lese step={total} action={result.Action} status={result.Status} window={result.Window}");
            Check(result is { Status: "invalid", RequestId: "", Action: "", Window: "hub", Advanced: false }
                && result.NextRequestId != before, "invalid envelope");
        }

        Native(hub);
        Check(result.VisibleRows == 2 && !result.Advanced,
            $"initial view rows={result.VisibleRows} advanced={result.Advanced}");
        await RejectFrame("""{"schema_version":1,"request_id":"invalid","source":"fn main() = hub.advanced()"}""");
        await RejectFrame($$"""{"schema_version":1,"request_id":"{{result.NextRequestId}}","source":"fn main() = hub.advanced()","source":"fn main() = hub.advanced()"}""");
        await Step("hub.filter_focus()", "hub-filter-focus");
        Check(result.FilterFocused, "filter focus");
        await Step("hub.filter_set(text: \"green\")", "hub-filter-set");
        Check(result.VisibleRows == 1 && result.FilterLength == 5, "matched filter");
        await Step("hub.filter_set(text: \"not-found\")", "hub-filter-set");
        Check(result.VisibleRows == 0, "empty filter");
        await Step("hub.filter_clear()", "hub-filter-clear");
        Check(result.VisibleRows == 2 && result.FilterLength == 0 && result.FilterFocused, "clear filter");
        await Step("hub.filter_clear()", "hub-filter-clear", "disabled");
        await Step("hub.filter_set(text: \"  \")", "hub-filter-set");
        Check(result.FilterLength == 2 && result.VisibleRows == 2, "whitespace filter");
        await Step("hub.filter_clear()", "hub-filter-clear");
        await Step("bind(x: tutorial.next(), body: language.apply())", "", "denied");
        await Step("tutorial.select(step: \"1\")", "", "compile_error");
        var consumed = result.NextRequestId;
        await Step("hub.advanced()", "hub-advanced");
        Check(result.Advanced, "expanded");
        await Step("hub.advanced()", "", "stale", consumed);
        Check(result.Advanced, "duplicate request");
        await Step("hub.advanced()", "hub-advanced");
        Check(!result.Advanced, "collapsed");
        await Step("tutorial.next()", "tutorial-next", "disabled");
        await Step("hub.open_tutorial()", "hub-open-tutorial");
        var tutorial = desktop.Windows.OfType<DesktopTutorialWindow>().Single();
        Native(tutorial);
        var first = tutorial.Lesson.CurrentStepButton;
        Check(result.Step == 1, "opening lesson");
        await Step("tutorial.previous()", "tutorial-previous", "disabled");
        foreach (var page in new[] { 2, 5, 1, 3 })
        {
            await Step(FormattableString.Invariant($"tutorial.select(step: {page})"), "tutorial-select");
            Check(result.Step == page && tutorial.Lesson.CurrentStepButton.IsFocused, "lesson selection and focus");
        }
        Check(first.Focus(), "independent reading cursor");
        await Step("tutorial.next()", "tutorial-next");
        Check(result.Step == 4 && first.IsFocused, "lesson next preserves separate focus");
        tutorial.Lesson.FocusStep();
        await Step("tutorial.previous()", "tutorial-previous");
        Check(result.Step == 3 && tutorial.Lesson.CurrentStepButton.IsFocused, "lesson previous and focus");
        await Step("tutorial.select(step: 7)", "", "invalid_argument");
        Check(result.Step == 3, "invalid step");
        await Step("tutorial.close()", "tutorial-close");
        Check(result.Step == null && result.Window == "hub", "lesson close");
        await Step("hub.open_tutorial()", "hub-open-tutorial");
        await Step("tutorial.select(step: 6)", "tutorial-select");
        await Step("tutorial.next()", "tutorial-next");
        Check(result.Step == null && result.Window == "hub", "finish last lesson");

        await Step("hub.open_language()", "hub-open-language");
        Native(desktop.Windows.OfType<DesktopLanguageWindow>().Single());
        await Step("language.apply()", "language-apply", "disabled");
        await Step("language.select(preference: \"zh-CN\")", "language-select");
        Check(result.Selected == "zh-CN" && prefs.Load() == "en", "pending selection");
        var choice = Language().LanguageChoice;
        var pending = choice.SelectedItem;
        choice.SelectedIndex = 0;
        choice.SelectedItem = pending;
        await Step("language.apply()", "", "stale");
        Check(prefs.Load() == "en", "manual changes, even when the final selection matches");
        await Step("language.cancel()", "language-cancel");
        Check(result.Window == "hub" && prefs.Load() == "en", "cancel language");
        await Step("hub.open_language()", "hub-open-language");
        await Step("language.select(preference: \"pt-BR\")", "language-select");
        await Step("language.pack_source(source: \"missing\")", "language-pack-source", "invalid");
        Check(result.PackSource == "demo-a" && downloads() == 0, "unregistered source");
        await Step("language.pack_source(source: \"demo-b\")", "language-pack-source");
        Check(result.PackSource == "demo-b" && result.Installed == false, "sample authority");
        await Step("language.pack_download()", "language-pack-download");
        Check(downloads() == 1 && result.Installed == true && Installed(), "catalog install");
        await Step("language.pack_remove()", "language-pack-remove");
        Check(!Installed() && result.Installed == false, "remove downloaded pack");
        Language().LesePicker = _ => Task.FromResult<Stream?>(null);
        await Step("language.pack_install()", "language-pack-install", "cancelled");
        Check(!Installed(), "picker dismissal");
        Language().LesePicker = _ => Task.FromResult<Stream?>(
            new MemoryStream(DesktopLanguagePackStore.VerificationPayload("pt-BR"), writable: false));
        await Step("language.pack_install()", "language-pack-install");
        Check(Installed() && result.Installed == true && result.Selected == "pt-BR", "local install");
        await Step("language.pack_remove()", "language-pack-remove");
        Check(!Installed(), "remove local pack");
        await Step("language.select(preference: \"zh-CN\")", "language-select");
        await Step("language.apply()", "language-apply");
        Check(result.Window == "hub" && result.Preference == "zh-CN" && prefs.Load() == "zh-CN", "apply preference");
        await Step("hub.open_language()", "hub-open-language");
        Check(result.Selected == "zh-CN", "preference after reopening");
        await Step("language.cancel()", "language-cancel");

        await Step("hub.open_review()", "hub-open-review");
        var review = desktop.Windows.OfType<SavedEvidenceWindow>().Single();
        Native(review);
        await Step("hub.advanced()", "hub-advanced", "disabled");
        Check(!result.Advanced && result is { Window: "review", Review.Current: null }, "modal block");
        if (examples != null)
            await review.ProbeDesktopLeseReviewAsync(examples, Step, () => Observe(), () => result);
        review.Close();
        await Step("hub.advanced()", "", "stale");
        Check(!result.Advanced, "retired modal");
        if (examples != null)
        {
            await Step("review.run()", "review-run", "disabled");
            await Step("hub.open_review()", "hub-open-review");
            Check(result.Review is { Current: null, FileA: false, FileB: false, RuleSelected: false,
                HasPrevious: false, Owner: "ready", Work: null }, "new review must start empty");
            hub.LeseReview!.Close();
            await Observe();
        }
        Check(hub.LeseOpen("hub-open-tutorial"), "manual lesson open");
        desktop.Windows.OfType<DesktopTutorialWindow>().Single().Close();
        await Step("hub.advanced()", "", "stale");
        Check(!result.Advanced, "intervening window roundtrip");

        Check(hub.LeseOpen("hub-open-tutorial") && hub.LeseOpen("hub-open-language"), "two owned windows");
        // A modeless child can coexist with remembered focus in the owner.
        Check(hub.LeseChange("hub-filter-focus", "") == "applied", "owner retains filter focus");
        await Step("hub.advanced()", "", "stale");
        Check(result.Window == "blocked", "ambiguous child windows");
        await Step("language.cancel()", "", "disabled");
        desktop.Windows.OfType<DesktopTutorialWindow>().Single().Close();
        await Step("language.apply()", "", "stale");
        var takeover = Language().LanguageChoice;
        void ChangeDuringReadback(object? sender, SelectionChangedEventArgs args)
        {
            takeover.SelectionChanged -= ChangeDuringReadback;
            Dispatcher.UIThread.Post(() => takeover.SelectedIndex = 0, DispatcherPriority.Normal);
        }
        takeover.SelectionChanged += ChangeDuringReadback;
        await Step("language.select(preference: \"pt-BR\")", "language-select", "superseded");
        Check(result.Selected == "system" && prefs.Load() == "zh-CN", "takeover before readback");
        await Step("language.cancel()", "language-cancel");
        Check(result.Cards.Length == 2 && Local() is { CanManage: false, Rows.Length: 1 }
            && Remote() is { CanManage: true, Rows.Length: 1 }, "two independent target groups");
        var initialOffer = result.NextRequestId;
        var retiredCard = Remote().Card;
        await Observe(source: "fn main() = hub.advanced()");
        await Observe(initialOffer);
        Check(!result.Advanced && retiredCard != Remote().Card, "observing never dispatches or retains handles");
        await Step($"hub.open_rule(card: \"{retiredCard}\")", "hub-open-rule", "stale");
        await Step($"hub.manage(card: \"{Local().Card}\")", "hub-manage", "disabled");
        await Step($"hub.open_runtime(row: \"{Remote().Card}\")", "", "invalid_argument");
        var hidden = Remote().Rows.Single();
        await Step("hub.filter_set(text: \"blue\")", "hub-filter-set");
        Check(result.Cards.Length == 1 && Local().Rows.Length == 1, "hidden card not offered");
        await Step($"hub.open_runtime(row: \"{hidden}\")", "hub-open-runtime", "stale");
        await Step("hub.filter_clear()", "hub-filter-clear");
        var replaced = Remote().Rows.Single();
        hub.ReplaceLeseSample(false);
        await Step($"hub.open_runtime(row: \"{replaced}\")", "hub-open-runtime", "stale");
        Check(result.Window == "hub" && result.Destination == null, "same number, different snapshot");

        var selected = Remote().Card;
        hub.ReplaceLeseSample(true);
        await Step($"hub.open_rule(card: \"{selected}\")", "hub-open-rule");
        var rule = desktop.Windows.OfType<HubRuleWindow>().Single();
        Native(rule);
        Check(result is { Window: "rule", Cards.Length: 0, Rule: { Bound: true, Example: true, Result: null } }
            && result.Destination == new DesktopLeseDestination(selected, "rule", "open")
            && rule.Owner == hub, "rule on selected card after peer refresh");
        await Step("hub.advanced()", "hub-advanced", "disabled");
        await Step("rule.run()", "rule-run");
        Check(result.Rule is { Result: "passed", Observations: 2, Busy: false }, "example result");
        await Step("""rule.edit(source: "fn main() = bind(row: gui.find(name: \"visible_runtime_count\"), body: bind(n: gui.observe(target: row, field: \"value\"), body: eq(left: n, right: \"2\")))")""", "rule-edit");
        Check(result.Rule is { Result: null, Example: false, SourceBytes: > 0 }, "draft clears result");
        await Step("rule.run()", "rule-run");
        Check(result.Rule is { Result: "rejected", Observations: 1 }, "one card, not both rows");
        Check(rule.ProbeFeedbackMatches(true), "announced rule result");
        await Step("rule.reset()", "rule-reset");
        Check(rule.ProbeFeedbackMatches(false), "silence empty rule feedback before AppKit notification");
        await Step("""rule.edit(source: "fn main() = bind(button: gui.find(name: \"refresh\"), body: gui.click(target: button, expected_revision: 0))")""", "rule-edit");
        await Step("rule.run()", "rule-run");
        Check(result.Rule?.Result == "denied", "nested rule remains read-only");
        await Step("""rule.edit(source: "fn main() = ")""", "rule-edit");
        await Step("rule.run()", "rule-run");
        Check(result.Rule?.Result == "compile_error", "editable incomplete draft");
        await Step("""rule.edit(source: "")""", "rule-edit");
        Check(!rule.ProbeCanRun, "empty draft disables the visible button too");
        await Step("rule.run()", "rule-run", "disabled");
        await Step("rule.reset()", "rule-reset");
        Check(result.Rule is { Example: true, Result: null } && rule.ProbeCanRun, "reset restores example");
        rule.ProbeRoundTrip();
        await Step("rule.run()", "", "stale");
        Check(result.Rule is { Example: true, Result: null }, "manual A-B-A retires offer");
        rule.ProbeInterruptNextRun();
        await Step("rule.run()", "rule-run", "stale");
        Check(result.Rule is { Example: false, Busy: false, Result: null }, "manual edit retired pending check");
        await Step("rule.reset()", "rule-reset");
        await Step("rule.run()", "rule-run");
        hub.ReplaceLeseSample(false);
        await Step("rule.close()", "", "stale");
        Check(result.Rule is { Bound: true, Result: null }, "rebinding invalidates checked draft");
        await Step("rule.close()", "rule-close");
        Check(result is { Window: "hub", Rule: null, Destination: null }, "dialog retired");
        await Step("rule.run()", "rule-run", "disabled");

        selected = Remote().Card;
        await Step($"hub.manage(card: \"{selected}\")", "hub-manage");
        var manager = desktop.Windows.OfType<DesktopConnectionWindow>().Single();
        Native(manager);
        Check(result.Window == "blocked" && manager.Owner == hub
            && result.Destination == new DesktopLeseDestination(selected, "connection", "open"), "manage destination");
        manager.Close();
        await Observe();
        selected = Remote().Card;
        await Step($"hub.open_daemon(card: \"{selected}\")", "hub-open-daemon");
        var main = desktop.Windows.OfType<RemoteMainWindow>().Single();
        Native(main);
        Check(destinations.Owns(main) && result.Window == "blocked"
            && result.Destination == new DesktopLeseDestination(selected, "daemon", "open"),
            "daemon destination");
        main.Close();
        await Observe();
        selected = Local().Card;
        await Step($"hub.open_daemon(card: \"{selected}\")", "hub-open-daemon");
        var localMain = desktop.Windows.OfType<RemoteMainWindow>().Single();
        Check(localTargets.Owns(localMain) && result.Window == "blocked"
            && result.Destination == new DesktopLeseDestination(selected, "daemon", "open"),
            "local and remote sessions must be distinct");
        localMain.Close();
        await Observe();
        void CheckWorkspace(string target, string runtime, DesktopLeseDestinations expected)
        {
            var owner = desktop.Windows.OfType<RemoteMainWindow>().Single();
            var workspace = desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Single();
            Native(workspace);
            Check(result.Window == "blocked" && result.Destination == new DesktopLeseDestination(target, "runtime", "open")
                && expected.Owns(owner) && workspace.Owner == owner && workspace.RuntimeId == runtime,
                "owned runtime destination");
            workspace.Close();
            owner.Close();
        }
        var row = Remote().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime");
        CheckWorkspace(row, "runtime-green", destinations);
        await Observe();
        localTargets.DeferRuntime = true;
        row = Local().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime", "pending");
        await Observe();
        Check(!desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Any()
            && result.Destination == new DesktopLeseDestination(row, "runtime", "pending"), "queued, not opened");
        localTargets.ResumeRuntime();
        await Observe();
        CheckWorkspace(row, "runtime-blue", localTargets);
        await Observe();
        destinations.DeferRuntime = true;
        row = Remote().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime", "pending");
        desktop.Windows.OfType<RemoteMainWindow>().Single().Close();
        destinations.ResumeRuntime();
        await Observe();
        Check(result is { Window: "hub", Destination: null, Cards.Length: 2 }
            && !desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Any(), "retired pending destination");
        destinations.DeferRuntime = true;
        row = Remote().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime", "pending");
        destinations.ResumeRuntime();
        var originalWorkspace = desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Single();
        var sessionWindow = desktop.Windows.OfType<RemoteMainWindow>().Single();
        originalWorkspace.Close();
        Check(sessionWindow.RequestRuntimeWorkspace("runtime-green", 7) == null, "manual reopen");
        await Observe();
        var replacementWorkspace = desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Single();
        Check(originalWorkspace != replacementWorkspace && replacementWorkspace.Owner == sessionWindow
            && result.Destination == null,
            "replacement cannot inherit an unobserved pending receipt");
        replacementWorkspace.Close();
        sessionWindow.Close();
        await Observe();
        destinations.DeferRuntime = true;
        row = Remote().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime", "pending");
        destinations.ResumeRuntime(removed: true);
        await Observe();
        Check(result is { Window: "blocked", Destination: null }
            && !desktop.Windows.OfType<RemoteRuntimeWorkspaceWindow>().Any(), "removed pending row");
        desktop.Windows.OfType<RemoteMainWindow>().Single().Close();
        await Observe();
        localTargets.DeferRuntime = localTargets.CloseAfterRequest = true;
        row = Local().Rows.Single();
        await Step($"hub.open_runtime(row: \"{row}\")", "hub-open-runtime", "superseded");
        Check(result is { Window: "hub", Destination: null }, "close between queue and readback");
        Check(applied.Count == (examples == null ? 26 : 45), "distinct applied actions");
        Console.WriteLine($"desktop lese valid: applied={applied.Count} requests={total} " +
            "picker=host_stream download=fixture preference=reloaded external_connections=0");
    }
}

internal sealed partial class HubRuleWindow
{
    internal bool ProbeCanRun => run.IsEffectivelyEnabled;
    internal bool ProbeFeedbackMatches(bool announced) =>
        announced == !string.IsNullOrEmpty(result.Text) && AutomationProperties.GetLiveSetting(result)
            == (announced ? AutomationLiveSetting.Polite : AutomationLiveSetting.Off);

    internal void ProbeRoundTrip()
    {
        editor.Text = "edited";
        editor.Text = example;
    }

    internal void ProbeInterruptNextRun()
    {
        run.PropertyChanged += Interrupt;
        void Interrupt(object? sender, AvaloniaPropertyChangedEventArgs change)
        {
            if (change.Property != IsEnabledProperty || run.IsEnabled) return;
            run.PropertyChanged -= Interrupt;
            Dispatcher.UIThread.Post(() => editor.Text = "newer draft", DispatcherPriority.Send);
        }
    }
}

internal sealed partial class HubWindow
{
    // Rebind on demand instead of racing a wall-clock refresh in the disposable Hub.
    internal void FreezeLeseSamples() => topologyRefreshTimer.Stop();

    internal void ReplaceLeseSample(bool local)
    {
        var card = topologyCards.Single(item => (item.DaemonId == "local-orchestra") == local);
        card.State.Accept(card.State.State.Snapshot! with { });
        ApplyTopologyFilter(card);
    }
}
