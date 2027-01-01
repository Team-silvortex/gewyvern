using System.Text.Json;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Controls.ApplicationLifetimes;
using Avalonia.Interactivity;
using Avalonia.VisualTree;

internal sealed partial class SavedEvidenceWindow
{
    internal async Task VerifyLesePlannerAsync(Func<string, Task<DesktopLeseReceipt>> send)
    {
        static void Require(bool ok, string detail)
        {
            if (!ok) throw new InvalidDataException($"Desktop Lese planner: {detail}");
        }

        if (Application.Current?.ApplicationLifetime is not IClassicDesktopStyleApplicationLifetime desktop
            || desktop.Args is not ["--verify-desktop-lese", "--review", _]
            || LesePlannerState() is not { Expanded: false } || displayed is not { } view
            || checks is not { } progressAtStart || progressAtStart.Pending is not { Length: > 0 } pending
            || OwnedWindows.Any())
            throw new InvalidDataException("Expected an idle saved comparison in the desktop verification host");

        var provider = propose;
        Require(provider == null, "disposable Hub inherited a model provider");
        var calls = 0;
        propose = (card, token) =>
        {
            calls++;
            token.ThrowIfCancellationRequested();
            return Task.FromResult(TimelinePlannerProbe.Proposal(card, TimelinePlannerProbe.Source(card.Controls[0])));
        };
        try
        {
            await Step("prepare", "disabled");
            await Step("planner");
            Require((await Step("local_work"))?.LocalWork == true && localWork.IsEffectivelyVisible
                && !string.IsNullOrEmpty(localWork.Text), "local checklist hidden");
            await Step("local_work");
            await Step("fresh", "disabled");
            await Step("request_set_key", "cancelled", accept: false);
            await Step("request_set_key", "cancelled", accept: true);
            Require(planKey != "planner_key_saved" && !OwnedWindows.Any(), "key setup was not cancelled");

            var first = await Prepare(pending);
            var other = new LeseOffer(this, new object());
            Require(LeseReadback(other) is { Planner: null, Progress.CanCancelRun: false }
                && await ApplyLeseAsync("review-cancel-run", "", null, other) == "disabled"
                && await ApplyLeseAsync("review-planner", "", null, other) == "disabled",
                "another channel inherited the proposal");
            await Step("run", "disabled");
            await Step("request_generate", "cancelled", accept: false);
            await Step("request_generate", "superseded", accept: true, intervene: () =>
            {
                workDetails.IsExpanded = true;
                workDetails.IsExpanded = false;
            });
            Require(calls == 0 && offered?.RequestId == first.RequestId, "declined or retired generation ran");
            var generated = await Step("request_generate", accept: true);
            Require(calls == 1 && generated is { CanApprove: true, RequestId: null, Controls.Length: 0 }
                && prepared?.Target == pending[0] && progressAtStart.Pending.SequenceEqual(pending),
                "generation did not stop at preview");
            await Step("request_approve", "cancelled", accept: false);
            Require(prepared != null && progressAtStart.Pending.SequenceEqual(pending), "decline consumed a preview");
            await Step("request_approve", "superseded", accept: true, intervene: () =>
            {
                var saved = preview.Text;
                preview.Text = "changed";
                preview.Text = saved;
            });
            Require(!LeseOwnsPlan && progressAtStart.Pending.SequenceEqual(pending), "changed preview credited a row");
            await DiscardManually();

            var next = await Prepare(pending);
            Require(first.RequestId != next.RequestId, "reused card");
            await Step("draft", "invalid_argument", proposal: Proposal(first));
            Require(string.IsNullOrEmpty(draft.Text), "stale proposal replaced the draft");
            var text = Proposal(next);
            await Step("draft", proposal: text);
            draft.Text = "manual revision";
            draft.Text = text;
            Require(await Step("check", "stale") == null && !LeseOwnsPlan, "edit/undo retained the offer");
            await Step("draft", "disabled", proposal: Proposal(first));
            await Step("check", "disabled");
            await Step("planner", "disabled");
            await Step("cancel_run", "disabled");
            Require(planner.IsExpanded && draft.Text == text, "human draft displaced or collapsed");
            await DiscardManually();

            var rejected = await Prepare(pending);
            await Step("draft", proposal: JsonSerializer.Serialize(
                new ModelProposal(rejected.RequestId!, "fn main() = true"), TimelinePlanJson.Default.ModelProposal));
            await Step("check", "failed");
            Require(offered == null && prepared == null && planKey == "planner_invalid"
                && progressAtStart.Pending.SequenceEqual(pending), "invalid proposal escaped local preflight");

            for (var i = 0; i < pending.Length; i++)
            {
                var card = await Prepare(pending[i..]);
                var edited = await Step("draft", proposal: Proposal(card));
                Require(edited is { HasDraft: true, CanApprove: false } && edited.RequestId == card.RequestId,
                    "proposal did not stay editable");
                var checkedDraft = await Step("check");
                Require(checkedDraft is { HasDraft: false, CanApprove: true, RequestId: null }
                    && prepared?.Target == pending[i] && preview.Text == TimelinePlannerProbe.Source(pending[i])
                    && progressAtStart.Pending.SequenceEqual(pending[i..]), "local preflight credited or changed a row");
                await Step("request_approve", accept: true);
                Require(progressAtStart.Pending.SequenceEqual(pending[(i + 1)..]) && !FullReceipt && !LeseOwnsPlan
                    && planKey == "harness_verified" && planTarget == pending[i], "incorrect approval scope");
                await Step("request_approve", "disabled");
            }
            await Step("prepare", "disabled");
            var full = await Step("fresh");
            Require(full?.Controls.SequenceEqual(TimelinePlanner.Controls(view)) == true && calls == 1,
                "explicit fresh scope or proposal count");
            await Step("cancel_run");
            Require(offered == null && prepared == null && !LeseOwnsPlan, "owned offer survived cancellation");
            await Step("planner");
            Require(!planner.IsExpanded && offered == null && prepared == null && !LeseBusy && !OwnedWindows.Any()
                && plannerTask is not { IsCompleted: false }, "unfinished planner work");
            Console.WriteLine("desktop lese planner: provider=memory proposals=1 key_dialog=cancelled " +
                "stale_consent=true human_draft_preserved=true exact_preview=true local_only=true");
        }
        finally { propose = provider; }

        static string Proposal(DesktopLesePlanner state) => JsonSerializer.Serialize(
            new ModelProposal(state.RequestId!, TimelinePlannerProbe.Source(state.Controls[0])),
            TimelinePlanJson.Default.ModelProposal);

        async Task<DesktopLesePlanner> Prepare(string[] expected)
        {
            var result = await Step("prepare");
            if (result is not { Expanded: true, HasDraft: false, RequestId.Length: 32 }
                || !result.RequestId.All(char.IsAsciiHexDigitLower) || !result.Controls.SequenceEqual(expected)
                || result.RequestId != offered?.RequestId)
                throw new InvalidDataException("Unexpected desktop planner offer");
            return result;
        }

        async Task DiscardManually()
        {
            cancelReview.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
            await Step("", "observed");
        }

        async Task<DesktopLesePlanner?> Step(string method, string status = "applied", bool? accept = null,
            Action? intervene = null, string? proposal = null)
        {
            var action = method == "" ? "" : "review-" + method.Replace("request_", "").Replace('_', '-');
            var argument = proposal == null ? ""
                : "value: \"" + proposal.Replace("\\", "\\\\").Replace("\"", "\\\"") + "\"";
            var task = send(method == "" ? "" : $"review.{method}({argument})");
            var deadline = Environment.TickCount64 + 5000;
            var answered = false;
            var cancelledKey = false;
            var exact = true;
            // Pump only this fixture's own modal. Do not inspect the key
            // window's contents; even a successful request ends in cancellation.
            try
            {
                while (method.StartsWith("request_", StringComparison.Ordinal) && !task.IsCompleted)
                {
                    await Task.Delay(10);
                    if (OwnedWindows.OfType<TimelineKeyWindow>().FirstOrDefault(w => w.IsVisible) is { } key)
                    {
                        Require(key.TryGetPlatformHandle() is { } handle && handle.Handle != IntPtr.Zero
                            && !key.GetVisualDescendants().OfType<TextBox>().Any(box => box.IsEffectivelyEnabled),
                            "fixture key editor not isolated");
                        cancelledKey = true;
                        key.Close(false);
                    }
                    if (OwnedWindows.OfType<DesktopLeseConsent>().FirstOrDefault(w => w.IsVisible) is not { } dialog)
                        continue;
                    if (answered || Environment.TickCount64 >= deadline)
                    {
                        dialog.Close(false);
                        continue;
                    }
                    if (method == "request_approve")
                    {
                        dialog.UpdateLayout();
                        exact = dialog.GetVisualDescendants().OfType<TextBlock>().Any(t => t.IsEffectivelyVisible
                            && t.Text == $"{Text("planner_approve")}\n{planResult.Text}\n{preview.Text}");
                        if (!exact) continue;
                    }
                    intervene?.Invoke();
                    intervene = null;
                    answered = DesktopLeseConsent.RespondForProbe(this, action, accept == true);
                }
            }
            catch
            {
                foreach (var window in OwnedWindows.OfType<Window>().ToArray())
                    if (window is DesktopLeseConsent or TimelineKeyWindow) window.Close(false);
                await task;
                throw;
            }
            var receipt = await task;
            Require(receipt.Status == status && receipt.Action == (status == "stale" ? "" : action)
                && receipt.Window == "review" && receipt.Review != null && ReferenceEquals(progressAtStart, checks),
                $"{method} expected {status}, got {receipt.Action}/{receipt.Status}");
            Require(answered == accept.HasValue && exact && cancelledKey == (method == "request_set_key" && accept == true),
                $"{method} consent or key dialog");
            var json = JsonSerializer.Serialize(receipt, DesktopLeseJson.Default.DesktopLeseReceipt);
            Require(!json.Contains("gui.find") && !json.Contains("fn main") && !json.Contains("manual revision"),
                "private proposal in readback");
            return receipt.Review!.Planner;
        }
    }
}
