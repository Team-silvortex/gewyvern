using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text.Json;
using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Styling;
using Avalonia.Themes.Fluent;
using Avalonia.Threading;

internal sealed partial class LeserpentApp : Application
{
    private const int MaxPayloadBytes = 2 * 1024 * 1024;
    private static LocalOrchestraServiceSupervisor? localOrchestraService;
    private static SilvortexAccountSession? silvortexAccountSession;
    private static DesktopLocalization? desktopLocalization;
    private static string? desktopLocalizationWarning;
    private static DesktopLanguagePackSource? localLanguagePackSource;
    private static IReadOnlyList<DesktopLanguagePackSource> languagePackSources = [];
    private static readonly Dictionary<string, RemoteMainWindow> daemonSessions =
        new(StringComparer.Ordinal);
    private static bool shutdownHookInstalled;

    public override void Initialize()
    {
        RequestedThemeVariant = ThemeVariant.Dark;
        Styles.Add(new FluentTheme());
    }

    public override void OnFrameworkInitializationCompleted()
    {
        if (ApplicationLifetime is IClassicDesktopStyleApplicationLifetime desktop)
        {
            if (desktop.Args is ["--compare-saved", var first, var second])
            {
                var comparison = new SavedEvidenceWindow(DesktopLanguage(), [], new TimelineReviewStore());
                comparison.Opened += async (_, _) => await comparison.OpenSavedAsync(first, second);
                desktop.MainWindow = comparison;
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-startup-error"])
            {
                ConfigureStartupErrorVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-desktop-connect-controls"])
            {
                ConfigureDesktopConnectionVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-connection-management-controls"])
            {
                ConfigureConnectionManagementVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is [var probe, var url, var ca, var peerUrl, var peerCa, var selection]
                && probe is "--verify-live-evidence-window" or "--verify-live-evidence-pair")
            {
                ConfigureLiveEvidenceVerification(desktop, url, ca, peerUrl, peerCa, selection,
                    probe == "--verify-live-evidence-pair");
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-hub-topology"] or ["--verify-hub-lese"]
                or ["--verify-hub-topology", "--foreground"]
                or ["--verify-saved-evidence-pair", _, _]
                || desktop.Args is ["--verify-saved-evidence-window", _, _, ..] && desktop.Args.Length <= 6)
            {
                ConfigureHubTopologyVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-remote-shell-controls"])
            {
                ConfigureRemoteShellVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-desktop-tutorial"])
            {
                ConfigureTutorialVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-desktop-language-controls"])
            {
                ConfigureLanguageVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-bootstrap-controls"])
            {
                ConfigureBootstrapControlVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-provisioning-controls"])
            {
                ConfigureProvisioningControlVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-retirement-controls"])
            {
                ConfigureRetirementControlVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-daemon-retirement-controls"])
            {
                ConfigureDaemonRetirementControlVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--remote", ..])
            {
                ConfigureRemoteWindow(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-desktop-lese"] or ["--verify-desktop-lese", "--stdio"])
            {
                ConfigureDesktopLeseVerification(desktop);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is ["--verify-desktop-lese", "--review", var examples])
            {
                ConfigureDesktopLeseVerification(desktop, examples);
                base.OnFrameworkInitializationCompleted();
                return;
            }
            if (desktop.Args is null or [] or ["--desktop-lese"])
            {
                var localization = DesktopLanguage();
                ConfigureInteractiveDesktop(desktop);
                if (desktop.Args is ["--desktop-lese"] && desktop.MainWindow is HubWindow hub)
                    DesktopLeseSession.Attach(desktop, hub);
                DesktopApplicationLifecycle.Configure(
                    this,
                    desktop,
                    localization,
                    () =>
                    {
                        ConfigureInteractiveDesktop(desktop);
                        desktop.MainWindow?.Show();
                    },
                    () => ShowConnectionManager(desktop),
                    () => ShowDesktopLanguageSettings(desktop));
                base.OnFrameworkInitializationCompleted();
                return;
            }
            var verifyControls = desktop.Args is ["--verify-controls", _];
            var verifyFocusRetention = desktop.Args is ["--verify-focus-retention", _];
            var fixture = LoadFixture(desktop.Args, verifyControls, verifyFocusRetention);
            var window = new MainWindow(fixture, verifyFocusRetention);
            desktop.MainWindow = window;
            if (verifyControls)
            {
                window.Opened += (_, _) =>
                {
                    window.ProbeActionAvailability();
                    var accessibility = window.Accessibility;
                    Console.WriteLine(
                        $"Avalonia controls valid: nodes={window.RenderedNodeCount}, "
                        + $"operations={window.AppliedPatchOperations}, "
                        + $"reused={window.ReusedNodeCount}, "
                        + $"virtualized={window.VirtualizedHostCount}, "
                        + $"active_virtualized={window.ActiveVirtualizedHostCount}, "
                        + $"initial_unrealized={window.InitialUnrealizedVirtualItemCount}, "
                        + $"remaining_unrealized={window.UnrealizedVirtualItemCount}, "
                        + $"initial_unrealized_nodes={window.InitialUnrealizedNodeCount}, "
                        + $"remaining_unrealized_nodes={window.UnrealizedNodeCount}, "
                        + $"initial_debugger_cancel_buttons={window.InitialDebuggerCancelButtonCount}, "
                        + $"remaining_debugger_cancel_buttons={window.DebuggerCancelButtonCount}, "
                        + $"disabled_action_probe={window.DisabledActionProbeCount}, "
                        + $"initial_accessibility_actions={window.InitialAccessibility.ActionControls}, "
                        + $"accessibility_controls={accessibility.RealizedControls}, "
                        + $"accessibility_names={accessibility.AutomationNames}, "
                        + $"accessibility_labels={accessibility.ExplicitLabels}, "
                        + $"accessibility_actions={accessibility.ActionControls}, "
                        + $"accessibility_help_texts={accessibility.HelpTexts}, "
                        + $"minimum_contrast={accessibility.MinimumContrastRatio:F3}, "
                        + "accessibility_valid=true, "
                        + $"revision={window.Revision}");
                    DispatcherTimer.RunOnce(
                        () => desktop.Shutdown(0),
                        TimeSpan.FromMilliseconds(100));
                };
            }
            else if (verifyFocusRetention)
            {
                window.Opened += async (_, _) =>
                {
                    try
                    {
                        await window.CompleteInitialWaitProbesAsync();
                        var nodeId = window.BeginFocusRetentionProbe();
                        DispatcherTimer.RunOnce(
                            () =>
                            {
                                try
                                {
                                    window.CompleteFocusRetentionProbe(nodeId);
                                    window.BeginPatchedFocusRetentionProbe(nodeId);
                                    DispatcherTimer.RunOnce(
                                        () =>
                                        {
                                            try
                                            {
                                                window.CompleteFocusRetentionProbe(nodeId);
                                                window.ProbeRemovedFocusTarget(nodeId);
                                                Console.WriteLine(
                                                    $"Avalonia action activation valid: presentation_activate={window.ActionActivationCompleted.ToString().ToLowerInvariant()}, native_click_exactly_once={window.ActionActivationExactlyOnce.ToString().ToLowerInvariant()}, unavailable_action_rejected={window.UnavailableActionActivationRejected.ToString().ToLowerInvariant()}, hidden_action_rejected={window.HiddenActionActivationRejected.ToString().ToLowerInvariant()}, non_action_rejected={window.NonActionActivationRejected.ToString().ToLowerInvariant()}, missing_action_rejected={window.MissingActionActivationRejected.ToString().ToLowerInvariant()}");
                                                Console.WriteLine(
                                                    $"Avalonia selection mutation valid: set_selection={window.SelectionMutationCompleted.ToString().ToLowerInvariant()}, set_selection_idempotent={window.SelectionMutationIdempotent.ToString().ToLowerInvariant()}, set_selection_reversible={window.SelectionMutationReversible.ToString().ToLowerInvariant()}, set_selection_no_activation={window.SelectionMutationDidNotActivate.ToString().ToLowerInvariant()}, set_selection_focus_preserved={window.SelectionProbePreservedFocus.ToString().ToLowerInvariant()}");
                                                Console.WriteLine(
                                                    $"Avalonia form lifecycle valid: submit_form={window.FormSubmitCompleted.ToString().ToLowerInvariant()}, submit_form_exactly_once={window.FormSubmitExactlyOnce.ToString().ToLowerInvariant()}, submit_form_disabled_rejected={window.FormSubmitDisabledRejected.ToString().ToLowerInvariant()}, submit_form_closed_replay_rejected={window.FormSubmitClosedReplayRejected.ToString().ToLowerInvariant()}, cancel_form={window.FormCancelCompleted.ToString().ToLowerInvariant()}, cancel_form_exactly_once={window.FormCancelExactlyOnce.ToString().ToLowerInvariant()}, cancel_form_closed_replay_rejected={window.FormCancelClosedReplayRejected.ToString().ToLowerInvariant()}, form_lifecycle_unregistered_rejected={window.FormLifecycleUnregisteredRejected.ToString().ToLowerInvariant()}");
                                                Console.WriteLine(
                                                    $"Avalonia focus retention valid: node={nodeId}, leselang_presentation=true, navigate_focus=true, navigate_focus_forward={window.FocusNavigationForwardCompleted.ToString().ToLowerInvariant()}, navigate_focus_backward={window.FocusNavigationBackwardCompleted.ToString().ToLowerInvariant()}, navigate_focus_first={window.FocusNavigationFirstCompleted.ToString().ToLowerInvariant()}, navigate_focus_last={window.FocusNavigationLastCompleted.ToString().ToLowerInvariant()}, navigate_focus_stable_destination=true, navigate_focus_failure_preserved_focus={window.FocusNavigationFailuresPreservedFocus.ToString().ToLowerInvariant()}, navigate_focus_no_activation={window.FocusNavigationDidNotActivate.ToString().ToLowerInvariant()}, scroll_into_view=true, scroll_focus_preserved=true, assert_visible=true, assert_hidden={window.HiddenAssertCompleted.ToString().ToLowerInvariant()}, wait_hidden={window.InitialHiddenWaitCompleted.ToString().ToLowerInvariant()}, wait_hidden_external_transition={window.InitialHiddenWaitCompleted.ToString().ToLowerInvariant()}, wait_hidden_timeout={window.InitialHiddenWaitTimedOut.ToString().ToLowerInvariant()}, assert_realized=true, wait_realized=true, wait_realized_natural_layout=true, wait_realized_timeout=true, wait_visible=true, wait_visible_natural_layout=true, wait_visible_timeout=true, wait_enabled=true, wait_enabled_external_transition=true, wait_enabled_timeout=true, wait_disabled={window.InitialDisabledWaitCompleted.ToString().ToLowerInvariant()}, wait_disabled_external_transition={window.InitialDisabledWaitCompleted.ToString().ToLowerInvariant()}, wait_disabled_timeout={window.InitialDisabledWaitTimedOut.ToString().ToLowerInvariant()}, open_window={window.WindowOpenMutationCompleted.ToString().ToLowerInvariant()}, close_window={window.WindowCloseMutationCompleted.ToString().ToLowerInvariant()}, reopen_window={window.WindowReopenMutationCompleted.ToString().ToLowerInvariant()}, reclose_window={window.WindowRecloseMutationCompleted.ToString().ToLowerInvariant()}, window_lifecycle_idempotent={window.WindowLifecycleIdempotent.ToString().ToLowerInvariant()}, window_reopen_fresh_native_window={window.WindowLifecycleUsedFreshNativeWindow.ToString().ToLowerInvariant()}, window_semantic_tree_rematerialized={window.WindowLifecycleRematerializedSemanticTree.ToString().ToLowerInvariant()}, window_lifecycle_state_observed={window.WindowLifecycleStateObserved.ToString().ToLowerInvariant()}, assert_window_open={window.WindowOpenAssertCompleted.ToString().ToLowerInvariant()}, wait_window_open={window.WindowOpenWaitCompleted.ToString().ToLowerInvariant()}, assert_window_closed={window.WindowClosedAssertCompleted.ToString().ToLowerInvariant()}, wait_window_closed={window.WindowClosedWaitCompleted.ToString().ToLowerInvariant()}, wait_window_closed_timeout={window.WindowClosedWaitTimedOut.ToString().ToLowerInvariant()}, wait_focused=true, wait_focused_external_transition=true, wait_focused_timeout=true, wait_focused_no_focus_mutation=true, assert_unfocused={window.UnfocusedAssertCompleted.ToString().ToLowerInvariant()}, wait_unfocused={window.InitialUnfocusedWaitCompleted.ToString().ToLowerInvariant()}, wait_unfocused_timeout={window.InitialUnfocusedWaitTimedOut.ToString().ToLowerInvariant()}, wait_unfocused_external_deactivation={window.InitialUnfocusedWaitObservedExternalDeactivation.ToString().ToLowerInvariant()}, assert_selection={window.SelectionAssertCompleted.ToString().ToLowerInvariant()}, wait_selection={window.InitialSelectionWaitCompleted.ToString().ToLowerInvariant()}, wait_selection_timeout={window.InitialSelectionWaitTimedOut.ToString().ToLowerInvariant()}, assert_child_count={window.ChildCountAssertCompleted.ToString().ToLowerInvariant()}, wait_child_count={window.InitialChildCountWaitCompleted.ToString().ToLowerInvariant()}, wait_child_count_external_patch={window.InitialChildCountWaitCompleted.ToString().ToLowerInvariant()}, wait_child_count_timeout={window.InitialChildCountWaitTimedOut.ToString().ToLowerInvariant()}, child_count_virtualization_preserved={window.ChildCountObservationPreservedVirtualization.ToString().ToLowerInvariant()}, selection_mismatch_rejected={window.SelectionMismatchRejected.ToString().ToLowerInvariant()}, selectionless_target_rejected={window.SelectionlessTargetRejected.ToString().ToLowerInvariant()}, selection_focus_preserved={window.SelectionProbePreservedFocus.ToString().ToLowerInvariant()}, assert_focused=true, assert_enabled=true, assert_disabled={window.DisabledAssertCompleted.ToString().ToLowerInvariant()}, assert_text=true, wait_text={window.InitialTextWaitCompleted.ToString().ToLowerInvariant()}, wait_text_timeout={window.InitialTextWaitTimedOut.ToString().ToLowerInvariant()}, wait_accessible_name={window.InitialAccessibleNameWaitCompleted.ToString().ToLowerInvariant()}, wait_accessible_name_timeout={window.InitialAccessibleNameWaitTimedOut.ToString().ToLowerInvariant()}, wait_accessible_description={window.InitialAccessibleDescriptionWaitCompleted.ToString().ToLowerInvariant()}, wait_accessible_description_timeout={window.InitialAccessibleDescriptionWaitTimedOut.ToString().ToLowerInvariant()}, wait_form_field={window.InitialFormFieldWaitCompleted.ToString().ToLowerInvariant()}, wait_form_field_timeout={window.InitialFormFieldWaitTimedOut.ToString().ToLowerInvariant()}, wait_form_field_input_kind={window.InitialFormFieldInputKindWaitCompleted.ToString().ToLowerInvariant()}, wait_form_field_input_kind_timeout={window.InitialFormFieldInputKindWaitTimedOut.ToString().ToLowerInvariant()}, wait_form_field_required={window.InitialFormFieldRequiredWaitCompleted.ToString().ToLowerInvariant()}, wait_form_field_required_timeout={window.InitialFormFieldRequiredWaitTimedOut.ToString().ToLowerInvariant()}, wait_form_field_max_length={window.InitialFormFieldMaxLengthWaitCompleted.ToString().ToLowerInvariant()}, wait_form_field_max_length_timeout={window.InitialFormFieldMaxLengthWaitTimedOut.ToString().ToLowerInvariant()}, wait_form_field_placeholder={window.InitialFormFieldPlaceholderWaitCompleted.ToString().ToLowerInvariant()}, wait_form_field_placeholder_timeout={window.InitialFormFieldPlaceholderWaitTimedOut.ToString().ToLowerInvariant()}, set_form_value={window.FormValueMutationCompleted.ToString().ToLowerInvariant()}, set_form_value_idempotent={window.FormValueMutationIdempotent.ToString().ToLowerInvariant()}, set_form_value_no_activation={window.FormValueProbeDidNotActivate.ToString().ToLowerInvariant()}, set_form_value_focus_preserved={window.FormValueProbePreservedFocus.ToString().ToLowerInvariant()}, assert_form_value={window.FormValueAssertCompleted.ToString().ToLowerInvariant()}, form_value_mismatch_rejected={window.FormValueMismatchRejected.ToString().ToLowerInvariant()}, wait_form_value={window.InitialFormValueWaitCompleted.ToString().ToLowerInvariant()}, wait_form_value_external_transition={window.InitialFormValueWaitCompleted.ToString().ToLowerInvariant()}, wait_form_value_timeout={window.InitialFormValueWaitTimedOut.ToString().ToLowerInvariant()}, form_value_unregistered_rejected={window.FormValueUnregisteredRejected.ToString().ToLowerInvariant()}, form_value_scope_disposed={window.FormValueScopeDisposed.ToString().ToLowerInvariant()}, assert_automation_id=true, wait_automation_id={window.AutomationIdWaitCompleted.ToString().ToLowerInvariant()}, wait_automation_id_external_transition={window.AutomationIdWaitCompleted.ToString().ToLowerInvariant()}, wait_automation_id_timeout={window.AutomationIdWaitTimedOut.ToString().ToLowerInvariant()}, wait_automation_id_no_focus_transfer={window.AutomationIdWaitDidNotTransferFocus.ToString().ToLowerInvariant()}, wait_automation_id_no_activation={window.AutomationIdWaitDidNotActivate.ToString().ToLowerInvariant()}, assert_node_kind=true, wait_node_kind={window.NodeKindWaitCompleted.ToString().ToLowerInvariant()}, wait_node_kind_timeout={window.NodeKindWaitTimedOut.ToString().ToLowerInvariant()}, assert_action_kind={window.ActionKindAssertCompleted.ToString().ToLowerInvariant()}, wait_action_kind={window.ActionKindWaitCompleted.ToString().ToLowerInvariant()}, wait_action_kind_timeout={window.ActionKindWaitTimedOut.ToString().ToLowerInvariant()}, assert_action_label={window.ActionLabelAssertCompleted.ToString().ToLowerInvariant()}, wait_action_label={window.ActionLabelWaitCompleted.ToString().ToLowerInvariant()}, wait_action_label_timeout={window.ActionLabelWaitTimedOut.ToString().ToLowerInvariant()}, assert_action_available={window.ActionAvailableAssertCompleted.ToString().ToLowerInvariant()}, wait_action_available={window.ActionAvailableWaitCompleted.ToString().ToLowerInvariant()}, wait_action_available_timeout={window.ActionAvailableWaitTimedOut.ToString().ToLowerInvariant()}, assert_action_unavailable_reason={window.ActionUnavailableReasonAssertCompleted.ToString().ToLowerInvariant()}, wait_action_unavailable_reason={window.ActionUnavailableReasonWaitCompleted.ToString().ToLowerInvariant()}, wait_action_unavailable_reason_cleared={window.ActionUnavailableReasonWaitClearedCompleted.ToString().ToLowerInvariant()}, wait_action_unavailable_reason_timeout={window.ActionUnavailableReasonWaitTimedOut.ToString().ToLowerInvariant()}, assert_form_field={window.FormFieldAssertCompleted.ToString().ToLowerInvariant()}, assert_form_field_input_kind={window.FormFieldInputKindAssertCompleted.ToString().ToLowerInvariant()}, assert_form_field_required={window.FormFieldRequiredAssertCompleted.ToString().ToLowerInvariant()}, assert_form_field_max_length={window.FormFieldMaxLengthAssertCompleted.ToString().ToLowerInvariant()}, assert_form_field_placeholder={window.FormFieldPlaceholderAssertCompleted.ToString().ToLowerInvariant()}, assert_accessible_name=true, assert_accessible_description=true, unrealized_target_rejected=true, text_mismatch_rejected=true, automation_id_mismatch_rejected=true, node_kind_mismatch_rejected=true, action_kind_mismatch_rejected={window.ActionKindMismatchRejected.ToString().ToLowerInvariant()}, action_label_mismatch_rejected={window.ActionLabelMismatchRejected.ToString().ToLowerInvariant()}, action_unavailable_reason_mismatch_rejected={window.ActionUnavailableReasonMismatchRejected.ToString().ToLowerInvariant()}, form_field_mismatch_rejected={window.FormFieldMismatchRejected.ToString().ToLowerInvariant()}, form_field_input_kind_mismatch_rejected={window.FormFieldInputKindMismatchRejected.ToString().ToLowerInvariant()}, form_field_required_mismatch_rejected={window.FormFieldRequiredMismatchRejected.ToString().ToLowerInvariant()}, form_field_max_length_mismatch_rejected={window.FormFieldMaxLengthMismatchRejected.ToString().ToLowerInvariant()}, form_field_placeholder_mismatch_rejected={window.FormFieldPlaceholderMismatchRejected.ToString().ToLowerInvariant()}, accessible_name_mismatch_rejected=true, accessible_description_mismatch_rejected=true, disabled_target_rejected=true, enabled_target_disabled_assertion_rejected={window.DisabledMismatchRejected.ToString().ToLowerInvariant()}, unfocused_target_rejected=true, hidden_target_rejected=true, visible_target_hidden_assertion_rejected={window.VisibleMismatchRejected.ToString().ToLowerInvariant()}, missing_target_rejected=true, unfocusable_target_rejected=true, remount=true, patch_update=true, restored=true, removed_target_safe=true");
                                                desktop.Shutdown(0);
                                            }
                                            catch (Exception error)
                                            {
                                                ReportVerificationFailure(
                                                    desktop,
                                                    "focus retention remount probe",
                                                    error);
                                            }
                                        },
                                        TimeSpan.FromMilliseconds(200));
                                }
                                catch (Exception error)
                                {
                                    ReportVerificationFailure(
                                        desktop,
                                        "focus retention patch probe",
                                        error);
                                }
                            },
                            TimeSpan.FromMilliseconds(200));
                    }
                    catch (Exception error)
                    {
                        ReportVerificationFailure(
                            desktop,
                            "focus retention initial probe",
                            error);
                    }
                };
            }
        }
        base.OnFrameworkInitializationCompleted();
    }

    private static void ReportVerificationFailure(
        IClassicDesktopStyleApplicationLifetime desktop,
        string phase,
        Exception error)
    {
        Console.Error.WriteLine(
            $"Leserpent verification failed during {phase}: {error.Message}");
        desktop.Shutdown(StartupFailure.ExitCode);
    }

    private static Action BeginWindowVerification(IClassicDesktopStyleApplicationLifetime desktop)
    {
        // App quit and last-window close can both terminate the event loop
        // before a verifier's async continuation has reached its assertions.
        var complete = false;
        desktop.Exit += (_, exit) =>
        {
            if (complete || exit.ApplicationExitCode != 0) return;
            Console.Error.WriteLine("Leserpent window verification interrupted before completion.");
            exit.ApplicationExitCode = StartupFailure.ExitCode;
        };
        return () =>
        {
            complete = true;
            desktop.Shutdown(0);
        };
    }

    private static void ConfigureStartupErrorVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var fixtureToken = new string('s', 32);
        var description = StartupFailure.Describe(
            new InvalidDataException($"Verification failure containing {fixtureToken}"),
            fixtureToken);
        if (description.Contains(fixtureToken, StringComparison.Ordinal)
            || !description.Contains("[redacted]", StringComparison.Ordinal))
        {
            throw new InvalidDataException("startup error token redaction failed");
        }
        var localization = DesktopLocalization.ForVerification();
        var window = new StartupErrorWindow(description, localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new StartupErrorWindow(
                    StartupFailure.DefaultDescription,
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopStartupRecoveryCatalogs.Resolve(localized, "title"),
                    DesktopStartupRecoveryCatalogs.Resolve(localized, "heading"),
                    DesktopStartupRecoveryCatalogs.Resolve(localized, "close"),
                    DesktopStartupRecoveryCatalogs.Resolve(localized, "guidance"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent 启动问题",
                "远程控制台无法启动",
                "关闭",
                "请检查 HTTPS 源站、CA 文件，以及 Keychain 或 Secret Service 中限定端点的令牌。令牌绝不会显示在这里。");
            localization.SetPreference("en");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "startup recovery localized layout coverage drifted");
            }
            Console.WriteLine(
                "startup error controls valid: controls=4, automation_ids=4, automation_names=4, token_redacted=true, localized_startup_catalogs=7, localized_layouts=8, live_language_reprojection=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureDesktopConnectionVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var fixtureToken = new string('t', 32);
        DesktopConnectionRequest? submitted = null;
        var testCount = 0;
        var localization = DesktopLocalization.ForVerification();
        var window = new DesktopConnectionWindow(null, null, request =>
        {
            submitted = request;
            return "verification only";
        }, (_, _) =>
        {
            testCount++;
            return Task.FromResult<string?>(null);
        }, localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            await window.ProbeConnectionTestAsync();
            if (testCount != 1)
            {
                throw new InvalidDataException(
                    "desktop connection test was not invoked exactly once");
            }
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new DesktopConnectionWindow(
                    null,
                    null,
                    _ => "verification only",
                    (_, _) => Task.FromResult<string?>(null),
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopConnectionCatalogs.Resolve(localized, "title"),
                    DesktopConnectionCatalogs.Resolve(localized, "heading"),
                    DesktopConnectionCatalogs.Resolve(localized, "connect"));
                var forgetWindow = new DesktopForgetConnectionWindow(
                    "https://control.example:9443",
                    () => null,
                    localized);
                forgetWindow.VerifyAccessibility();
                forgetWindow.VerifyLayoutEnvelope();
                forgetWindow.ProbeLocalizedPresentation(
                    DesktopConnectionCatalogs.Resolve(localized, "forget.title"),
                    DesktopConnectionCatalogs.Resolve(localized, "forget.heading"),
                    DesktopConnectionCatalogs.Resolve(localized, "forget.action"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent / 连接",
                "连接桌面控制台",
                "连接");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "desktop connection localized layout coverage drifted");
            }
            window.ProbeSecureTokenSubmission(fixtureToken);
            if (submitted?.Token != fixtureToken)
            {
                throw new InvalidDataException(
                    "desktop connection did not submit the protected token");
            }
            Console.WriteLine(
                "desktop connection controls valid: controls=9, automation_ids=9, automation_names=9, live_region=true, token_input=secure, token_cleared=true, connection_test=true, test_side_effects=false, localized_connection_catalogs=7, localized_layouts=8, localized_forget_layouts=8, live_language_reprojection=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureConnectionManagementVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var localization = DesktopLocalization.ForVerification();
        var profile = new DesktopConnectionProfile
        {
            SchemaVersion = 1,
            Endpoint = "https://control.example:9443",
            CertificateAuthorityPath = "/verification/ca.pem",
        };
        var window = new DesktopConnectionWindow(
            profile,
            null,
            _ => "verification only",
            (_, _) => Task.FromResult<string?>(null),
            localization,
            null,
            () => "verification only");
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var forgetWindow = new DesktopForgetConnectionWindow(
                profile.Endpoint,
                () => null,
                localization);
            forgetWindow.VerifyAccessibility();
            forgetWindow.VerifyLayoutEnvelope();
            var trustProfile = new DesktopConnectionProfile
            {
                SchemaVersion = 1,
                Endpoint = profile.Endpoint,
                BootstrapTrustRoot = "/verification/bootstrap-trust",
                BootstrapTrustHandle = "vault:leserpent-ca:control-example",
            };
            DesktopConnectionRequest? trustSubmission = null;
            var trustWindow = new DesktopConnectionWindow(
                trustProfile,
                null,
                request =>
                {
                    trustSubmission = request;
                    return "verification only";
                },
                (_, _) => Task.FromResult<string?>(null),
                localization);
            trustWindow.VerifyAccessibility();
            trustWindow.VerifyLayoutEnvelope();
            trustWindow.ProbeSecureTokenSubmission(new string('u', 32));
            if (trustSubmission?.CertificateAuthorityPath.Length != 0
                || trustSubmission.BootstrapTrustRoot != trustProfile.BootstrapTrustRoot
                || trustSubmission.BootstrapTrustHandle != trustProfile.BootstrapTrustHandle)
            {
                throw new InvalidDataException(
                    "desktop connection settings did not retain bootstrap trust authority");
            }
            trustWindow.Close();
            Console.WriteLine(
                "desktop connection management controls valid: settings_controls=10, confirmation_controls=3, automation_ids=true, automation_names=true, forget_confirmation=true, endpoint_scoped=true, connection_test=true, bootstrap_trust_retained=true, localized_connection=true, localized_confirmation=true, layout_envelope=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureLiveEvidenceVerification(
        IClassicDesktopStyleApplicationLifetime desktop, string url, string ca,
        string peerUrl, string peerCa, string selection, bool pair)
    {
        static (DesktopDaemonConnection, DesktopProductStartupPlan) Fixture(
            string endpoint, string authority, string variable)
        {
            var options = RemoteClientOptions.Create(endpoint, authority,
                Environment.GetEnvironmentVariable(variable) ?? "");
            if (options.Endpoint.Host != "127.0.0.1")
                throw new InvalidDataException("The comparison probe requires a loopback fixture");
            var connection = DesktopDaemonConnection.FromProfile(new DesktopConnectionProfile
            {
                SchemaVersion = 1, Endpoint = options.Endpoint.ToString(), CertificateAuthorityPath = authority,
            });
            return (connection, new(connection.Profile, options, RemoteTokenSource.Environment));
        }
        var (primary, plan) = Fixture(url, ca, "LESERPENT_VERIFY_CAPTURE_TOKEN");
        var (peer, peerPlan) = Fixture(peerUrl, peerCa, "LESERPENT_VERIFY_PEER_TOKEN");
        var sessions = new HubEvidenceSessions();
        bool registered = true;
        var window = new HubWindow(
            [primary, peer], true, null, () => null, _ => null, (_, _) => null, (_, _, _) => null,
            _ => Task.FromResult(new RemoteTopologySnapshot(1,
                [new RemoteRuntimeProjection { Id = "cached", Name = "Cached", Revision = 1,
                    Tags = new RuntimeTags(), Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" } }],
                IsStale: true)),
            (connection, cancellation) => LoadLiveTopologyAsync(sessions, connection.DaemonId,
                connection == primary ? plan : peerPlan, () => registered, cancellation),
            () => { }, () => { }, () => { }, () => { }, () => { }, _ => { }, () => { }, () => { },
            DesktopLocalization.ForVerification(), SilvortexAccountSession.DisabledForVerification(),
            sessions.ReadAsync, pair ? SavedEvidenceWindow.ProbeReviewStore() : null);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            try
            {
                await window.AwaitStartupTopologyAsync();
                if (window.LiveTopologyCount != 2 || window.VerifiedAuthorityCount != 2)
                    throw new InvalidDataException("Live fixture topology missing");
                var comparison = await window.ProbeSavedEvidenceEntry();
                if (pair)
                {
                    await comparison.ProbePairAsync(primary.DaemonId, peer.DaemonId, selection);
                }
                else
                {
                    await comparison.ProbeLiveAsync(selection, primary.DaemonId, () => registered = false);
                    Console.WriteLine("Live comparison: tls=true cached_excluded=true pinned=true gap=true reset=true compact=true rule=true peer=true disconnect=true");
                }
                await comparison.CloseProbePairAsync();
                window.Close();
            }
            catch (Exception error)
            {
                ReportVerificationFailure(desktop, "Live comparison controls", error);
            }
        };
        window.Closed += (_, _) => { sessions.Dispose(); desktop.Shutdown(0); };
        desktop.MainWindow = window;
    }

    private static void ConfigureHubTopologyVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var runtimeOpenCount = 0;
        var localOpenCount = 0;
        var tutorialOpenCount = 0;
        var languageOpenCount = 0;
        var foreground = desktop.Args is ["--verify-hub-topology", "--foreground"];
        var verifyPresentation = foreground || desktop.Args is ["--verify-hub-topology"];
        var topology = new RemoteTopologySnapshot(7,
        [
            new RemoteRuntimeProjection
            {
                Id = "runtime-a",
                Name = "Runtime A",
                Revision = 7,
                RefreshStatus = RefreshStatus.Ready,
                Tags = new RuntimeTags { Environment = "production" },
                Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
            },
            new RemoteRuntimeProjection
            {
                Id = "runtime-b",
                Name = "Runtime B",
                Revision = 7,
                RefreshStatus = RefreshStatus.Pending,
                Tags = new RuntimeTags { Environment = "staging" },
                Status = new RuntimeStatusSnapshot { StatusSource = "gewyvern" },
            },
        ], Health: new RemoteHealth(
            "ready",
            true,
            1,
            new RemoteEffectQueueHealth(2, 1, 4, 0, 3, 4, 16, false)));
        var connections = new[]
        {
            DesktopDaemonConnection.FromProfile(new DesktopConnectionProfile
            {
                SchemaVersion = 1,
                Endpoint = "https://alpha.example:9443",
                CertificateAuthorityPath = "/verification/alpha-ca.pem",
            }),
            DesktopDaemonConnection.FromProfile(new DesktopConnectionProfile
            {
                SchemaVersion = 1,
                Endpoint = "https://beta.example:9443",
                CertificateAuthorityPath = "/verification/beta-ca.pem",
            }),
        };
        var localization = DesktopLocalization.ForVerification();
        var accountSession = SilvortexAccountSession.DisabledForVerification();
        var window = new HubWindow(
            connections,
            true,
            null,
            () =>
            {
                localOpenCount++;
                return null;
            },
            _ => "verification only",
            (runtime, revision) =>
            {
                if (revision != topology.Revision || !ReferenceEquals(runtime, topology.Runtimes[0]))
                    throw new InvalidDataException("Hub row dispatched a stale runtime or revision");
                runtimeOpenCount++;
                return null;
            },
            (_, _, _) =>
            {
                runtimeOpenCount++;
                return null;
            },
            _ => Task.FromResult(topology),
            (_, _) => Task.FromResult(topology),
            () => { },
            () => { },
            () => { },
            () => { },
            () => { },
            _ => { },
            () =>
            {
                tutorialOpenCount++;
                if (verifyPresentation) DesktopApplicationLifecycle.ShowTutorial(desktop, localization);
            },
            () =>
            {
                languageOpenCount++;
                if (verifyPresentation)
                    DesktopApplicationLifecycle.ShowLanguageSettings(desktop, localization, [],
                        (_, _, _) => throw new InvalidOperationException("Unexpected download"));
            },
            localization,
            accountSession,
            reviews: desktop.Args is ["--verify-saved-evidence-pair", _, _]
                ? SavedEvidenceWindow.ProbeReviewStore() : null)
        {
            RequireProbeActivation = foreground,
        };
        var finish = BeginWindowVerification(desktop);
        if (verifyPresentation)
        {
            window.Width = window.MinWidth;
            window.Height = window.MinHeight;
        }
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += (_, _) =>
        {
            DispatcherTimer.RunOnce(async () =>
            {
                try
                {
                    window.VerifyTopologyContract();
                    window.VerifyOpenSourceCoreAccess();
                    window.VerifyLayoutEnvelope();
                    var hubTextSamples = 0;
                    if (verifyPresentation)
                    {
                        await window.AwaitStartupTopologyAsync();
                        if (foreground) await window.AwaitProbeActivationAsync("main Hub setup");
                        else await Dispatcher.Yield(DispatcherPriority.Background);
                        window.ProbeHubViewport();
                        window.ProbeHubStatus();
                    }
                    var localizedAccountLayoutCount = 0;
                    var localizedHubLayoutCount = 0;
                    foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                        locale => locale.BuiltIn))
                    {
                        localization.SetPreference(locale.Locale);
                        window.ProbeLocalizedAccountPresentation(
                            DesktopAccountCatalogs.Resolve(localization, "label"),
                            DesktopAccountCatalogs.Resolve(
                                localization,
                                "identity.disabled"),
                            DesktopAccountCatalogs.Resolve(
                                localization,
                                "action.disabled"),
                            DesktopAccountCatalogs.Resolve(
                                localization,
                                "status.verification_disabled"));
                        window.ProbeLocalizedDynamicPresentation(topology);
                        window.ProbeLocalizedGettingStartedPresentation();
                        if (verifyPresentation)
                        {
                            hubTextSamples += window.ProbeHubTextSizes();
                            await Dispatcher.Yield(DispatcherPriority.Background);
                        }
                        window.VerifyLayoutEnvelope();
                        localizedAccountLayoutCount++;
                        localizedHubLayoutCount++;
                    }
                    localization.SetPreference("en");
                    window.ProbeDynamicTextBounds(topology);
                    if (localizedAccountLayoutCount != 8
                        || localizedHubLayoutCount != 8)
                    {
                        throw new InvalidDataException(
                            "Hub localized layout coverage drifted");
                    }
                    RemoteWorkspaceLaunchCoordinator.VerifyContract();
                    if (window.RenderedRuntimeCount != 6
                        || window.RenderedRuntimeActionCount != 6
                        || window.LiveTopologyCount != 3
                        || window.VerifiedAuthorityCount != 3)
                    {
                        throw new InvalidDataException(
                            "Hub topology did not render live actionable daemon-owned runtime children");
                    }
                    window.ProbeTopologyFilter();
                    if (verifyPresentation)
                    {
                        topology = topology with
                        {
                            Revision = topology.Revision + 1,
                            Runtimes = topology.Runtimes.Reverse().ToArray(),
                        };
                        await window.ProbeRefreshFocusAsync();
                        await window.ProbeRefreshActionsAsync();
                        if (runtimeOpenCount != 0)
                            throw new InvalidDataException("Space release opened a replacement Hub row");
                    }
                    else
                    {
                        await window.ProbeRefreshAllControlAsync();
                        window.ProbeTutorialEntry();
                        window.ProbeLanguageEntry();
                    }
                    window.ProbeFirstRuntimeAction();
                    if (verifyPresentation)
                    {
                        window.ProbeOpenActionFocus();
                        await window.ProbeLanguageRoundtripAsync(desktop);
                    }
                    else window.ProbeGettingStartedEntry();
                    if (desktop.Args is ["--verify-hub-lese"])
                    {
                        await window.ProbeHubRuleAsync();
                        Console.WriteLine("Hub Lese: registered=true scoped=true filtered=true retained=true stale_discarded=true edit_reset=true write_denied=true");
                    }
                    if (desktop.Args is ["--verify-saved-evidence-pair", var first, var second])
                    {
                        var comparison = await window.ProbeSavedEvidenceEntry();
                        await comparison.ProbeSavedPairAsync(first, second);
                        await comparison.CloseProbePairAsync();
                    }
                    if (desktop.Args is ["--verify-saved-evidence-window", var a, var b, ..] probe)
                    {
                        var comparison = await window.ProbeSavedEvidenceEntry();
                        var rule = probe.ElementAtOrDefault(probe.Length >= 5 ? 5 : 3);
                        await comparison.ProbeAsync(a, b, rule);
                        if (rule != null)
                        {
                            Console.WriteLine("Saved reselection: held_valid_read=true missing_b=true restored_b=true late_discarded=true fresh_review=true");
                            Console.WriteLine("Timeline planner: transport=memory staged=true visible_only=true paste=true approval=true cancellation=true receipt=true");
                        }
                        if (probe.Length >= 5)
                        {
                            await comparison.ProbeRecordsAsync(b, probe[3], probe[4], rule);
                            Console.WriteLine("Saved bindings: records=true revision=true clear=true compact=true");
                        }
                        if (rule == null) comparison.Close();
                        else
                        {
                            await comparison.ProbeCloseDuringReadAsync();
                            Console.WriteLine("Saved handoff: previous=1 collapsed=true reselect_handler=true simulated_picker=true cancelled=true stale_read_discarded=true combined=true superseded_review=true gap_preserved=true cleared=true closed=true model_requests=0");
                        }
                        Console.WriteLine("Saved comparison: hub=true offline=true clear=true compact=true");
                    }
                    if (runtimeOpenCount != 1
                        || localOpenCount != 1
                        || tutorialOpenCount != 1
                        || languageOpenCount != (verifyPresentation ? 2 : 1))
                    {
                        throw new InvalidDataException(
                            $"Unexpected Hub action counts: runtime={runtimeOpenCount}, "
                            + $"local={localOpenCount}, tutorial={tutorialOpenCount}, language={languageOpenCount}");
                    }
                    if (verifyPresentation)
                    {
                        await window.ProbeHubLifetimeAsync(topology);
                        Console.WriteLine("Hub focus scope: logical_target_checks=true, "
                            + $"native_activation_required={foreground.ToString().ToLowerInvariant()}");
                        Console.WriteLine("Hub refresh focus valid: busy_fallback=true, action_return=true, "
                            + "reading_retained=true, peer_row_stable=true, pending_filter=true, "
                            + "lesson_return=true, vanished_row_retired=true, busy_return=true, "
                            + "open_action_return=true, enabled_observed=true, background_scroll=true, "
                            + "localized_row_return=true, busy_tab_order=true, busy_focus_label=true");
                        Console.WriteLine("Hub lifetime valid: stale_peers_inert=true, exact_shortcuts=true, "
                            + "preload_cancelled=true, late_success_discarded=true, late_failure_discarded=true, "
                            + "provider_cancel_recovered=true, unexpected_fault_recovered=true, timers_stopped=true, "
                            + "search_deduplicated=true, space_release_guard=true");
                    }
                    Console.WriteLine(
                        $"Hub topology valid: client_root=true, local_daemon=true, remote_daemons=2, live_topologies=3, authority_proofs=3, queue_health=true, runtime_children=6, runtime_actions=6, topology_filter=true, authority_filter=true, cross_authority_runtime_filter=true, empty_filter_state=true, filter_focus_recovery=true, refresh_all_control=true, refresh_all_single_flight=true, card_refresh_join=true, shared_refresh_policy=true, refresh_busy_state=true, refresh_completion_status=true, getting_started=true, recommended_local_action=true, guided_action_help=true, advanced_lifecycle_collapsed=true, onboarding_no_account=true, tutorial_entry=true, language_entry=true, daemon_route=true, authoritative_workspace_gate=true, shared_workspace_launch=true, retained_topology_state=true, revision_regression_fence=true, bounded_auto_refresh=true, bounded_preview=true, bounded_dynamic_text=true, independent_actions=true, legacy_remote_button=false, automation=true, open_source_core=true, core_license=MIT, core_price=free, current_core_paywall=false, account_core_gate=false, daemon_credentials_independent=true, subscription_scope=future_hosted_services_only, subscription_requires_account=true, subscription_requires_entitlement=true, login_only_elevation=false, localized_account_catalogs=7, localized_account_layouts=8, localized_hub_catalogs=7, hub_semantic_keys={DesktopHubCatalogs.KeyCount}, localized_hub_layouts=8, typed_hub_cards=true, opaque_operator_data=true, minimum_hub_layout=true, live_account_language_reprojection=true");
                    if (verifyPresentation)
                        Console.WriteLine($"Hub presentation valid: text_samples={hubTextSamples}, "
                            + "compact_viewport=true, repeat_find=true, offscreen_focus_released=true, "
                            + "language_in_place=true, tutorial_retained=true, rtl_switch=true, "
                            + "refresh_focus=true, row_reorder=true, status_paging=true, owned_keyboard_target=true");
                    finish();
                }
                catch (Exception error)
                {
                    ReportVerificationFailure(desktop, "Hub topology controls", error);
                }
            }, TimeSpan.FromMilliseconds(150));
        };
        desktop.MainWindow = window;
    }

    internal static string CreateRemoteVerificationCertificate(string directory)
    {
        var certificatePath = Path.Combine(directory, "ca.pem");
        using (var key = RSA.Create(2048))
        {
            var request = new CertificateRequest(
                "CN=Leserpent Remote Shell Verification CA",
                key,
                HashAlgorithmName.SHA256,
                RSASignaturePadding.Pkcs1);
            request.CertificateExtensions.Add(
                new X509BasicConstraintsExtension(true, false, 0, true));
            request.CertificateExtensions.Add(
                new X509KeyUsageExtension(
                    X509KeyUsageFlags.KeyCertSign | X509KeyUsageFlags.CrlSign,
                    true));
            request.CertificateExtensions.Add(
                new X509SubjectKeyIdentifierExtension(request.PublicKey, false));
            using var certificate = request.CreateSelfSigned(
                DateTimeOffset.UtcNow.AddMinutes(-1),
                DateTimeOffset.UtcNow.AddDays(1));
            File.WriteAllText(certificatePath, certificate.ExportCertificatePem());
        }
        return certificatePath;
    }

    private static void ConfigureRemoteShellVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var directory = Path.Combine(
            Path.GetTempPath(),
            $"leserpent-remote-shell-{Guid.NewGuid():N}");
        Directory.CreateDirectory(directory);
        var certificatePath = CreateRemoteVerificationCertificate(directory);
        var options = RemoteClientOptions.Create(
            "https://remote.example:9443",
            certificatePath,
            new string('r', 32),
            Path.Combine(directory, "snapshot.json"));
        var localization = DesktopLocalization.ForVerification();
        var window = new RemoteMainWindow(
            options,
            RemoteTokenSource.PlatformStore,
            localization: localization,
            startRemoteClients: false);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            RemoteRuntimeWorkspaceWindow? workspace = null;
            RemoteOrchestraWorkspaceWindow? orchestraWorkspace = null;
            try
            {
                window.ProbeTypedPresentation();
                var localizedLayoutCount = 0;
                var dialogLayoutCount = 0;
                var workspaceLayoutCount = 0;
                var orchestraLayoutCount = 0;
                var debuggerLayoutCount = 0;
                var registrationLayoutCount = 0;
                var registrationApplyCount = 0;
                var debuggerStartCount = 0;
                var debuggerPlanCount = 0;
                var debuggerApplyCount = 0;
                var debuggerPresentationCount = 0;
                var livePresentationCount = 0;
                var runtime = new RemoteRuntimeProjection
                {
                    Id = "runtime-verification",
                    Name = "Verification runtime",
                    Revision = 42,
                    RefreshStatus = RefreshStatus.Ready,
                    Tags = new RuntimeTags { Environment = "verification" },
                    Status = new RuntimeStatusSnapshot
                    {
                        StatusSource = "verification",
                    },
                };
                var registrationIntent = new RemoteRegistrationIntent(
                    runtime.Id,
                    runtime.Name,
                    "https://verification.invalid:9443",
                    "https://verification.invalid:9444",
                    "verification",
                    "fixture-a",
                    "capture");
                var registrationOperations = new RuntimeRegistrationWindowOperations(
                    (runtimeId, _, _) => Task.FromResult(new RemoteRegistrationDetails(
                        registrationIntent with { RuntimeId = runtimeId },
                        runtime.Revision)),
                    (intent, _, _) => Task.FromResult(new RemoteRegistrationPlan(
                        "gui-registration-verification",
                        RemoteRegistrationMode.Register,
                        intent,
                        expectedRevision: null,
                        plannedRevision: 43)),
                    (intent, expectedRevision, _, _) => Task.FromResult(
                        new RemoteRegistrationPlan(
                            "gui-registration-update-verification",
                            RemoteRegistrationMode.Update,
                            intent,
                            expectedRevision,
                            plannedRevision: 43)),
                    (plan, _, _) =>
                    {
                        registrationApplyCount++;
                        return Task.FromResult(new RemoteRegistrationResult(
                            plan.CommandId,
                            plan.Mode,
                            plan.Intent.RuntimeId,
                            plan.PlannedRevision));
                    });
                RemoteDebuggerSession? debuggerState = null;
                Task<PresentationAutomationResult> ApplyLivePresentation(
                    UiPresentationOperation operation,
                    CancellationToken _)
                {
                    livePresentationCount++;
                    if (operation.Kind != UiPresentationOperationKind.AssertVisible
                        || operation.NodeId != "remote-fleet")
                    {
                        throw new InvalidDataException(
                            "debugger verification dispatched an unexpected presentation");
                    }
                    return Task.FromResult(new PresentationAutomationResult(
                        true,
                        operation.NodeId,
                        PresentationAutomationFailureCode.None));
                }
                var debuggerOperations = new RemoteDebuggerWindowOperations(
                    (sessionId, program, _, _, _, _) =>
                    {
                        debuggerStartCount++;
                        debuggerState = DebuggerSessionFixture(
                            sessionId,
                            cancelled: false,
                            livePresentation: program.Contains(
                                "ui.assert_visible",
                                StringComparison.Ordinal));
                        return Task.FromResult(debuggerState);
                    },
                    (_, requestedSessionId, _) =>
                    {
                        if (debuggerState is null
                            || debuggerState.Projection.SessionId != requestedSessionId)
                        {
                            throw new InvalidDataException(
                                "debugger verification query changed session identity");
                        }
                        return Task.FromResult<IReadOnlyList<RemoteDebuggerSession>>(
                            [debuggerState]);
                    },
                    (session, _, _) =>
                    {
                        debuggerPlanCount++;
                        return Task.FromResult(new RemoteDebuggerCancelPlan(
                            "gui-debugger-verification",
                            session.Projection.SessionId,
                            session.Projection.Revision,
                            session));
                    },
                    (plan, _, _) =>
                    {
                        debuggerApplyCount++;
                        debuggerState = DebuggerSessionFixture(
                            plan.SessionId,
                            cancelled: true);
                        return Task.FromResult(new RemoteDebuggerCancelResult(
                            plan.CommandId,
                            debuggerState,
                            1_700_000_000_000));
                    },
                    (session, outcome, _, _) =>
                    {
                        debuggerPresentationCount++;
                        if (!outcome.Applied
                            || outcome.NodeId != "remote-fleet"
                            || session.PendingPresentation?.Kind
                                != UiPresentationOperationKind.AssertVisible)
                        {
                            throw new InvalidDataException(
                                "debugger verification acknowledgement drifted");
                        }
                        debuggerState = DebuggerSessionFixture(
                            session.Projection.SessionId,
                            cancelled: false,
                            livePresentation: false,
                            completed: true);
                        return Task.FromResult(new RemoteDebuggerPresentationResult(
                            session.Projection.PendingEffect!.EffectId,
                            true,
                            debuggerState,
                            1_700_000_000_001));
                    });
                workspace = new RemoteRuntimeWorkspaceWindow(
                    options,
                    runtime,
                    "verification-principal",
                    _ => { },
                    localization);
                orchestraWorkspace = new RemoteOrchestraWorkspaceWindow(
                    options,
                    "verification-principal",
                    localization,
                    startLoading: false);
                foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                    locale => locale.BuiltIn))
                {
                    localization.SetPreference(locale.Locale);
                    await Dispatcher.UIThread.InvokeAsync(
                        () => { },
                        DispatcherPriority.Background);
                    window.ProbeLocalizedPresentation(
                        DesktopRemoteShellCatalogs.Format(
                            localization,
                            "title",
                            options.Endpoint.Authority),
                        DesktopRemoteShellCatalogs.Format(
                            localization,
                            "feed.live",
                            42),
                        DesktopRemoteShellCatalogs.Format(
                            localization,
                            "feed.revision",
                            42),
                        DesktopRemoteShellCatalogs.Format(
                            localization,
                            "health.queue",
                            3,
                            16),
                        DesktopRemotePresentation.Credential(
                            RemoteTokenSource.PlatformStore).Label.Resolve(localization),
                        DesktopRemoteOperationCatalogs.Format(
                            localization,
                            "status.operation_failed",
                            "fixture"));
                    window.VerifyLayoutEnvelope();
                    localizedLayoutCount++;

                    var confirmation = new RuntimeRefreshConfirmationWindow(
                        runtime,
                        refreshCapabilities: locale.Locale != "en",
                        localization,
                        _ => Task.FromResult("runtime refresh verification"));
                    confirmation.VerifyLayoutEnvelope();
                    confirmation.Close();

                    var form = new UiForm
                    {
                        Title = new LocalizedText
                        {
                            Key = "runtime.deploy.form.title",
                            Fallback = "Confirm remote deployment",
                        },
                        SubmitLabel = new LocalizedText
                        {
                            Key = "runtime.deploy.form.submit",
                            Fallback = "Deploy pipeline",
                        },
                        Fields =
                        [
                            new UiFormField
                            {
                                Key = "pipeline_kind",
                                Label = new LocalizedText
                                {
                                    Key = "runtime.deploy.form.pipeline_kind",
                                    Fallback = "Pipeline kind",
                                },
                                Placeholder = new LocalizedText
                                {
                                    Key = "runtime.deploy.form.pipeline_kind.placeholder",
                                    Fallback = "http/request",
                                },
                                Required = true,
                                MaxLength = 96,
                                InputKind = UiFormInputKind.PathToken,
                            },
                        ],
                    };
                    var parameterized = new ParameterizedActionFormWindow(
                        form,
                        DesktopRemoteOperationCatalogs.Format(
                            localization,
                            "deployment.context",
                            runtime.Name,
                            runtime.Id,
                            runtime.Revision),
                        DesktopRemoteOperationCatalogs.Resolve(
                            localization,
                            "deployment.warning"),
                        localization,
                        (_, _) => Task.FromResult("deployment verification"));
                    parameterized.VerifyLayoutEnvelope();
                    parameterized.Close();
                    dialogLayoutCount += 2;

                    workspace.ProbeLocalizedPresentation();
                    workspace.VerifyLayoutEnvelope();
                    workspaceLayoutCount++;

                    orchestraWorkspace.ProbeProjection();
                    orchestraWorkspace.VerifyAccessibility();
                    orchestraWorkspace.VerifyLayoutEnvelope();
                    orchestraLayoutCount++;
                    var debugger = new RemoteDebuggerWindow(
                        debuggerOperations,
                        options.Endpoint.Authority,
                        "verification-principal",
                        localization,
                        ApplyLivePresentation);
                    debugger.ProbeLocalizedPresentation();
                    debugger.VerifyAccessibility();
                    debugger.VerifyLayoutEnvelope();
                    debugger.Close();
                    debuggerLayoutCount++;
                    var registration = new RuntimeRegistrationWindow(
                        registrationOperations,
                        "verification-principal",
                        localization,
                        closeAfterApply: false);
                    registration.ProbeLocalizedPresentation();
                    registration.VerifyAccessibility();
                    registration.VerifyLayoutEnvelope();
                    registration.ProbeMutationAvailabilityFence();
                    registration.Close();
                    var registrationUpdate = new RuntimeRegistrationWindow(
                        registrationOperations,
                        "verification-principal",
                        localization,
                        runtime.Id,
                        closeAfterApply: false);
                    registrationUpdate.ProbeLocalizedPresentation();
                    registrationUpdate.VerifyAccessibility();
                    registrationUpdate.VerifyLayoutEnvelope();
                    registrationUpdate.Close();
                    registrationLayoutCount += 2;
                    var cleanup = new OrchestraConfirmationWindow(
                        runtime.Id,
                        OrchestraConfirmationKind.Cleanup,
                        localization);
                    cleanup.VerifyLayoutEnvelope();
                    cleanup.Close(false);
                    var cancel = new OrchestraConfirmationWindow(
                        "orun-verification",
                        OrchestraConfirmationKind.Cancel,
                        localization);
                    cancel.VerifyLayoutEnvelope();
                    cancel.Close(false);
                    var debuggerCancel = new DebuggerCancelConfirmationWindow(
                        "debugger-verification",
                        "effect-verification",
                        localization);
                    debuggerCancel.VerifyLayoutEnvelope();
                    debuggerCancel.Close(false);
                    dialogLayoutCount += 3;
                }
                if (localizedLayoutCount != 8
                    || dialogLayoutCount != 40
                    || workspaceLayoutCount != 8
                    || orchestraLayoutCount != 8
                    || debuggerLayoutCount != 8
                    || registrationLayoutCount != 16)
                {
                    throw new InvalidDataException(
                        "remote shell localized layout coverage drifted");
                }
                localization.SetPreference("en");
                var registrationWorkflow = new RuntimeRegistrationWindow(
                    registrationOperations,
                    "verification-principal",
                    localization,
                    closeAfterApply: false);
                await registrationWorkflow.ProbeRegisterWorkflowAsync("zh-CN");
                registrationWorkflow.Close();
                if (registrationApplyCount != 1)
                {
                    throw new InvalidDataException(
                        "runtime registration confirmation submitted an unexpected count");
                }
                var debuggerWorkflow = new RemoteDebuggerWindow(
                    debuggerOperations,
                    options.Endpoint.Authority,
                    "verification-principal",
                    localization,
                    ApplyLivePresentation);
                await debuggerWorkflow.ProbeWorkflowAsync();
                debuggerWorkflow.Close();
                var debuggerLiveWorkflow = new RemoteDebuggerWindow(
                    debuggerOperations,
                    options.Endpoint.Authority,
                    "verification-principal",
                    localization,
                    ApplyLivePresentation);
                await debuggerLiveWorkflow.ProbeLiveWorkflowAsync();
                debuggerLiveWorkflow.Close();
                if (debuggerStartCount != 2
                    || debuggerPlanCount != 1
                    || debuggerApplyCount != 1
                    || debuggerPresentationCount != 1
                    || livePresentationCount != 1)
                {
                    throw new InvalidDataException(
                        "debugger workflow submitted an unexpected operation count");
                }
                Console.WriteLine(
                    "remote shell controls valid: typed_feed=true, typed_health=true, opaque_feed_detail=true, localized_remote_shell_catalogs=7, localized_remote_operation_catalogs=7, localized_runtime_workspace_catalogs=7, localized_orchestra_catalogs=7, localized_debugger_catalogs=7, localized_registration_catalogs=7, shell_semantic_keys=56, operation_semantic_keys=57, workspace_semantic_keys=78, orchestra_semantic_keys=72, debugger_semantic_keys=33, registration_semantic_keys=49, localized_layouts=8, compact_layout=true, wide_layout=true, localized_dialog_layouts=40, localized_workspace_layouts=8, localized_orchestra_layouts=8, localized_debugger_layouts=8, localized_registration_layouts=16, workspace_instances=1, orchestra_instances=1, debugger_instances=2, native_plans=true, rust_control=true, guided_read_only=true, queued_cancel=true, durable_retry=true, debugger_vm_projection=true, debugger_dry_run=true, debugger_cancel_audit=true, debugger_live_presentation=true, debugger_presentation_reentry=true, registration_dry_run=true, registration_revision_fence=true, registration_confirmation=true, registration_mutation_fence=true, live_language_reprojection=true, workspace_live_language_reprojection=true, orchestra_live_language_reprojection=true, debugger_live_language_reprojection=true, registration_live_language_reprojection=true, network_started=false");
                window.Close();
            }
            catch (Exception error)
            {
                ReportVerificationFailure(desktop, "remote shell controls", error);
            }
            finally
            {
                workspace?.Close();
                orchestraWorkspace?.Close();
            }
        };
        window.Closed += (_, _) =>
        {
            try
            {
                Directory.Delete(directory, recursive: true);
            }
            catch (IOException)
            {
                // Verification cleanup is best-effort after all handles close.
            }
            desktop.Shutdown(0);
        };
        desktop.MainWindow = window;
    }

    private static RemoteDebuggerSession DebuggerSessionFixture(
        string sessionId,
        bool cancelled,
        bool livePresentation = false,
        bool completed = false)
    {
        var terminal = cancelled || completed;
        var revision = terminal ? 2UL : 1UL;
        var pending = terminal
            ? null
            : new RemoteDebuggerPendingEffect(
                "effect-verification",
                livePresentation ? "ui_assert_visible" : "runtime_list",
                null);
        var children = new List<UiNode>
        {
            new()
            {
                Id = $"debug-{sessionId}-title",
                Kind = UiNodeKind.Heading,
                Text = new LocalizedText
                {
                    Key = "debugger.title",
                    Fallback = "Leselang debugger",
                },
                Accessibility = new Accessibility(),
                Children = [],
            },
        };
        if (!terminal)
        {
            children.Add(new UiNode
            {
                Id = $"debug-{sessionId}-cancel",
                Kind = UiNodeKind.Action,
                Text = new LocalizedText
                {
                    Key = "debugger.cancel",
                    Fallback = "Cancel effect",
                },
                Accessibility = new Accessibility
                {
                    Label = new LocalizedText
                    {
                        Key = "debugger.cancel",
                        Fallback = "Cancel pending debugger effect",
                    },
                },
                Action = new UiAction
                {
                    Kind = ActionKind.DebuggerCancel,
                    SessionId = sessionId,
                },
                Children = [],
            });
        }
        return new RemoteDebuggerSession(
            new RemoteDebuggerProjection(
                revision,
                sessionId,
                cancelled
                    ? RemoteDebuggerState.Cancelled
                    : completed
                        ? RemoteDebuggerState.Completed
                    : RemoteDebuggerState.WaitingEffect,
                1,
                9_999,
                terminal ? null : 300_000,
                pending,
                [],
                null),
            new UiDocument
            {
                SchemaVersion = 1,
                Revision = revision,
                Root = new UiNode
                {
                    Id = $"debug-{sessionId}",
                    Kind = UiNodeKind.DebuggerWorkspace,
                    DebuggerSessionId = sessionId,
                    Accessibility = new Accessibility
                    {
                        Label = new LocalizedText
                        {
                            Key = "debugger.workspace",
                            Fallback = "Leselang debugger workspace",
                        },
                    },
                    Children = children,
                },
            },
            livePresentation && !terminal
                ? new UiPresentationOperation
                {
                    Kind = UiPresentationOperationKind.AssertVisible,
                    NodeId = "remote-fleet",
                }
                : null);
    }

    private static void ConfigureTutorialVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        desktop.ShutdownMode = ShutdownMode.OnExplicitShutdown;
        var finish = BeginWindowVerification(desktop);
        var localization = DesktopLocalization.ForVerification();
        var window = new DesktopTutorialWindow(localization);
        window.Width = window.MinWidth;
        window.Height = window.MinHeight;
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += (_, _) => Dispatcher.UIThread.Post(async () =>
        {
            try
            {
                await VerifyTutorialAsync();
                finish();
            }
            catch (Exception error)
            {
                ReportVerificationFailure(desktop, "desktop tutorial", error);
            }
        }, DispatcherPriority.Background);
        desktop.MainWindow = window;

        async Task VerifyTutorialAsync()
        {
            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(window, window.Lesson.CurrentStepButton);
            window.Lesson.VerifyAccessibility();
            window.Lesson.ProbeNavigationContract();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                localization.SetPreference(locale.Locale);
                window.Lesson.ProbeLocalizedPresentation();
                window.Lesson.VerifyAccessibility();
                window.Lesson.VerifyLayoutEnvelope();
                localizedLayoutCount++;
            }
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "desktop tutorial localized layout coverage drifted");
            }
            var reading = await DesktopReadingWindowProbe.VerifySamplesAsync(window);
            Console.WriteLine(
                "desktop tutorial valid: offline=true, read_only=true, steps=6, direct_navigation=true, previous_next=true, keyboard=true, focus_follows_step=true, lesson_scroll_reset=true, automation_ids=10, automation_names=10, help_texts=10, contrast=true, localized_tutorial_catalogs=7, tutorial_semantic_keys=61, localized_layouts=8, localized_step_layouts=48, localized_accessibility=true, live_language_reprojection=true, tab_order=true, visible_focus=true, " + reading);
        }
    }

    private static void ConfigureLanguageVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        desktop.ShutdownMode = ShutdownMode.OnExplicitShutdown;
        var finish = BeginWindowVerification(desktop);
        var appliedCount = 0;
        var localization = DesktopLocalization.ForVerification(
            DesktopLocalization.SystemPreference,
            "en-US");
        var window = new DesktopLanguageWindow(localization, () => appliedCount++);
        window.Width = window.MinWidth;
        window.Height = window.MinHeight;
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += (_, _) =>
        {
            DispatcherTimer.RunOnce(async () =>
            {
                try
                {
                    await DesktopReadingWindowProbe.AwaitInitialFocusAsync(window, window.Form.LanguageChoice);
                    window.Form.VerifyAccessibility();
                    window.Form.VerifyLayoutEnvelope();
                    window.Form.ProbeFeedbackNavigation();
                    var reading = await DesktopReadingWindowProbe.VerifySamplesAsync(window);
                    var localizationDispatch = new TaskCompletionSource<bool>(
                        TaskCreationOptions.RunContinuationsAsynchronously);
                    EventHandler dispatchProbe = (_, _) => localizationDispatch.TrySetResult(
                        Dispatcher.UIThread.CheckAccess());
                    localization.Changed += dispatchProbe;
                    try
                    {
                        await Task.Run(() => localization.SetPreference("de"));
                        if (!await localizationDispatch.Task.WaitAsync(
                                TimeSpan.FromSeconds(2)))
                        {
                            throw new InvalidDataException(
                                "desktop localization notified controls outside the UI thread");
                        }
                    }
                    finally
                    {
                        localization.Changed -= dispatchProbe;
                        localization.SetPreference(DesktopLocalization.SystemPreference);
                    }
                    foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                        locale => locale.BuiltIn))
                    {
                        var localizedWindow = new DesktopLanguageWindow(
                            DesktopLocalization.ForVerification(locale.Locale),
                            () => { });
                        localizedWindow.Form.VerifyAccessibility();
                        localizedWindow.Form.VerifyLayoutEnvelope();
                        localizedWindow.Form.ProbeLocalizedFailurePresentation();
                    }
                    var packRoot = Path.Combine(
                        Path.GetTempPath(),
                        $"leserpent-language-controls-{Guid.NewGuid():N}");
                    var cancellationRoot = Path.Combine(
                        Path.GetTempPath(),
                        $"leserpent-language-cancellation-{Guid.NewGuid():N}");
                    var packAppliedCount = 0;
                    var cancellationAppliedCount = 0;
                    try
                    {
                        var packLocalization =
                            DesktopLocalization.ForLanguagePackVerification(packRoot);
                        var payload =
                            DesktopLanguagePackStore.VerificationPayload("pt-BR");
                        var officialPayload =
                            DesktopLanguagePackStore.OfficialVerificationPayload("pt-BR");
                        var digest = Convert.ToHexString(SHA256.HashData(officialPayload))
                            .ToLowerInvariant();
                        var source = new DesktopLanguagePackSource(
                            "daemon-language-verification",
                            "Verification authority",
                            new Uri("https://language.example:9443/"),
                            "/verification/ca.pem");
                        var download = new DesktopLanguagePackDownload(
                            source.SourceId, "pt-BR", DesktopLanguagePackStore.OfficialPackVersion,
                            digest, officialPayload);
                        var packWindow = new DesktopLanguageWindow(
                            packLocalization,
                            () => packAppliedCount++,
                            [source],
                            async (selectedSource, locale, cancellationToken) =>
                            {
                                await Task.Yield();
                                cancellationToken.ThrowIfCancellationRequested();
                                if (selectedSource != source || locale != "pt-BR")
                                {
                                    throw new InvalidDataException(
                                        "desktop language-pack download routed to the wrong source");
                                }
                                return download;
                            });
                        packWindow.Width = packWindow.MinWidth;
                        packWindow.Height = packWindow.MinHeight;
                        packWindow.Show(window);
                        try
                        {
                            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(packWindow, packWindow.Form.LanguageChoice);
                            packWindow.Form.VerifyAccessibility();
                            packWindow.Form.ProbeLanguagePackContract(payload);
                            await packWindow.Form.ProbeLanguagePackDownloadContractAsync();
                            packWindow.Form.VerifyLayoutEnvelope();
                        }
                        finally
                        {
                            packWindow.Close();
                        }
                        var cancellationLocalization =
                            DesktopLocalization.ForLanguagePackVerification(
                                cancellationRoot);
                        await DesktopLanguageForm.ProbeLateDownloadAsync(
                            window, cancellationRoot, cancellationLocalization, source, download);
                        var attempt = 0;
                        var cancellationWindow = new DesktopLanguageWindow(
                            cancellationLocalization,
                            () => cancellationAppliedCount++,
                            [source],
                            async (_, _, cancellationToken) =>
                            {
                                if (++attempt <= 2)
                                {
                                    await Task.Yield();
                                    if (attempt == 1) throw new TaskCanceledException("Offline timeout fixture");
                                    throw new OperationCanceledException("Offline provider cancellation");
                                }
                                await Task.Delay(
                                    Timeout.InfiniteTimeSpan,
                                    cancellationToken);
                                throw new InvalidOperationException(
                                    "cancelled language-pack download resumed");
                            });
                        cancellationWindow.Width = cancellationWindow.MinWidth;
                        cancellationWindow.Height = cancellationWindow.MinHeight;
                        cancellationWindow.Show(window);
                        try
                        {
                            await DesktopReadingWindowProbe.AwaitInitialFocusAsync(
                                cancellationWindow, cancellationWindow.Form.LanguageChoice);
                            await cancellationWindow.Form
                                .ProbeLanguagePackCancellationContractAsync("it");
                            if (cancellationWindow.IsVisible || attempt != 3)
                                throw new InvalidDataException("Keyboard cancellation did not close the pack window");
                        }
                        finally
                        {
                            if (cancellationWindow.IsVisible) cancellationWindow.Close();
                        }
                    }
                    finally
                    {
                        if (Directory.Exists(packRoot))
                        {
                            Directory.Delete(packRoot, true);
                        }
                        if (Directory.Exists(cancellationRoot))
                        {
                            Directory.Delete(cancellationRoot, true);
                        }
                    }
                    var shortcutCount = 0;
                    var shortcutWindow = new DesktopLanguageWindow(
                        DesktopLocalization.ForVerification(DesktopLocalization.SystemPreference),
                        () => shortcutCount++);
                    shortcutWindow.Show(window);
                    await DesktopReadingWindowProbe.AwaitInitialFocusAsync(shortcutWindow, shortcutWindow.Form.LanguageChoice);
                    shortcutWindow.Form.ProbeSelectionContract(viaShortcut: true);
                    if (shortcutCount != 1 || shortcutWindow.IsVisible)
                        throw new InvalidDataException("Language shortcut did not apply exactly once");
                    window.Form.ProbeSelectionContract();
                    var semanticSamples = new Dictionary<string, string>
                    {
                        ["zh-CN"] = "远程 runtime",
                        ["zh-TW"] = "遠端 runtimes",
                        ["ja"] = "リモート runtimes",
                        ["es"] = "Runtimes remotos",
                        ["de"] = "Remote-Runtimes",
                        ["fr"] = "Runtimes distants",
                        ["ko"] = "원격 runtime",
                    };
                    foreach (var sample in semanticSamples)
                    {
                        var localized = DesktopLocalization.ForVerification(sample.Key);
                        var renderer = new AvaloniaDocumentRenderer(
                            _ => { },
                            localized.Resolve);
                        renderer.Mount(new UiDocument
                        {
                            SchemaVersion = 1,
                            Revision = 1,
                            Root = new UiNode
                            {
                                Id = $"localized-verification-title-{sample.Key}",
                                Kind = UiNodeKind.Heading,
                                Text = new LocalizedText
                                {
                                    Key = "remote.title",
                                    Fallback = "Remote runtimes",
                                },
                                Accessibility = new Accessibility
                                {
                                    Label = new LocalizedText
                                    {
                                        Key = "remote.title",
                                        Fallback = "Remote runtimes",
                                    },
                                },
                                Children = [],
                            },
                        });
                        if (renderer.Surface.Content is not TextBlock title
                            || title.Text != sample.Value
                            || AutomationProperties.GetName(title) != sample.Value)
                        {
                            throw new InvalidDataException(
                                $"localized UI-IR did not reach its native control for {sample.Key}");
                        }
                    }
                    if (appliedCount != 1
                        || packAppliedCount != 3
                        || cancellationAppliedCount != 0)
                    {
                        throw new InvalidDataException(
                            "desktop language controls did not apply their exact mutation count");
                    }
                    Console.WriteLine(
                        "desktop language controls valid: official_locales=30, complete_builtin_locales=8, builtin_shell_catalogs=8, builtin_layouts=8, builtin_semantic_catalogs=7, builtin_ui_ir_controls=7, system_choice=true, persistent_preference=true, live_apply=true, ui_thread_notifications=true, localized_failure_states=8, language_pack_install=true, language_pack_catalog_download=true, language_pack_source_select=true, language_pack_close_cancellation=true, language_pack_remove=true, language_pack_focus=true, language_pack_status=true, language_pack_applied_mutations=3, english_fallback=true, zh_cn_core=true, zh_cn_tutorial_complete=true, builtin_tutorial_complete=true, rtl=true, language_review=true, shortcut_guard=true, automation_ids=11, automation_names=11, contrast=true, tab_order=true, visible_focus=true, live_feedback_reset=true, "
                        + "provider_cancel_retry=true, late_pack_success_ignored=true, late_pack_failure_ignored=true, " + reading);
                    finish();
                }
                catch (Exception error)
                {
                    ReportVerificationFailure(
                        desktop,
                        "desktop language controls",
                        error);
                }
            }, TimeSpan.FromMilliseconds(100));
        };
        desktop.MainWindow = window;
    }

    private static void ConfigureRemoteWindow(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        string? resolvedToken = null;
        try
        {
            var remote = ParseRemoteArguments(desktop.Args)
                ?? throw new InvalidDataException(
                    "usage: --remote HTTPS_ORIGIN --remote-ca CA_PATH [--remote-cache CACHE_PATH]");
            var endpoint = RemoteClientOptions.ParseEndpoint(remote.Endpoint);
            var token = RemoteTokenResolver.Resolve(endpoint);
            resolvedToken = token.Value;
            var options = RemoteClientOptions.Create(
                remote.Endpoint,
                Path.GetFullPath(remote.Certificate),
                token.Value,
                remote.Cache is null ? null : Path.GetFullPath(remote.Cache));
            var window = new RemoteMainWindow(
                options,
                token.Source,
                localization: DesktopLanguage());
            RegisterMainWindowLifecycle(desktop, window);
            desktop.MainWindow = window;
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var description = StartupFailure.Describe(
                error,
                resolvedToken,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            Console.Error.WriteLine($"Leserpent remote startup failed: {description}");
            var window = new StartupErrorWindow(description, DesktopLanguage());
            RegisterMainWindowLifecycle(desktop, window);
            window.Closed += (_, _) => desktop.Shutdown(StartupFailure.ExitCode);
            desktop.MainWindow = window;
        }
    }

    private static void ConfigureBootstrapControlVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var submitCount = 0;
        var inspectCount = 0;
        var bindCount = 0;
        var promoteCount = 0;
        var localization = DesktopLocalization.ForVerification();
        var target = new RemoteBootstrapSnapshot(
            "bootstrap-verification",
            "planned",
            "ssh",
            "target.example",
            22,
            true,
            null,
            null,
            null,
            null,
            null,
            false);
        var authorities = new[]
        {
            new BootstrapAuthorityOption(
                "daemon-verification",
                "Verification authority",
                "https://controller.example:9443",
                true),
        };
        var operations = new BootstrapHubOperations(
                (_, intent, _) =>
                {
                    submitCount++;
                    target = target with { BootstrapId = intent.BootstrapId };
                    return Task.FromResult(target);
                },
                (_, bootstrapId, _, _) =>
                {
                    inspectCount++;
                    target = target with
                    {
                        BootstrapId = bootstrapId,
                        Phase = "bootstrapped",
                        DaemonId = "daemon-target",
                        Endpoint = "https://target.example:9443",
                        SessionCredentialHandle = "vault:leserpentd:target",
                        TrustCredentialHandle = "vault:leserpent-ca:target",
                    };
                    return Task.FromResult(target);
                },
                (_, bootstrapId, _, _) =>
                {
                    bindCount++;
                    target = target with
                    {
                        BootstrapId = bootstrapId,
                        Phase = "session_bound",
                        BootstrapCredentialPresent = false,
                        MutationAuthorized = true,
                    };
                    return Task.FromResult(target);
                },
                (_, state, _) =>
                {
                    if (state is not { Phase: "session_bound", MutationAuthorized: true })
                    {
                        throw new InvalidDataException(
                            "bootstrap controls promoted an unbound session");
                    }
                    promoteCount++;
                    return Task.CompletedTask;
                });
        var window = new BootstrapDeploymentWindow(
            authorities,
            operations,
            localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new BootstrapDeploymentWindow(
                    authorities,
                    operations,
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopBootstrapDeploymentCatalogs.Resolve(localized, "title"),
                    DesktopBootstrapDeploymentCatalogs.Resolve(localized, "heading"),
                    DesktopBootstrapDeploymentCatalogs.Resolve(localized, "deploy"),
                    DesktopBootstrapDeploymentCatalogs.Resolve(
                        localized,
                        "phase.not_submitted"),
                    DesktopBootstrapDeploymentCatalogs.Resolve(
                        localized,
                        "status.initial"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent / 部署 daemon",
                "部署 daemon 权威端",
                "部署 leserpentd",
                "尚未提交",
                "请选择一个现有 daemon 权威端来执行部署。");
            localization.SetPreference("en");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "bootstrap deployment localized layout coverage drifted");
            }
            await window.ProbeConfirmationFenceAsync();
            if (submitCount != 0)
            {
                throw new InvalidDataException(
                    "bootstrap controls submitted without explicit confirmation");
            }
            await window.ProbeWorkflowAsync("zh-CN");
            if (submitCount != 1 || inspectCount != 1 || bindCount != 1 || promoteCount != 1)
            {
                throw new InvalidDataException(
                    "bootstrap controls did not preserve the submit-inspect-bind-promote sequence");
            }
            await BootstrapDeploymentWindow.ProbeLateCompletionCloseFenceAsync(authorities);
            Console.WriteLine(
                "bootstrap controls valid: controls=12, authority_scoped=true, opaque_ssh_handle=true, explicit_confirmation=true, unconfirmed_submit_blocked=true, submit=true, inspect=true, bind=true, phase_gated=true, polling=true, mutation_authorized=true, local_promotion=true, automation=true, localized_bootstrap_catalogs=7, localized_layouts=8, live_language_reprojection=true, late_completion_close_fence=true, polling_restart_after_close=false, settled_lifetime_disposal=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureProvisioningControlVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var reconcileCount = 0;
        RemoteProvisioningIntent? acceptedIntent = null;
        var localization = DesktopLocalization.ForVerification();
        var authorities = new[]
        {
            new BootstrapAuthorityOption(
                "daemon-verification",
                "Verification authority",
                "https://controller.example:9443",
                false),
        };
        var operations = new ProvisioningHubOperations((_, intent, _) =>
        {
            reconcileCount++;
            acceptedIntent ??= intent;
            if (acceptedIntent != intent)
            {
                throw new InvalidDataException(
                    "provisioning controls changed identity while observing progress");
            }
            return Task.FromResult(reconcileCount == 1
                ? new RemoteProvisioningSnapshot(
                    intent.ProvisioningId,
                    intent.RuntimeId,
                    "planned",
                    "ssh",
                    intent.Host,
                    intent.Port,
                    true,
                    null,
                    null,
                    null,
                    null,
                    false)
                : new RemoteProvisioningSnapshot(
                    intent.ProvisioningId,
                    intent.RuntimeId,
                    "runtime_registered",
                    "ssh",
                    intent.Host,
                    intent.Port,
                    false,
                    "https://runtime.example:9444",
                    "vault:gewyvern:runtime-api",
                    "vault:gewyvern-ca:runtime-ca",
                    null,
                    true));
        });
        var window = new GewyvernProvisioningWindow(
            authorities,
            operations,
            localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new GewyvernProvisioningWindow(
                    authorities,
                    operations,
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopProvisioningCatalogs.Resolve(localized, "title"),
                    DesktopProvisioningCatalogs.Resolve(localized, "heading"),
                    DesktopProvisioningCatalogs.Resolve(localized, "submit"),
                    DesktopProvisioningCatalogs.Resolve(
                        localized,
                        "phase.not_submitted"),
                    DesktopProvisioningCatalogs.Resolve(
                        localized,
                        "status.initial"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent / 部署 gewyvern",
                "安装并注册 gewyvern",
                "部署 gewyvern",
                "尚未提交",
                "请选择将拥有此 gewyvern runtime 的 daemon 权威端。");
            localization.SetPreference("en");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "gewyvern provisioning localized layout coverage drifted");
            }
            await window.ProbeConfirmationFenceAsync();
            if (reconcileCount != 0)
            {
                throw new InvalidDataException(
                    "provisioning controls submitted without explicit confirmation");
            }
            await window.ProbeWorkflowAsync("zh-CN");
            await window.ProbeObservationLimitAsync("de");
            if (reconcileCount != 2 || acceptedIntent is null)
            {
                throw new InvalidDataException(
                    "provisioning controls did not preserve submit-observe identity");
            }
            await GewyvernProvisioningWindow.ProbeLateCompletionCloseFenceAsync(authorities);
            Console.WriteLine(
                "provisioning controls valid: controls=12, authority_scoped=true, opaque_ssh_handle=true, explicit_confirmation=true, unconfirmed_submit_blocked=true, stable_identity=true, bounded_polling=30, observation_limit_no_reconcile=true, terminal_state=true, retry_guidance=true, automation=true, localized_provisioning_catalogs=7, localized_layouts=8, live_language_reprojection=true, late_completion_close_fence=true, polling_restart_after_close=false, settled_lifetime_disposal=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureRetirementControlVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var reconcileCount = 0;
        RemoteRetirementIntent? acceptedIntent = null;
        var localization = DesktopLocalization.ForVerification();
        var authorities = new[]
        {
            new BootstrapAuthorityOption(
                "daemon-verification",
                "Verification authority",
                "https://controller.example:9443",
                false),
        };
        var operations = new RetirementHubOperations((_, intent, _) =>
        {
            reconcileCount++;
            acceptedIntent ??= intent;
            if (acceptedIntent != intent)
            {
                throw new InvalidDataException(
                    "retirement controls changed identity while observing progress");
            }
            return Task.FromResult(reconcileCount == 1
                ? new RemoteRetirementSnapshot(
                    intent.RetirementId,
                    intent.ProvisioningId,
                    intent.RuntimeId,
                    "planned",
                    "ssh",
                    intent.Host,
                    intent.Port,
                    true,
                    false,
                    true,
                    null)
                : new RemoteRetirementSnapshot(
                    intent.RetirementId,
                    intent.ProvisioningId,
                    intent.RuntimeId,
                    "runtime_unregistered",
                    "ssh",
                    intent.Host,
                    intent.Port,
                    false,
                    true,
                    false,
                    null));
        });
        var window = new GewyvernRetirementWindow(
            authorities,
            operations,
            localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new GewyvernRetirementWindow(
                    authorities,
                    operations,
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopRetirementCatalogs.Resolve(localized, "title"),
                    DesktopRetirementCatalogs.Resolve(localized, "heading"),
                    DesktopRetirementCatalogs.Resolve(localized, "submit"),
                    DesktopRetirementCatalogs.Resolve(
                        localized,
                        "phase.not_submitted"),
                    DesktopRetirementCatalogs.Resolve(
                        localized,
                        "status.initial"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent / 退役 gewyvern",
                "停止、移除并注销",
                "退役 gewyvern",
                "尚未提交",
                "请选择拥有此已注册 runtime 的 daemon 权威端。");
            localization.SetPreference("en");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "gewyvern retirement localized layout coverage drifted");
            }
            await window.ProbeConfirmationFenceAsync();
            if (reconcileCount != 0)
            {
                throw new InvalidDataException(
                    "retirement controls submitted without explicit confirmation");
            }
            await window.ProbeWorkflowAsync("zh-CN");
            await window.ProbeObservationLimitAsync("de");
            if (reconcileCount != 2 || acceptedIntent is null)
            {
                throw new InvalidDataException(
                    "retirement controls did not preserve submit-observe identity");
            }
            await GewyvernRetirementWindow.ProbeLateCompletionCloseFenceAsync(authorities);
            Console.WriteLine(
                "retirement controls valid: controls=13, authority_scoped=true, provisioning_bound=true, opaque_ssh_handle=true, explicit_confirmation=true, unconfirmed_submit_blocked=true, stable_identity=true, bounded_polling=30, observation_limit_no_reconcile=true, terminal_state=true, failure_preserves_registration=true, retry_guidance=true, automation=true, localized_retirement_catalogs=7, localized_layouts=8, live_language_reprojection=true, late_completion_close_fence=true, polling_restart_after_close=false, settled_lifetime_disposal=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureDaemonRetirementControlVerification(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var reconcileCount = 0;
        RemoteDaemonRetirementIntent? acceptedIntent = null;
        var localization = DesktopLocalization.ForVerification();
        var authorities = new[]
        {
            new BootstrapAuthorityOption(
                "daemon-verification",
                "Verification authority",
                "https://controller.example:9443",
                false),
        };
        var operations = new DaemonRetirementHubOperations((_, intent, _) =>
        {
            reconcileCount++;
            acceptedIntent ??= intent;
            if (acceptedIntent != intent)
            {
                throw new InvalidDataException(
                    "daemon retirement controls changed identity while observing progress");
            }
            return Task.FromResult(reconcileCount == 1
                ? new RemoteDaemonRetirementSnapshot(
                    intent.RetirementId,
                    intent.BootstrapId,
                    "daemon-target",
                    "planned",
                    "ssh",
                    "daemon.example",
                    22,
                    new string('a', 64),
                    "system",
                    true,
                    false,
                    null)
                : new RemoteDaemonRetirementSnapshot(
                    intent.RetirementId,
                    intent.BootstrapId,
                    "daemon-target",
                    "service_retired",
                    "ssh",
                    "daemon.example",
                    22,
                    new string('a', 64),
                    "system",
                    false,
                    true,
                    null));
        });
        var window = new DaemonRetirementWindow(
            authorities,
            operations,
            localization);
        RegisterMainWindowLifecycle(desktop, window);
        window.Opened += async (_, _) =>
        {
            window.VerifyAccessibility();
            window.VerifyLayoutEnvelope();
            var localizedLayoutCount = 0;
            foreach (var locale in DesktopLocalization.OfficialLocales.Where(
                locale => locale.BuiltIn))
            {
                var localized = DesktopLocalization.ForVerification(locale.Locale);
                var localizedWindow = new DaemonRetirementWindow(
                    authorities,
                    operations,
                    localized);
                localizedWindow.VerifyAccessibility();
                localizedWindow.VerifyLayoutEnvelope();
                localizedWindow.ProbeLocalizedPresentation(
                    DesktopDaemonRetirementCatalogs.Resolve(localized, "title"),
                    DesktopDaemonRetirementCatalogs.Resolve(localized, "heading"),
                    DesktopDaemonRetirementCatalogs.Resolve(localized, "submit"),
                    DesktopDaemonRetirementCatalogs.Resolve(
                        localized,
                        "phase.not_submitted"),
                    DesktopDaemonRetirementCatalogs.Resolve(
                        localized,
                        "status.initial"));
                localizedLayoutCount++;
            }
            localization.SetPreference("zh-CN");
            window.ProbeLocalizedPresentation(
                "Leserpent / 退役 daemon",
                "移除已 bootstrap 的权威端",
                "退役 daemon",
                "尚未提交",
                "请选择执行原始 bootstrap 的 daemon 权威端。");
            localization.SetPreference("en");
            if (localizedLayoutCount != 8)
            {
                throw new InvalidDataException(
                    "daemon retirement localized layout coverage drifted");
            }
            await window.ProbeConfirmationFenceAsync();
            if (reconcileCount != 0)
            {
                throw new InvalidDataException(
                    "daemon retirement controls submitted without explicit confirmation");
            }
            await window.ProbeWorkflowAsync("zh-CN");
            await window.ProbeObservationLimitAsync("de");
            if (reconcileCount != 2 || acceptedIntent is null)
            {
                throw new InvalidDataException(
                    "daemon retirement controls did not preserve submit-observe identity");
            }
            await DaemonRetirementWindow.ProbeLateCompletionCloseFenceAsync(authorities);
            Console.WriteLine(
                "daemon retirement controls valid: controls=10, authority_scoped=true, bootstrap_bound=true, authority_omitting=true, opaque_ssh_handle=true, explicit_confirmation=true, unconfirmed_submit_blocked=true, stable_identity=true, bounded_polling=30, observation_limit_no_reconcile=true, terminal_state=true, retry_guidance=true, automation=true, localized_daemon_retirement_catalogs=7, localized_layouts=8, live_language_reprojection=true, late_completion_close_fence=true, polling_restart_after_close=false, settled_lifetime_disposal=true");
            DispatcherTimer.RunOnce(window.Close, TimeSpan.FromMilliseconds(100));
        };
        window.Closed += (_, _) => desktop.Shutdown(0);
        desktop.MainWindow = window;
    }

    private static void ConfigureInteractiveDesktop(
        IClassicDesktopStyleApplicationLifetime desktop)
    {
        var localization = DesktopLanguage();
        var legacyStore = new DesktopConnectionProfileStore(
            DesktopConnectionProfileStore.DefaultPath());
        var catalogStore = new DesktopConnectionCatalogStore(
            DesktopConnectionCatalogStore.DefaultPath());
        var certificateStore = DesktopCertificateAuthorityStore.Default();
        var catalog = DesktopConnectionCatalog.Empty;
        DesktopProductStartupPlan? localPlan = null;
        string? initialError = desktopLocalizationWarning;
        try
        {
            catalog = catalogStore.LoadOrMigrate(legacyStore);
            catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalog,
                catalogStore,
                certificateStore);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            catalog = DesktopConnectionCatalog.Empty;
            var catalogError = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            initialError = string.IsNullOrWhiteSpace(initialError)
                ? catalogError
                : $"{initialError}{Environment.NewLine}{catalogError}";
        }

        if (localOrchestraService is null && !IsMobilePlatform())
        {
            localOrchestraService = new LocalOrchestraServiceSupervisor();
            localOrchestraService.TryEnsureReady(
                certificateStore,
                out localPlan,
                out var localStartupError);
            if (localPlan is not null)
            {
                localLanguagePackSource = DesktopLanguagePackSource.FromLocal(localPlan);
            }
            if (!shutdownHookInstalled)
            {
                AppDomain.CurrentDomain.ProcessExit += (_, _) =>
                {
                    localOrchestraService?.Dispose();
                    silvortexAccountSession?.Dispose();
                };
                shutdownHookInstalled = true;
            }
            if (initialError is null && localStartupError is not null)
            {
                initialError = localStartupError;
            }
            else if (initialError is not null && localStartupError is not null)
            {
                initialError = $"{localStartupError}{Environment.NewLine}{initialError}";
            }
        }

        try
        {
            certificateStore.PruneExcept(RetainedCertificatePaths(catalog, certificateStore));
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var trustError = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            initialError = string.IsNullOrWhiteSpace(initialError)
                ? trustError
                : $"{initialError}{Environment.NewLine}{trustError}";
        }

        try
        {
            languagePackSources = BuildLanguagePackSources(
                catalog,
                certificateStore,
                localLanguagePackSource);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            languagePackSources = localLanguagePackSource is null
                ? []
                : [localLanguagePackSource];
            var sourceError = StartupFailure.Describe(error);
            initialError = string.IsNullOrWhiteSpace(initialError)
                ? sourceError
                : $"{sourceError}{Environment.NewLine}{initialError}";
        }

        var sessions = new HubEvidenceSessions();
        var hub = new HubWindow(
            catalog.Connections,
            !IsMobilePlatform(),
            initialError,
            () => OpenLocalOrchestra(desktop, certificateStore),
            connection => OpenRemoteFromConnection(
                desktop,
                catalogStore,
                certificateStore,
                connection),
            (runtime, revision) => OpenLocalRuntimeWorkspace(
                desktop,
                certificateStore,
                runtime,
                revision),
            (connection, runtime, revision) => OpenRemoteRuntimeWorkspace(
                desktop,
                catalogStore,
                certificateStore,
                connection,
                runtime,
                revision),
            cancellationToken => LoadLocalTopologyAsync(
                sessions,
                certificateStore,
                cancellationToken),
            (connection, cancellationToken) => LoadRemoteTopologyAsync(
                sessions,
                catalogStore,
                certificateStore,
                connection,
                cancellationToken),
            () => ShowBootstrapDeployment(desktop, catalogStore, certificateStore),
            () => ShowDaemonRetirement(desktop, catalogStore, certificateStore),
            () => ShowGewyvernProvisioning(desktop, catalogStore, certificateStore),
            () => ShowGewyvernRetirement(desktop, catalogStore, certificateStore),
            () => ShowConnectionManager(desktop, null),
            connection => ShowConnectionManager(desktop, connection),
            () => DesktopApplicationLifecycle.ShowTutorial(desktop, localization),
            () => ShowDesktopLanguageSettings(desktop),
            localization,
            SilvortexAccount(),
            sessions.ReadAsync,
            new TimelineReviewStore());
        hub.Closed += (_, _) => sessions.Dispose();
        RegisterMainWindowLifecycle(desktop, hub);
        desktop.MainWindow = hub;
    }

    private static SilvortexAccountSession SilvortexAccount() =>
        silvortexAccountSession ??= SilvortexAccountSession.FromRuntimeConfiguration();

    private static DesktopLocalization DesktopLanguage()
    {
        if (desktopLocalization is null)
        {
            desktopLocalization = DesktopLocalization.CreateDefault(
                out desktopLocalizationWarning);
        }
        return desktopLocalization;
    }

    private static void ShowDesktopLanguageSettings(
        IClassicDesktopStyleApplicationLifetime desktop) =>
        DesktopApplicationLifecycle.ShowLanguageSettings(
            desktop,
            DesktopLanguage(),
            languagePackSources,
            DownloadLanguagePackAsync);

    private static async Task<DesktopLanguagePackDownload> DownloadLanguagePackAsync(
        DesktopLanguagePackSource source,
        string locale,
        CancellationToken cancellationToken)
    {
        using var client = new DesktopLanguagePackCatalogClient(source);
        return await client.DownloadAsync(locale, cancellationToken);
    }

    private static IReadOnlyList<DesktopLanguagePackSource> BuildLanguagePackSources(
        DesktopConnectionCatalog catalog,
        DesktopCertificateAuthorityStore certificateStore,
        DesktopLanguagePackSource? localSource)
    {
        var result = new List<DesktopLanguagePackSource>();
        var origins = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        if (localSource is not null)
        {
            result.Add(localSource);
            origins.Add(localSource.Endpoint.ToString());
        }
        foreach (var connection in catalog.Connections)
        {
            var certificateAuthorityPath =
                DesktopProductStartup.ResolveCertificateAuthorityPath(
                    connection.Profile,
                    certificateStore);
            var source = DesktopLanguagePackSource.FromConnection(
                connection,
                certificateAuthorityPath);
            if (origins.Add(source.Endpoint.ToString()))
            {
                result.Add(source);
            }
        }
        return result;
    }

    private static string? OpenRemoteFromConnection(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        DesktopDaemonConnection expected)
    {
        try
        {
            var plan = ResolveRemoteConnectionPlan(
                catalogStore,
                certificateStore,
                expected);
            OpenProductRemoteWindow(desktop, plan);
            return null;
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static string? OpenRemoteRuntimeWorkspace(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        DesktopDaemonConnection connection,
        RemoteRuntimeProjection runtime,
        ulong topologyRevision)
    {
        try
        {
            var plan = ResolveRemoteConnectionPlan(
                catalogStore,
                certificateStore,
                connection);
            var session = OpenProductRemoteWindow(desktop, plan);
            return session.RequestRuntimeWorkspace(runtime.Id, topologyRevision);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static DesktopProductStartupPlan ResolveRemoteConnectionPlan(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        DesktopDaemonConnection expected)
    {
        var saved = catalogStore.Load().Connections.SingleOrDefault(
            item => item.DaemonId == expected.DaemonId);
        if (saved is null || saved != expected)
        {
            throw new InvalidDataException(
                "this daemon connection changed; reopen the Hub before connecting");
        }
        var catalog = DesktopProductStartup.PrepareSavedCatalog(
            catalogStore.Load(),
            catalogStore,
            certificateStore);
        saved = catalog.Connections.Single(item => item.DaemonId == expected.DaemonId);
        return DesktopProductStartup.Resolve(saved.Profile, certificateStore);
    }

    private static string? OpenLocalOrchestra(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopCertificateAuthorityStore certificateStore)
    {
        if (IsMobilePlatform())
        {
            return "Self-host is not supported on this platform.";
        }
        if (localOrchestraService is null)
        {
            localOrchestraService = new LocalOrchestraServiceSupervisor();
        }
        try
        {
            if (localOrchestraService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                && localPlan is not null)
            {
                localLanguagePackSource = DesktopLanguagePackSource.FromLocal(localPlan);
                languagePackSources =
                [
                    localLanguagePackSource,
                    .. languagePackSources.Where(source =>
                        source.Endpoint != localLanguagePackSource.Endpoint),
                ];
                OpenProductRemoteWindow(desktop, localPlan);
                return null;
            }
            return startupError ?? "Local orchestra did not become ready.";
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static string? OpenLocalRuntimeWorkspace(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopCertificateAuthorityStore certificateStore,
        RemoteRuntimeProjection runtime,
        ulong topologyRevision)
    {
        if (IsMobilePlatform())
        {
            return "Self-host is not supported on this platform.";
        }
        localOrchestraService ??= new LocalOrchestraServiceSupervisor();
        try
        {
            if (!localOrchestraService.TryEnsureReady(
                    certificateStore,
                    out var plan,
                    out var startupError)
                || plan is null)
            {
                return startupError ?? "Local orchestra did not become ready.";
            }
            var session = OpenProductRemoteWindow(desktop, plan);
            return session.RequestRuntimeWorkspace(runtime.Id, topologyRevision);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static async Task<RemoteTopologySnapshot> LoadLocalTopologyAsync(
        HubEvidenceSessions sessions,
        DesktopCertificateAuthorityStore certificateStore,
        CancellationToken cancellationToken)
    {
        sessions.Forget("local-orchestra");
        localOrchestraService ??= new LocalOrchestraServiceSupervisor();
        var plan = await Task.Run(() =>
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (!localOrchestraService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                || localPlan is null)
            {
                throw new InvalidDataException(
                    startupError ?? "local orchestra did not become ready");
            }
            return localPlan;
        }, cancellationToken);
        return await LoadLiveTopologyAsync(sessions, "local-orchestra", plan,
            localOrchestraService.PinRunningProcess(plan.Options), cancellationToken);
    }

    private static async Task<RemoteTopologySnapshot> LoadRemoteTopologyAsync(
        HubEvidenceSessions sessions,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        DesktopDaemonConnection expected,
        CancellationToken cancellationToken)
    {
        sessions.Forget(expected.DaemonId);
        var catalog = catalogStore.Load();
        var current = catalog.Connections.SingleOrDefault(
            item => item.DaemonId == expected.DaemonId);
        if (current is null || current != expected)
        {
            throw new InvalidDataException(
                "the saved daemon connection changed; reopen the Hub before refreshing it");
        }
        try
        {
            catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalog,
                catalogStore,
                certificateStore);
            current = catalog.Connections.Single(item => item.DaemonId == expected.DaemonId);
            var plan = DesktopProductStartup.Resolve(current.Profile, certificateStore);
            return await LoadLiveTopologyAsync(sessions, current.DaemonId, plan,
                () => catalogStore.Load().Connections.Any(item => item == current),
                cancellationToken);
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception liveError) when (StartupFailure.IsExpected(liveError)
            || liveError is TaskCanceledException or TimeoutException)
        {
            try
            {
                var endpoint = RemoteClientOptions.ParseEndpoint(current.Profile.Endpoint);
                var cache = new RemoteSnapshotStore(
                    endpoint,
                    RemoteSnapshotStore.DefaultPath(endpoint)).Load();
                if (cache is not null)
                {
                    return RemoteTopologyCodec.FromCache(cache);
                }
            }
            catch (Exception cacheError) when (StartupFailure.IsExpected(cacheError))
            {
                throw new InvalidDataException(
                    "live daemon topology and its cached snapshot are unavailable",
                    cacheError);
            }
            throw new InvalidDataException(
                "live daemon topology is unavailable and has no cached snapshot",
                liveError);
        }
    }

    private static async Task<RemoteTopologySnapshot> LoadLiveTopologyAsync(
        HubEvidenceSessions sessions,
        string id,
        DesktopProductStartupPlan plan,
        Func<bool> stillRegistered,
        CancellationToken cancellationToken)
    {
        var topologyClient = new RemoteTopologyClient(plan.Options);
        try
        {
            using var healthClient = new RemoteHealthClient(plan.Options);
            var topologyTask = topologyClient.LoadAsync("avalonia-hub", cancellationToken);
            var healthTask = healthClient.CheckAsync(cancellationToken);
            await Task.WhenAll(topologyTask, healthTask);
            cancellationToken.ThrowIfCancellationRequested();
            var snapshot = (await topologyTask) with { Health = await healthTask };
            sessions.Remember(id, snapshot, topologyClient, stillRegistered);
            return snapshot;
        }
        catch
        {
            topologyClient.Dispose();
            throw;
        }
    }

    private static bool IsMobilePlatform() => OperatingSystem.IsIOS()
        || OperatingSystem.IsAndroid();

    private static void ShowBootstrapDeployment(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore)
    {
        try
        {
            var catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalogStore.Load(),
                catalogStore,
                certificateStore);
            var authorities = catalog.Connections
                .Select(connection => new BootstrapAuthorityOption(
                    connection.DaemonId,
                    connection.DisplayName,
                    connection.Profile.Endpoint,
                    false))
                .ToList();
            if (localOrchestraService is { BootstrapEnabled: true })
            {
                authorities.Insert(0, new BootstrapAuthorityOption(
                    "local-orchestra",
                    "Local Orchestra",
                    "Managed on this device",
                    true));
            }
            var operations = new BootstrapHubOperations(
                (authorityId, intent, cancellationToken) => ExecuteBootstrapAsync(
                    catalogStore,
                    certificateStore,
                    authorityId,
                    (client, token) => client.SubmitAsync(intent, token),
                    cancellationToken),
                (authorityId, bootstrapId, principal, cancellationToken) => ExecuteBootstrapAsync(
                    catalogStore,
                    certificateStore,
                    authorityId,
                    (client, token) => client.InspectAsync(bootstrapId, principal, token),
                    cancellationToken),
                (authorityId, bootstrapId, principal, cancellationToken) => ExecuteBootstrapAsync(
                    catalogStore,
                    certificateStore,
                    authorityId,
                    (client, token) => client.BindAsync(bootstrapId, principal, token),
                    cancellationToken),
                async (authorityId, state, cancellationToken) =>
                {
                    await PromoteBoundBootstrapAsync(
                        catalogStore,
                        certificateStore,
                        authorityId,
                        state,
                        cancellationToken);
                    RefreshHub(desktop);
                });
            var window = new BootstrapDeploymentWindow(
                authorities,
                operations,
                DesktopLanguage());
            if (desktop.MainWindow is { } owner)
            {
                window.Show(owner);
            }
            else
            {
                window.Show();
            }
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var description = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            new StartupErrorWindow(description, DesktopLanguage()).Show();
        }
    }

    private static async Task<RemoteBootstrapSnapshot> ExecuteBootstrapAsync(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        string authorityId,
        Func<RemoteBootstrapClient, CancellationToken, Task<RemoteBootstrapSnapshot>> operation,
        CancellationToken cancellationToken)
    {
        if (authorityId == "local-orchestra")
        {
            if (localOrchestraService is not { BootstrapEnabled: true } localService)
            {
                throw new InvalidDataException("local bootstrap authority is unavailable");
            }
            if (!localService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                || localPlan is null)
            {
                throw new InvalidDataException(
                    startupError ?? "local bootstrap authority is unavailable");
            }
            using var localClient = new RemoteBootstrapClient(localPlan.Options);
            return await operation(localClient, cancellationToken);
        }
        var connection = catalogStore.Load().Connections.SingleOrDefault(
            item => item.DaemonId == authorityId)
            ?? throw new InvalidDataException(
                "the deployment authority changed; reopen the Hub before continuing");
        var plan = ResolveRemoteConnectionPlan(
            catalogStore,
            certificateStore,
            connection);
        using var client = new RemoteBootstrapClient(plan.Options);
        return await operation(client, cancellationToken);
    }

    private static void ShowDaemonRetirement(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore)
    {
        try
        {
            var catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalogStore.Load(),
                catalogStore,
                certificateStore);
            var authorities = catalog.Connections
                .Select(connection => new BootstrapAuthorityOption(
                    connection.DaemonId,
                    connection.DisplayName,
                    connection.Profile.Endpoint,
                    false))
                .ToList();
            if (localOrchestraService is { BootstrapEnabled: true })
            {
                authorities.Insert(0, new BootstrapAuthorityOption(
                    "local-orchestra",
                    "Local Orchestra",
                    "Managed on this device",
                    false));
            }
            if (authorities.Count == 0)
            {
                throw new InvalidDataException(
                    "Add and authenticate the daemon authority that owns the original bootstrap before retiring its deployed daemon.");
            }
            var operations = new DaemonRetirementHubOperations(
                async (authorityId, intent, cancellationToken) =>
                {
                    var state = await ExecuteDaemonRetirementAsync(
                        catalogStore,
                        certificateStore,
                        authorityId,
                        intent,
                        cancellationToken);
                    if (state.ServiceRetired)
                    {
                        RefreshHub(desktop);
                    }
                    return state;
                });
            var window = new DaemonRetirementWindow(
                authorities,
                operations,
                DesktopLanguage());
            if (desktop.MainWindow is { } owner)
            {
                window.Show(owner);
            }
            else
            {
                window.Show();
            }
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var description = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            new StartupErrorWindow(description, DesktopLanguage()).Show();
        }
    }

    private static async Task<RemoteDaemonRetirementSnapshot> ExecuteDaemonRetirementAsync(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        string authorityId,
        RemoteDaemonRetirementIntent intent,
        CancellationToken cancellationToken)
    {
        if (authorityId == "local-orchestra")
        {
            if (localOrchestraService is not { BootstrapEnabled: true } localService)
            {
                throw new InvalidDataException(
                    "local daemon retirement authority is unavailable");
            }
            if (!localService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                || localPlan is null)
            {
                throw new InvalidDataException(
                    startupError ?? "local daemon retirement authority is unavailable");
            }
            using var localClient = new RemoteDaemonRetirementClient(localPlan.Options);
            return await localClient.ReconcileAsync(intent, cancellationToken);
        }
        var connection = catalogStore.Load().Connections.SingleOrDefault(
            item => item.DaemonId == authorityId)
            ?? throw new InvalidDataException(
                "the daemon retirement authority changed; reopen the Hub before continuing");
        var plan = ResolveRemoteConnectionPlan(
            catalogStore,
            certificateStore,
            connection);
        using var client = new RemoteDaemonRetirementClient(plan.Options);
        return await client.ReconcileAsync(intent, cancellationToken);
    }

    private static void ShowGewyvernProvisioning(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore)
    {
        try
        {
            var catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalogStore.Load(),
                catalogStore,
                certificateStore);
            var authorities = catalog.Connections
                .Select(connection => new BootstrapAuthorityOption(
                    connection.DaemonId,
                    connection.DisplayName,
                    connection.Profile.Endpoint,
                    false))
                .ToList();
            if (localOrchestraService is { GewyvernProvisioningEnabled: true })
            {
                authorities.Insert(0, new BootstrapAuthorityOption(
                    "local-orchestra",
                    "Local Orchestra",
                    "Managed on this device",
                    false));
            }
            if (authorities.Count == 0)
            {
                throw new InvalidDataException(
                    "Add and authenticate a daemon authority before provisioning gewyvern.");
            }
            var operations = new ProvisioningHubOperations(
                async (authorityId, intent, cancellationToken) =>
                {
                    var state = await ExecuteProvisioningAsync(
                        catalogStore,
                        certificateStore,
                        authorityId,
                        intent,
                        cancellationToken);
                    if (state.RuntimeRegistered)
                    {
                        RefreshHub(desktop);
                    }
                    return state;
                });
            var window = new GewyvernProvisioningWindow(
                authorities,
                operations,
                DesktopLanguage());
            if (desktop.MainWindow is { } owner)
            {
                window.Show(owner);
            }
            else
            {
                window.Show();
            }
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var description = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            new StartupErrorWindow(description, DesktopLanguage()).Show();
        }
    }

    private static async Task<RemoteProvisioningSnapshot> ExecuteProvisioningAsync(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        string authorityId,
        RemoteProvisioningIntent intent,
        CancellationToken cancellationToken)
    {
        if (authorityId == "local-orchestra")
        {
            if (localOrchestraService is not
                { GewyvernProvisioningEnabled: true } localService)
            {
                throw new InvalidDataException(
                    "local gewyvern provisioning authority is unavailable");
            }
            if (!localService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                || localPlan is null)
            {
                throw new InvalidDataException(
                    startupError ?? "local gewyvern provisioning authority is unavailable");
            }
            using var localClient = new RemoteProvisioningClient(localPlan.Options);
            return await localClient.ReconcileAsync(intent, cancellationToken);
        }
        var connection = catalogStore.Load().Connections.SingleOrDefault(
            item => item.DaemonId == authorityId)
            ?? throw new InvalidDataException(
                "the provisioning authority changed; reopen the Hub before continuing");
        var plan = ResolveRemoteConnectionPlan(
            catalogStore,
            certificateStore,
            connection);
        using var client = new RemoteProvisioningClient(plan.Options);
        return await client.ReconcileAsync(intent, cancellationToken);
    }

    private static void ShowGewyvernRetirement(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore)
    {
        try
        {
            var catalog = DesktopProductStartup.PrepareSavedCatalog(
                catalogStore.Load(),
                catalogStore,
                certificateStore);
            var authorities = catalog.Connections
                .Select(connection => new BootstrapAuthorityOption(
                    connection.DaemonId,
                    connection.DisplayName,
                    connection.Profile.Endpoint,
                    false))
                .ToList();
            if (localOrchestraService is { GewyvernProvisioningEnabled: true })
            {
                authorities.Insert(0, new BootstrapAuthorityOption(
                    "local-orchestra",
                    "Local Orchestra",
                    "Managed on this device",
                    false));
            }
            if (authorities.Count == 0)
            {
                throw new InvalidDataException(
                    "Add and authenticate the daemon authority that owns the runtime before retiring gewyvern.");
            }
            var operations = new RetirementHubOperations(
                async (authorityId, intent, cancellationToken) =>
                {
                    var state = await ExecuteRetirementAsync(
                        catalogStore,
                        certificateStore,
                        authorityId,
                        intent,
                        cancellationToken);
                    if (!state.RuntimeRegistered)
                    {
                        RefreshHub(desktop);
                    }
                    return state;
                });
            var window = new GewyvernRetirementWindow(
                authorities,
                operations,
                DesktopLanguage());
            if (desktop.MainWindow is { } owner)
            {
                window.Show(owner);
            }
            else
            {
                window.Show();
            }
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            var description = StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
            new StartupErrorWindow(description, DesktopLanguage()).Show();
        }
    }

    private static async Task<RemoteRetirementSnapshot> ExecuteRetirementAsync(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        string authorityId,
        RemoteRetirementIntent intent,
        CancellationToken cancellationToken)
    {
        if (authorityId == "local-orchestra")
        {
            if (localOrchestraService is not
                { GewyvernProvisioningEnabled: true } localService)
            {
                throw new InvalidDataException(
                    "local gewyvern retirement authority is unavailable");
            }
            if (!localService.TryEnsureReady(
                    certificateStore,
                    out var localPlan,
                    out var startupError)
                || localPlan is null)
            {
                throw new InvalidDataException(
                    startupError ?? "local gewyvern retirement authority is unavailable");
            }
            using var localClient = new RemoteRetirementClient(localPlan.Options);
            return await localClient.ReconcileAsync(intent, cancellationToken);
        }
        var connection = catalogStore.Load().Connections.SingleOrDefault(
            item => item.DaemonId == authorityId)
            ?? throw new InvalidDataException(
                "the retirement authority changed; reopen the Hub before continuing");
        var plan = ResolveRemoteConnectionPlan(
            catalogStore,
            certificateStore,
            connection);
        using var client = new RemoteRetirementClient(plan.Options);
        return await client.ReconcileAsync(intent, cancellationToken);
    }

    private static async Task PromoteBoundBootstrapAsync(
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore,
        string authorityId,
        RemoteBootstrapSnapshot state,
        CancellationToken cancellationToken)
    {
        if (authorityId != "local-orchestra"
            || localOrchestraService is not { BootstrapEnabled: true }
            || localOrchestraService.BootstrapTrustRoot is not { } trustRoot
            || state is not
            {
                Phase: "session_bound",
                MutationAuthorized: true,
                Endpoint: not null,
                SessionCredentialHandle: not null,
                TrustCredentialHandle: not null,
            })
        {
            throw new InvalidDataException(
                "connection promotion requires a locally bound bootstrap authority");
        }

        var promotion = new DesktopBootstrapPromotion(
            catalogStore,
            certificateStore,
            trustRoot,
            PlatformRemoteTokenStore.Instance,
            BootstrapSessionCredentialResolver.Resolve,
            async (options, token) =>
            {
                using var health = new RemoteHealthClient(options);
                _ = await health.CheckAsync(token);
            });
        _ = await promotion.PromoteAsync(state, cancellationToken);
    }

    private static void ShowConnectionManager(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopDaemonConnection? connection = null)
    {
        var existing = desktop.Windows.OfType<DesktopConnectionWindow>().FirstOrDefault();
        if (existing is not null)
        {
            existing.Show();
            existing.Activate();
            return;
        }

        string? initialError = null;
        ShowConnectionWindow(
            desktop,
            new DesktopConnectionCatalogStore(DesktopConnectionCatalogStore.DefaultPath()),
            connection,
            initialError,
            false);
    }

    private static void ShowConnectionWindow(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopConnectionCatalogStore catalogStore,
        DesktopDaemonConnection? connection,
        string? initialError,
        bool isInitialSetup)
    {
        var previousMainWindow = desktop.MainWindow;
        var certificateStore = DesktopCertificateAuthorityStore.Default();
        DesktopConnectionWindow? setup = null;
        setup = new DesktopConnectionWindow(
            connection?.Profile,
            initialError,
            request =>
            {
                try
                {
                    var requestedProfile = RequestedProfile(
                        request,
                        certificateStore,
                        manageCertificate: true);
                    var plan = request.BootstrapTrustHandle is null
                        ? DesktopProductStartup.Resolve(requestedProfile, request.Token)
                        : DesktopProductStartup.Resolve(
                            requestedProfile,
                            certificateStore,
                            request.Token);
                    if (request.Remember)
                    {
                        var savedConnection = DesktopDaemonConnection.FromProfile(
                            requestedProfile);
                        catalogStore.Upsert(savedConnection, connection?.DaemonId);
                    }
                    certificateStore.PruneExcept(RetainedCertificatePaths(
                        catalogStore.Load(),
                        certificateStore));
                    OpenProductRemoteWindow(desktop, plan);
                    setup!.Close();
                    if (request.Remember)
                    {
                        RefreshHub(desktop);
                    }
                    return null;
                }
                catch (Exception error) when (StartupFailure.IsExpected(error))
                {
                    return StartupFailure.Describe(
                        error,
                        Environment.GetEnvironmentVariable(
                            RemoteTokenResolver.EnvironmentVariable));
                }
            },
            TestConnectionAsync,
            DesktopLanguage(),
            isInitialSetup ? () => desktop.TryShutdown(0) : null,
            connection is null
                ? null
                : () =>
                {
                    var error = ForgetSavedConnection(
                        connection,
                        catalogStore,
                        certificateStore);
                    if (error is null)
                    {
                        DispatcherTimer.RunOnce(
                            () => RefreshHub(desktop),
                            TimeSpan.FromMilliseconds(100));
                    }
                    return error;
                });
        if (isInitialSetup)
        {
            RegisterMainWindowLifecycle(desktop, setup);
            desktop.MainWindow = setup;
            return;
        }
        if (previousMainWindow is not null)
        {
            setup.Show(previousMainWindow);
        }
        else
        {
            setup.Show();
        }
    }

    private static RemoteMainWindow CreateProductRemoteWindow(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopProductStartupPlan plan) =>
        new(
            plan.Options,
            plan.TokenSource,
            () => ShowConnectionManager(desktop, FindSavedConnection(plan.Profile)),
            DesktopLanguage());

    private static RemoteMainWindow OpenProductRemoteWindow(
        IClassicDesktopStyleApplicationLifetime desktop,
        DesktopProductStartupPlan plan)
    {
        var sessionKey = RemoteClientOptions.ParseEndpoint(plan.Profile.Endpoint).ToString();
        if (daemonSessions.TryGetValue(sessionKey, out var existing))
        {
            existing.Show();
            existing.Activate();
            return existing;
        }
        var remote = CreateProductRemoteWindow(desktop, plan);
        RegisterMainWindowLifecycle(desktop, remote);
        daemonSessions.Add(sessionKey, remote);
        remote.Closed += (_, _) => daemonSessions.Remove(sessionKey);
        remote.Show();
        return remote;
    }

    private static DesktopDaemonConnection? FindSavedConnection(
        DesktopConnectionProfile profile)
    {
        try
        {
            var daemonId = DesktopDaemonConnection.DeriveDaemonId(profile.Endpoint);
            return new DesktopConnectionCatalogStore(
                DesktopConnectionCatalogStore.DefaultPath())
                .Load()
                .Connections
                .SingleOrDefault(item => item.DaemonId == daemonId);
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return null;
        }
    }

    private static void RefreshHub(IClassicDesktopStyleApplicationLifetime desktop)
    {
        var previousHub = desktop.MainWindow as HubWindow;
        ConfigureInteractiveDesktop(desktop);
        var currentHub = desktop.MainWindow;
        currentHub?.Show();
        currentHub?.Activate();
        if (previousHub is not null && !ReferenceEquals(previousHub, currentHub))
        {
            previousHub.Close();
        }
    }

    private static async Task<string?> TestConnectionAsync(
        DesktopConnectionRequest request,
        CancellationToken cancellationToken)
    {
        try
        {
            var endpoint = RemoteClientOptions.ParseEndpoint(request.Endpoint);
            var token = request.Token ?? RemoteTokenResolver.Resolve(endpoint).Value;
            var certificateStore = DesktopCertificateAuthorityStore.Default();
            var profile = RequestedProfile(request, certificateStore, manageCertificate: false);
            var certificateAuthorityPath = profile.CertificateAuthorityPath
                ?? DesktopProductStartup.ResolveCertificateAuthorityPath(
                    profile,
                    certificateStore);
            var options = RemoteClientOptions.Create(
                request.Endpoint,
                certificateAuthorityPath,
                token);
            using var client = new RemoteHealthClient(options);
            await client.CheckAsync(cancellationToken);
            return null;
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            throw;
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                request.Token,
                Environment.GetEnvironmentVariable(
                    RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static DesktopConnectionProfile RequestedProfile(
        DesktopConnectionRequest request,
        DesktopCertificateAuthorityStore certificateStore,
        bool manageCertificate)
    {
        if (request.BootstrapTrustHandle is not null)
        {
            return new DesktopConnectionProfile
            {
                SchemaVersion = 1,
                Endpoint = request.Endpoint,
                BootstrapTrustRoot = request.BootstrapTrustRoot,
                BootstrapTrustHandle = request.BootstrapTrustHandle,
            };
        }
        return new DesktopConnectionProfile
        {
            SchemaVersion = 1,
            Endpoint = request.Endpoint,
            CertificateAuthorityPath = manageCertificate && request.Remember
                ? certificateStore.Import(request.CertificateAuthorityPath)
                : Path.GetFullPath(request.CertificateAuthorityPath),
        };
    }

    private static string? ForgetSavedConnection(
        DesktopDaemonConnection connection,
        DesktopConnectionCatalogStore catalogStore,
        DesktopCertificateAuthorityStore certificateStore)
    {
        try
        {
            var current = catalogStore.Load().Connections.SingleOrDefault(
                item => item.DaemonId == connection.DaemonId);
            if (current != connection)
            {
                throw new InvalidDataException(
                    "the saved daemon connection changed; reopen the Hub before removing it");
            }
            var endpoint = RemoteClientOptions.ParseEndpoint(connection.Profile.Endpoint);
            RemoteTokenResolver.Delete(endpoint);
            var catalog = catalogStore.Remove(connection);
            certificateStore.PruneExcept(RetainedCertificatePaths(catalog, certificateStore));
            return null;
        }
        catch (Exception error) when (StartupFailure.IsExpected(error))
        {
            return StartupFailure.Describe(
                error,
                Environment.GetEnvironmentVariable(RemoteTokenResolver.EnvironmentVariable));
        }
    }

    private static IEnumerable<string> RetainedCertificatePaths(
        DesktopConnectionCatalog catalog,
        DesktopCertificateAuthorityStore certificateStore)
    {
        foreach (var connection in catalog.Connections)
        {
            yield return DesktopProductStartup.ResolveCertificateAuthorityPath(
                connection.Profile,
                certificateStore);
        }
        if (localOrchestraService?.ManagedAuthorityPath is { } localAuthority)
        {
            yield return localAuthority;
        }
    }

    private static void RegisterMainWindowLifecycle(
        IClassicDesktopStyleApplicationLifetime desktop,
        Window window)
    {
        window.Closed += (_, _) =>
        {
            if (ReferenceEquals(desktop.MainWindow, window))
            {
                desktop.MainWindow = null;
            }
        };
    }

    private static RemoteArguments? ParseRemoteArguments(string[]? args) => args switch
    {
        ["--remote", var endpoint, "--remote-ca", var certificate] =>
            new RemoteArguments(endpoint, certificate, null),
        ["--remote", var endpoint, "--remote-ca", var certificate,
            "--remote-cache", var cache] =>
            new RemoteArguments(endpoint, certificate, cache),
        _ => null,
    };

    private static RendererFixture LoadFixture(
        string[]? args,
        bool verifyControls,
        bool verifyFocusRetention)
    {
        var fixturePath = args switch
        {
            [var path] when !verifyControls && !verifyFocusRetention => path,
            ["--verify-controls", var path] when verifyControls => path,
            ["--verify-focus-retention", var path] when verifyFocusRetention => path,
            _ => throw new InvalidDataException(
                "usage: Leserpent.Avalonia [--verify-controls|--verify-focus-retention] FIXTURE | --verify-startup-error | --remote HTTPS_ORIGIN --remote-ca CA_PATH [--remote-cache CACHE_PATH]"),
        };
        if (string.IsNullOrWhiteSpace(fixturePath))
        {
            throw new InvalidDataException("fixture path is empty");
        }

        using var stream = new FileStream(
            fixturePath,
            FileMode.Open,
            FileAccess.Read,
            FileShare.Read);
        if (stream.Length > MaxPayloadBytes)
        {
            throw new InvalidDataException("fixture exceeds the UI IR payload limit");
        }
        var payload = new byte[checked((int)stream.Length)];
        stream.ReadExactly(payload);
        if (stream.ReadByte() != -1)
        {
            throw new InvalidDataException("fixture changed while being read");
        }

        var fixture = JsonSerializer.Deserialize(
            payload,
            RendererJsonContext.Default.RendererFixture)
            ?? throw new InvalidDataException("fixture is empty");
        if (fixture.SchemaVersion != 1)
        {
            throw new InvalidDataException("unsupported fixture schema");
        }

        return fixture;
    }

    private sealed record RemoteArguments(string Endpoint, string Certificate, string? Cache);
}
