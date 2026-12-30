using System.Net;
using System.Net.Http.Headers;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

// Optional, user-initiated planning only. Never send a comparison, observation,
// account token, conversation history, free-form UI label or previous reply.
internal static class OpenAiTimelinePlanner
{
    internal const string Model = "gpt-5.4-mini";
    internal const string Endpoint = "https://api.openai.com/v1/responses";
    internal const string Service = "org.gewyvern.leserpent.openai";
    internal const string Account = "timeline";
    internal const int ReplyLimit = 32 * 1024;

    internal const string Instructions = """
        Propose ONE read from the controls on this card. Other rows are out of scope.
        Prefer a gap if present,
        otherwise a clock range, otherwise a recorded interval. You cannot read its answer here.
        Return only a JSON object with the exact supplied request_id and a string source.
        If no suitable read is available return an empty source. No other keys or Markdown.
        Write a LeseLang 0.5.2 program consisting only of fn main() = EXPRESSION.
        Syntax: bind(LOCAL: EXPRESSION, body: EXPRESSION). A local is a fresh lowercase
        ASCII identifier up to 24 characters. Use named arguments, no comments or helpers.
        Bind the integer result of gui.find(name: STRING) to a local. Its name argument
        must be exactly one of controls, as a double-quoted string. Return the string
        produced by gui.observe(target: LOCAL, field: "value") using that bound local.
        You may bind the observation to a second local and return that second local.
        No other calls, literals, branches or operations. Never guess a result.
        """;

    internal static string Describe(TimelineCard card) =>
        JsonSerializer.Serialize(card, TimelinePlanJson.Default.TimelineCard);

    internal static async Task<string> GenerateAsync(TimelineCard card, CancellationToken token)
    {
        token.ThrowIfCancellationRequested();
        var key = Environment.GetEnvironmentVariable("OPENAI_API_KEY");
        if (string.IsNullOrEmpty(key))
            key = await Task.Run(() => PlatformCredentialVault.Load(Service, Account), token);
        if (string.IsNullOrEmpty(key)) throw new MissingPlannerKeyException();
        token.ThrowIfCancellationRequested();
        using var handler = new SocketsHttpHandler
        {
            AllowAutoRedirect = false, UseProxy = false, UseCookies = false,
            AutomaticDecompression = DecompressionMethods.None,
            ActivityHeadersPropagator = null, MaxResponseHeadersLength = 16,
            ConnectTimeout = TimeSpan.FromSeconds(8),
        };
        return await SendAsync(handler, key, card, token);
    }

    private static byte[] Body(TimelineCard card)
    {
        var schema = new JsonObject
        {
            ["type"] = "object", ["additionalProperties"] = false,
            ["properties"] = new JsonObject
            {
                ["request_id"] = new JsonObject { ["type"] = "string" },
                ["source"] = new JsonObject { ["type"] = "string" },
            },
            ["required"] = new JsonArray("request_id", "source"),
        };
        var format = new JsonObject
        {
            ["type"] = "json_schema", ["name"] = "timeline_proposal", ["strict"] = true, ["schema"] = schema,
        };
        return Encoding.UTF8.GetBytes(new JsonObject
        {
            ["model"] = Model, ["instructions"] = Instructions, ["input"] = Describe(card),
            ["stream"] = false, ["store"] = false, ["max_output_tokens"] = 384,
            ["reasoning"] = new JsonObject { ["effort"] = "none" },
            ["text"] = new JsonObject { ["format"] = format },
        }.ToJsonString());
    }

    internal static async Task<string> SendAsync(
        HttpMessageHandler handler, string key, TimelineCard card, CancellationToken token)
    {
        if (key.Length is < 16 or > 4096 || key.Any(c => c is < '!' or > '~'))
            throw new MissingPlannerKeyException();
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(token);
        deadline.CancelAfter(TimeSpan.FromSeconds(30));
        using var client = new HttpClient(handler, disposeHandler: false);
        using var request = new HttpRequestMessage(HttpMethod.Post, Endpoint)
        {
            Content = new ByteArrayContent(Body(card)),
        };
        request.Content.Headers.ContentType = new MediaTypeHeaderValue("application/json");
        request.Headers.Authorization = new AuthenticationHeaderValue("Bearer", key);
        using var response = await client.SendAsync(request, HttpCompletionOption.ResponseHeadersRead,
            deadline.Token).ConfigureAwait(false);
        if (response.StatusCode != HttpStatusCode.OK)
            throw new HttpRequestException("OpenAI request not confirmed", null, response.StatusCode);
        if (response.Content.Headers.ContentLength > ReplyLimit
            || response.Content.Headers.ContentEncoding.Count != 0
            || !string.Equals(response.Content.Headers.ContentType?.MediaType, "application/json",
                StringComparison.OrdinalIgnoreCase))
            throw new InvalidDataException("Unexpected model response");
        using var stream = await response.Content.ReadAsStreamAsync(deadline.Token).ConfigureAwait(false);
        var buffer = new byte[ReplyLimit + 1];
        var length = await stream.ReadAtLeastAsync(buffer, buffer.Length, false, deadline.Token)
            .ConfigureAwait(false);
        deadline.Token.ThrowIfCancellationRequested();
        if (length > ReplyLimit) throw new InvalidDataException("Oversized model response");
        return Read(buffer.AsMemory(0, length));
    }

    internal static string Read(ReadOnlyMemory<byte> bytes)
    {
        using var doc = JsonDocument.Parse(bytes, new JsonDocumentOptions
        {
            AllowDuplicateProperties = false, MaxDepth = 20,
        });
        var root = doc.RootElement;
        static bool Is(JsonElement entry, string key, string value) =>
            entry.ValueKind == JsonValueKind.Object && entry.TryGetProperty(key, out var found)
            && found.ValueKind == JsonValueKind.String && found.ValueEquals(value);
        static bool Missing(JsonElement entry, string key) =>
            !entry.TryGetProperty(key, out var found) || found.ValueKind == JsonValueKind.Null;
        if (!Is(root, "object", "response") || !Is(root, "status", "completed")
            || !Missing(root, "error") || !Missing(root, "incomplete_details")
            || !root.TryGetProperty("output", out var output) || output.ValueKind != JsonValueKind.Array
            || output.GetArrayLength() != 1)
            throw new InvalidDataException("No single completed response");
        var message = output[0];
        if (!Is(message, "type", "message") || !Is(message, "role", "assistant")
            || !Is(message, "status", "completed") || !Missing(message, "refusal")
            || !Missing(message, "tool_calls") || !Missing(message, "function_call")
            || !message.TryGetProperty("content", out var content) || content.ValueKind != JsonValueKind.Array
            || content.GetArrayLength() != 1 || !Is(content[0], "type", "output_text")
            || !content[0].TryGetProperty("text", out var text) || text.ValueKind != JsonValueKind.String
            || text.GetString() is not { Length: > 0 } raw || Encoding.UTF8.GetByteCount(raw) > 2048)
            throw new InvalidDataException("No single timeline proposal");
        return raw;
    }
}

internal sealed class MissingPlannerKeyException : Exception;
