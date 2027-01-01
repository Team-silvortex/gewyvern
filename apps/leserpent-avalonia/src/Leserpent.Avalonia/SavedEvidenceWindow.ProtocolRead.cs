using Avalonia;
using Avalonia.Automation;
using Avalonia.Controls;
using Avalonia.Interactivity;

internal sealed partial class SavedEvidenceWindow
{
    private string[]? ProtocolArguments()
    {
        if (protocol == "saved") return report.Path == null ? null : ["review", report.Path];
        if (!ProtocolActive || CountFields().Any(field => !ValidCount(field.Text))) return null;
        var args = new List<string> { "diagnose", protocol };
        void Add(string option, string? value)
        {
            if (string.IsNullOrEmpty(value)) return;
            args.Add(option);
            args.Add(value);
        }
        if (protocol == "dns")
        {
            if (report.Path == null && (tcp.Path == null || status.Path != null
                || CountFields().Any(field => !string.IsNullOrEmpty(field.Text)))) return null;
            Add("--udp", report.Path);
            Add("--tcp", tcp.Path);
            Add("--status", status.Path);
            Add("--client-timeouts", protocolTimeouts.Text);
            Add("--client-retransmissions", protocolRetransmissions.Text);
        }
        else
        {
            if (report.Path == null) return null;
            Add("--report", report.Path);
            if (ProtocolReviewClient.SecondaryFlag(protocol) is { } flag)
                Add(flag, protocolSecondary.Text);
        }
        Add("--client-completed", protocolCompleted.Text);
        return args.ToArray();
    }

    private async Task<string> DiagnoseAsync(
        Func<string[], CancellationToken, Task<ProtocolReadback>>? read = null)
    {
        if (!ProtocolActive || !SavedMode || !diagnose.IsEffectivelyEnabled || LeseBusy
            || !form.IsEnabled || lifetime.IsCancellationRequested) return "disabled";
        InvalidateProtocol();
        if (ProtocolArguments() is not { } args)
        {
            ShowProtocolStatus("invalid");
            if (CountFields().FirstOrDefault(field => !ValidCount(field.Text)) is { } field)
                field.Focus();
            else
                RevealProtocol();
            return "failed";
        }
        using var visit = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
        pendingProtocol = visit;
        var reveal = revealRequest = new object();
        ShowProtocolStatus("pending");
        RefreshPlanner();
        try
        {
            // Edits retire the visit, not the running process. Keep the slot
            // until the bounded local reader has actually returned.
            var answer = await (read ?? ProtocolReviewClient.ReadAsync)(args, lifetime.Token);
            if (visit.IsCancellationRequested) return "superseded";
            protocolAnswer = answer;
            ShowProtocolStatus(answer.Review.Assessment);
            return "applied";
        }
        catch (Exception error) when (StartupFailure.IsExpected(error)
            || error is TimeoutException or OperationCanceledException or System.ComponentModel.Win32Exception
                or InvalidDataException)
        {
            if (visit.IsCancellationRequested) return "superseded";
            ShowProtocolStatus(error switch
            {
                ProtocolComparisonUnavailableException => "limited",
                ProtocolReaderUnavailableException => "unavailable",
                FileNotFoundException or System.ComponentModel.Win32Exception => "missing_host",
                _ => "failed",
            });
            return "failed";
        }
        finally
        {
            pendingProtocol = null;
            if (visit.IsCancellationRequested) protocolStatus = "";
            if (!lifetime.IsCancellationRequested)
            {
                RefreshPlanner();
                LeseChanged();
                if (!visit.IsCancellationRequested && CanReveal(reveal)) RevealProtocol();
            }
        }
    }

    private void RevealProtocol()
    {
        UpdateLayout();
        var start = protocolMessage.Bounds.Top;
        var end = protocolResult.IsVisible ? protocolResult.Bounds.Bottom : protocolMessage.Bounds.Bottom;
        protocolPanel.BringIntoView(new Rect(0, start, protocolPanel.Bounds.Width,
            Math.Min(reviewBody.Viewport.Height, end - start)));
    }

    private void ShowProtocolStatus(string key)
    {
        protocolStatus = key;
        PaintProtocol();
    }

    private void PaintProtocol()
    {
        protocolResult.Children.Clear();
        protocolResult.IsVisible = protocolAnswer != null;
        protocolMessage.IsVisible = protocolStatus != "";
        AutomationProperties.SetLiveSetting(protocolMessage, protocolMessage.IsVisible
            ? AutomationLiveSetting.Polite : AutomationLiveSetting.Off);
        protocolMessage.Foreground = protocolStatus switch
        {
            "failed" or "invalid" or "missing_host" or "unavailable" or "limited" => LeserpentTheme.ErrorText,
            "gaps" or "no_observations" => LeserpentTheme.Accent,
            _ => LeserpentTheme.Primary,
        };
        // A numerical disagreement changes the verdict, not the evidence that was read.
        protocolMessage.Text = protocolStatus switch
        {
            "" => "",
            "draining" => Text("takeover_drain"),
            "gaps" when protocolAnswer is { Review.Evidence: not "gaps" } => P("mismatch"),
            _ => P(protocolStatus),
        };
        if (protocolAnswer is not { } answer) return;
        var r = answer.Review;
        void Row(string text, bool warning = false) =>
            protocolResult.Children.Add(Label(text, warning ? LeserpentTheme.Accent : LeserpentTheme.Body));
        void Count(string key, ulong client, ulong observed)
        {
            var difference = client > observed ? client - observed : observed - client;
            Row($"{P(key)}: {client} / {observed} / {difference}", difference != 0);
        }
        Row($"{ProtocolName(r.Protocol)}  ·  {P(answer.Origin == "saved" ? "stored" : "recomputed")}");
        if (r.Completion != null || r.Secondary != null)
        {
            Row(P("count_hint"));
            if (r.Completion is { } c) Count("completed", c.Client, c.Observed);
            if (r.Secondary is { } s) Count(s.Unit, s.Client, s.Observed);
            if (r.Evidence == "gaps" &&
                (r.Completion?.Client != r.Completion?.Observed || r.Secondary?.Client != r.Secondary?.Observed))
                Row(P("mismatch"), true);
            Row($"{P("base")}: {P(r.Evidence)}");
        }
        var data = r.Coverage;
        if (data.Connections is { } total)
        {
            Row($"{P("connections")}: {total}   /   {P("connection_gaps")}: {data.GapConnections}");
            if (data.Incomplete == true) Row(P("incomplete"), true);
            if (data.Comparable == false) Row(P("limited"));
        }
        if (data.Udp is { } udp)
        {
            Row($"{P("matched_pairs")}: {udp.MatchedPairs}");
            if (udp.Incomplete) Row($"UDP: {P("incomplete")}", true);
            if (udp.SameMetadata is bool same) Row(P(same ? "metadata_match" : "metadata_mismatch"), !same);
            Row($"{P("query_only")}: {udp.QueryOnly}   /   {P("response_only")}: {udp.ResponseOnly}");
            Row($"{P("ambiguous_id")}: {udp.AmbiguousId}   /   {P("question_mismatch")}: {udp.QuestionMismatch}");
            if (udp.ClientTimeouts != null || udp.ClientRetransmissions != null) Row(P("context"));
            if (udp.ClientTimeouts is ulong timeouts) Row($"{P("timeouts")}: {timeouts}");
            if (udp.ClientRetransmissions is ulong repeats) Row($"{P("retransmissions")}: {repeats}");
        }
        if (data.TcpCandidates is { } tcpCount)
        {
            Row($"{P("tcp_candidates")}: {tcpCount}");
            if (data.TcpIncomplete == true) Row($"TCP: {P("incomplete")}", true);
        }
    }

    private async Task<string> ApplyProtocolActionAsync(string action, string value)
    {
        if (action == "review-protocol")
        {
            int index = Array.IndexOf(ProtocolModes, value);
            if (index < 0) return "invalid_argument";
            if (!LeseControl(protocolMode)) return "disabled";
            protocolMode.SelectedIndex = index;
            return protocol == value ? "applied" : "superseded";
        }
        if (!ProtocolActive) return "disabled";
        if (action is "review-pick-report" or "review-clear-report")
        {
            var slot = value switch { "report" => report, "tcp" => tcp, "status" => status, _ => null };
            if (slot == null) return "invalid_argument";
            if (action == "review-clear-report")
            {
                if (!LeseControl(slot.Clear)) return "disabled";
                slot.Clear.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));
                return slot.Path == null ? "applied" : "failed";
            }
            return await ProtocolClickAsync(slot.Pick);
        }
        if (action == "review-diagnose")
            return value == "" ? await ProtocolClickAsync(diagnose) : "invalid_argument";
        var field = action switch
        {
            "review-completed" => protocolCompleted,
            "review-secondary" => protocolSecondary,
            "review-retransmissions" => protocolRetransmissions,
            "review-timeouts" => protocolTimeouts,
            _ => null,
        };
        if (field == null || !ValidCount(value)) return "invalid_argument";
        if (!LeseControl(field) || field.IsReadOnly) return "disabled";
        field.Text = value;
        return field.Text == value ? "applied" : "superseded";
    }

    private async Task<string> ProtocolClickAsync(Button button)
    {
        if (!LeseControl(button)) return "disabled";
        var click = new LeseClick();
        button.RaiseEvent(click);
        return click.Completion is Task<string> task ? await task : "failed";
    }
}
