using System.Text.Json;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.Threading;
using Avalonia.VisualTree;

internal sealed partial class LeserpentApp
{
    // Only the explicit Hub fixture owns these delegates. Ordinary wizard
    // navigation must not call any of them, even in the sample.
    private sealed class ProductFormFixture(Func<InvalidOperationException> unexpected)
    {
        private string? permit;
        private int submitted;
        private bool wrongReceipt;

        private void Accept(string authority, string expected)
        {
            if (authority != "fixture-peer" || permit != expected) throw unexpected();
            permit = null;
            submitted++;
        }

        internal Task<RemoteBootstrapSnapshot> BootstrapAsync(string authority, RemoteBootstrapIntent intent,
            CancellationToken token)
        {
            Accept(authority, "bootstrap");
            return Task.FromResult(new RemoteBootstrapSnapshot(wrongReceipt ? "unrelated" : intent.BootstrapId,
                "planned", "ssh", intent.Host, intent.Port, true, null, null, null, null, null, false));
        }
        internal Task<RemoteProvisioningSnapshot> ProvisionAsync(string authority, RemoteProvisioningIntent intent,
            CancellationToken token)
        {
            Accept(authority, "provisioning");
            return Task.FromResult(new RemoteProvisioningSnapshot(intent.ProvisioningId, intent.RuntimeId,
                "planned", "ssh", intent.Host, intent.Port, true, null, null, null, null, false));
        }
        internal Task<RemoteRetirementSnapshot> RetireRuntimeAsync(string authority, RemoteRetirementIntent intent,
            CancellationToken token)
        {
            Accept(authority, "retirement");
            return Task.FromResult(new RemoteRetirementSnapshot(intent.RetirementId, intent.ProvisioningId,
                intent.RuntimeId, "planned", "ssh", intent.Host, intent.Port, true, false, true, null));
        }
        internal Task<RemoteDaemonRetirementSnapshot> RetireDaemonAsync(string authority,
            RemoteDaemonRetirementIntent intent, CancellationToken token)
        {
            Accept(authority, "daemon-retirement");
            return Task.FromResult(new RemoteDaemonRetirementSnapshot(intent.RetirementId, intent.BootstrapId,
                "fixture-daemon", "planned", "ssh", "fixture.invalid", 22, new string('a', 64),
                "system", true, false, null));
        }

        internal async Task<DesktopLeseReceipt> VerifyAsync(IClassicDesktopStyleApplicationLifetime desktop,
            HubWindow hub, DesktopLeseSession session, DesktopLeseReceipt initial)
        {
            static void Check(bool valid, string reason)
            {
                if (!valid) throw new InvalidDataException($"Product form verification failed: {reason}");
            }
            Check(desktop.Args is ["--verify-desktop-lese", "--review", _] && hub.ProductFormSample
                && hub.LeseAdvanced && desktop.MainWindow == hub, "isolated advanced Hub");
            var result = initial;
            var count = 0;
            var cases = new[]
            {
                ("reverse-daemon-bootstrap", "lifecycle.request_bootstrap", "bootstrap"),
                ("gewyvern-provision", "lifecycle.request_provision", "provisioning"),
                ("gewyvern-retire", "lifecycle.request_retire_runtime", "retirement"),
                ("daemon-retire", "lifecycle.request_retire_daemon", "daemon-retirement"),
            };
            async Task Step(string? call, string action, string expected)
            {
                var before = result.NextRequestId;
                var frame = new DesktopLeseRequest(1, before, call == null ? null : $"fn main() = {call}()",
                    Observe: call == null ? true : null, Profile: "product");
                result = await session.StepAsync(JsonSerializer.SerializeToUtf8Bytes(frame,
                    DesktopLeseJson.Default.DesktopLeseRequest), CancellationToken.None);
                Console.WriteLine($"desktop form step={++count} action={result.Action} status={result.Status} " +
                    $"outcome={result.ProductResult?.Outcome}");
                Check(result.RequestId == before && result.NextRequestId != before
                    && result.Action == action && result.Status == expected
                    && (action.Length == 0 ? result.ProductResult == null : result.ProductResult?.Status == expected)
                    && (result.ProductResult?.Outcome == (expected == "requested" ? "planned" : null)),
                    $"{action}/{expected}");
                var json = JsonSerializer.Serialize(result, DesktopLeseJson.Default.DesktopLeseReceipt);
                Check(!json.Contains("fixture") && !json.Contains("Amber") && !json.Contains("vault:")
                    && !json.Contains("unrelated") && !json.Contains("desktop-"), "private draft not exported");
            }

            async Task Observe()
            {
                await Step(null, "", "observed");
                Check(result.Window == "hub" && result.Product is { Rows.Length: 0, Sample: true } offered
                    && offered.Actions.Order().SequenceEqual(cases.Select(row => row.Item1).Order()), "four choices");
            }

            async Task Try(string action, string call, string prefix, string expected, bool decline = false)
            {
                var before = submitted;
                var visit = Step(call, action, expected);
                DesktopLeseConsent? Prompt() => desktop.Windows.OfType<DesktopLeseConsent>()
                    .SingleOrDefault(w => w.Owner == hub && w.IsVisible);
                Window? Form() => desktop.Windows.SingleOrDefault(w => w.Owner == hub
                    && w.IsVisible && w is IProductForm { Visit.AwaitingInput: true });
                async Task Wait(Func<Window?> find)
                {
                    for (var i = 0; i < 500 && !visit.IsCompleted && find() == null; i++) await Task.Delay(20);
                    if (visit.IsCompleted) await visit;
                    Check(find()?.TryGetPlatformHandle() is { } handle && handle.Handle != IntPtr.Zero,
                        $"native form {action}");
                    await Dispatcher.Yield(DispatcherPriority.Background);
                }
                await Wait(Prompt);
                Check(DesktopLeseConsent.RespondForProbe(hub, action, !decline), "human prompt");
                if (decline)
                {
                    await visit.WaitAsync(TimeSpan.FromSeconds(8));
                    Check(submitted == before && hub.LeseWizardDestination(desktop) == null, "no form after decline");
                    return;
                }
                await Wait(Form);
                var wizard = Form() ?? throw new InvalidDataException("expected a manual form");
                Console.WriteLine($"desktop form window={wizard.GetType().Name} platform={wizard.TryGetPlatformHandle()?.HandleDescriptor}");
                Check(submitted == before && hub.LeseWizardDestination(desktop)?.State == "open", "no auto-submit");
                if (expected == "cancelled")
                {
                    wizard.Close();
                    await visit.WaitAsync(TimeSpan.FromSeconds(8));
                    Check(submitted == before, "dismissed before submission");
                    return;
                }
                T Find<T>(string name) where T : Control => wizard.GetVisualDescendants().OfType<T>()
                    .Single(c => AutomationProperties.GetAutomationId(c) == $"{prefix}-{name}");
                var button = Find<Button>("submit");
                var confirmation = Find<CheckBox>("confirm");
                Check(button.IsEffectivelyVisible && button.IsEffectivelyEnabled && confirmation.IsChecked != true,
                    "no pre-approval");
                button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                Check(submitted == before && !visit.IsCompleted, "manual checkbox required");
                if (prefix != "daemon-retirement") Find<TextBox>("host").Text = "fixture.invalid";
                if (prefix == "daemon-retirement") Find<TextBox>("bootstrap-id").Text = "fixture-bootstrap";
                if (prefix is "retirement" or "provisioning") Find<TextBox>("runtime-id").Text = "fixture-runtime";
                if (prefix == "retirement") Find<TextBox>("provisioning-id").Text = "fixture-provision";
                Find<TextBox>("credential-handle").Text = "fixture-reference";
                confirmation.IsChecked = true;
                if (expected == "superseded")
                {
                    var other = new Window { Title = "Sample", Width = 300, Height = 180 };
                    other.Show(wizard);
                    other.Close();
                    await Dispatcher.Yield(DispatcherPriority.Background);
                }
                permit = prefix;
                wrongReceipt = expected == "unknown";
                button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                await visit.WaitAsync(TimeSpan.FromSeconds(8));
                Check(permit == null && submitted == before + 1 && result.Window == "blocked"
                    && result.Product == null && result.Destination is { Kind: "manual-wizard", State: "open" },
                    "one human submission");
                wizard.Close();
                wrongReceipt = false;
            }

            await Observe();
            foreach (var (action, call, prefix) in cases)
            {
                await Try(action, call, prefix, "cancelled", decline: true);
                await Try(action, call, prefix, "cancelled");
                await Observe();
                await Try(action, call, prefix, "requested");
                await Observe();
            }
            await Try(cases[0].Item1, cases[0].Item2, cases[0].Item3, "superseded");
            await Observe();
            await Try(cases[0].Item1, cases[0].Item2, cases[0].Item3, "unknown");
            await Observe();
            Check(submitted == 6, "four attributed requests, one manual action and one mismatched receipt");
            Console.WriteLine($"desktop form valid: calls=4 steps={count} declined=4 closed=4 " +
                "requested=4 superseded=1 unknown=1 auto_submit=0 network=false");
            return result;
        }
    }
}
