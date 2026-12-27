using System.Net;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

// In-memory transport for the desktop verification entry only. No real credentials,
// environment lookup, external requests or dependency on a particular model output.
internal sealed class TimelinePlannerProbe(TimelineCard card, string reply, HttpStatusCode status = HttpStatusCode.OK)
    : HttpMessageHandler
{
    private const string FakeKey = "offline-only-test-credential";
    private int sends;

    internal static string Source(string target) =>
        $"fn main() = bind(item: gui.find(name: \"{target}\"), body: gui.observe(target: item, field: \"value\"))";

    internal static string Proposal(TimelineCard card, string source) =>
        JsonSerializer.Serialize(new ModelProposal(card.RequestId, source), TimelinePlanJson.Default.ModelProposal);

    private static string Response(string raw) => new JsonObject
    {
        ["object"] = "response", ["status"] = "completed", ["error"] = null,
        ["output"] = new JsonArray(new JsonObject
        {
            ["type"] = "message", ["role"] = "assistant", ["status"] = "completed",
            ["content"] = new JsonArray(new JsonObject { ["type"] = "output_text", ["text"] = raw }),
        }),
    }.ToJsonString();

    protected override async Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken token)
    {
        if (++sends != 1 || request.RequestUri?.AbsoluteUri != "https://api.openai.com/v1/responses"
            || request.Method != HttpMethod.Post || request.Headers.Authorization?.Scheme != "Bearer"
            || request.Headers.Authorization.Parameter != FakeKey
            || request.Content?.Headers.ContentType?.MediaType != "application/json")
            throw new InvalidDataException("Unexpected planning request");
        var payload = JsonNode.Parse(await request.Content.ReadAsByteArrayAsync(token))!.AsObject();
        var schema = payload["text"]!["format"]!;
        if (payload.Count != 8 || payload["model"]?.GetValue<string>() != OpenAiTimelinePlanner.Model
            || payload["instructions"]?.GetValue<string>() != OpenAiTimelinePlanner.Instructions
            || payload["input"]?.GetValue<string>() != OpenAiTimelinePlanner.Describe(card)
            || payload["store"]?.GetValue<bool>() != false || payload["stream"]?.GetValue<bool>() != false
            || payload["max_output_tokens"]?.GetValue<int>() != 384
            || payload["reasoning"]?["effort"]?.GetValue<string>() != "none"
            || schema["type"]?.GetValue<string>() != "json_schema" || schema["strict"]?.GetValue<bool>() != true
            || schema["schema"]?["additionalProperties"]?.GetValue<bool>() != false
            || schema["schema"]?["properties"]?.AsObject().Count != 2
            || !JsonNode.DeepEquals(schema["schema"]?["required"], new JsonArray("request_id", "source")))
            throw new InvalidDataException("Unexpected OpenAI request shape");
        var input = JsonNode.Parse(payload["input"]!.GetValue<string>())!.AsObject();
        if (input.Count != 10 || !input.ContainsKey("request_id") || !input.ContainsKey("card")
            || !input.ContainsKey("controls") || !input.ContainsKey("grant") || !input.ContainsKey("field")
            || !input.ContainsKey("retries") || !input.ContainsKey("effects") || !input.ContainsKey("observations")
            || !input.ContainsKey("schema_version") || !input.ContainsKey("source_bytes"))
            throw new InvalidDataException("A private field reached the planner");
        return new HttpResponseMessage(status) { Content = new StringContent(reply, Encoding.UTF8, "application/json") };
    }

    internal static async Task<string> GenerateAsync(TimelineCard card, CancellationToken token)
    {
        var source = Source(card.Controls.Last());
        var proposal = Proposal(card, source);
        using var handler = new TimelinePlannerProbe(card, Response(proposal));
        var raw = await OpenAiTimelinePlanner.SendAsync(handler, FakeKey, card, token);
        if (handler.sends != 1 || raw != proposal) throw new InvalidDataException("Model reply changed");
        return raw;
    }

    internal static async Task CheckTransportAsync(TimelineCard card)
    {
        var valid = Response(Proposal(card, Source(card.Controls[0])));
        foreach (var wrong in new[]
        {
            valid.Replace("\"completed\"", "\"incomplete\""),
            valid.Replace("\"message\"", "\"function_call\""),
            valid.Replace("\"assistant\"", "\"user\""),
            valid.Replace("\"output_text\"", "\"refusal\""),
            valid.Replace("\"error\":null", "\"error\":{}"),
            valid.Replace("\"output\":[", "\"output\":[{},"),
            valid.Replace("\"content\":[", "\"content\":[{},"),
            valid.Replace("\"object\":", "\"object\":\"response\",\"object\":"),
            Response(new string('x', 2049)), new string('x', OpenAiTimelinePlanner.ReplyLimit + 1),
        })
        {
            using var handler = new TimelinePlannerProbe(card, wrong);
            try { await OpenAiTimelinePlanner.SendAsync(handler, FakeKey, card, CancellationToken.None); }
            catch (Exception error) when (error is JsonException or InvalidDataException && handler.sends == 1)
            {
                continue;
            }
            throw new InvalidDataException("A non-final model response was admitted");
        }
        foreach (var status in new[] { HttpStatusCode.Redirect, HttpStatusCode.Unauthorized,
            HttpStatusCode.TooManyRequests, HttpStatusCode.BadGateway })
        {
            using var handler = new TimelinePlannerProbe(card, valid, status);
            try { await OpenAiTimelinePlanner.SendAsync(handler, FakeKey, card, CancellationToken.None); }
            catch (HttpRequestException error) when (error.StatusCode == status && handler.sends == 1) { continue; }
            throw new InvalidDataException("A provider failure was accepted or retried");
        }
    }
}
