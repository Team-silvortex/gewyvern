using System.Text.Json;
using System.Text.Json.Nodes;

internal static class SilvortexPlatformPolicy
{
    public static int CheckFile(string path)
    {
        try
        {
            using var input = File.OpenRead(path);
            var buffer = new byte[16 * 1024 + 1];
            var length = input.ReadAtLeast(buffer, buffer.Length, throwOnEndOfStream: false);
            if (length == buffer.Length)
                throw new InvalidDataException("policy exceeds 16 KiB");

            var policy = JsonNode.Parse(buffer.AsSpan(0, length), documentOptions:
                new JsonDocumentOptions { MaxDepth = 8, AllowDuplicateProperties = false });
            Compare(ReviewedPolicy(), policy, "policy");
        }
        catch (InvalidDataException error)
        {
            Console.Error.WriteLine($"Silvortex platform contract rejected: {error.Message}");
            return 1;
        }
        catch (JsonException)
        {
            Console.Error.WriteLine("Silvortex platform contract rejected: invalid JSON");
            return 1;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException
            or ArgumentException or NotSupportedException)
        {
            Console.Error.WriteLine("Silvortex platform contract rejected: cannot read policy file");
            return 1;
        }
        Console.WriteLine("Silvortex desktop identity contract matches (offline; no live login verified).");
        return 0;
    }

    private static JsonObject ReviewedPolicy()
    {
        // Derive registration fields from the shipping client, never from environment overrides.
        var client = SilvortexAccountOptions.Create("https://id.example.invalid/",
            SilvortexAccountOptions.ReviewedClientId, SilvortexAccountOptions.DefaultCallbackPort);
        var scopes = new JsonArray();
        foreach (var scope in SilvortexAccountOptions.ReviewedScopes.Split(' '))
            scopes.Add((JsonNode?)JsonValue.Create(scope));
        return new JsonObject
        {
            ["schema_version"] = "silvortex.leserpent-native-identity-policy/v1",
            ["product"] = new JsonObject
            {
                ["application_key"] = SilvortexAccountOptions.ReviewedApplicationKey,
                ["display_name"] = "Leserpent",
                ["owner_key"] = "team_silvortex",
                ["distribution"] = "open_source_core",
            },
            ["identity"] = new JsonObject
            {
                ["provider_id"] = "team_silvortex",
                ["subject_key"] = "issuer_and_subject",
                ["client_profile"] = SilvortexAccountOptions.ReviewedClientProfile,
                ["client_id"] = client.ClientId,
                ["client_kind"] = "native",
                ["confidential"] = false,
                ["interactive_flow"] = "authorization_code_pkce_s256",
                ["token_endpoint_auth_method"] = "none",
                ["allowed_scopes"] = scopes,
                ["redirect_uris"] = new JsonArray(client.RedirectUri.AbsoluteUri),
                ["required_acr"] = SilvortexAccountOptions.RequiredAssurance,
            },
            ["boundaries"] = new JsonObject
            {
                ["dynamic_client_registration"] = false,
                ["public_client_secret"] = false,
                ["account_identity_replaces_daemon_authority"] = false,
                ["refresh_token_storage"] = "platform_credential_vault",
            },
            ["implementation"] = new JsonObject
            {
                ["profile_status"] = "registry_ready",
                ["client_status"] = "statically_registered",
                ["live_flow_proof"] = "shadow_smoke_required",
            },
        };
    }

    private static void Compare(JsonNode? expected, JsonNode? actual, string path)
    {
        if (expected is JsonObject fields && actual is JsonObject obj)
        {
            foreach (var (name, field) in fields)
                Compare(field, obj[name], $"{path}.{name}");
            if (fields.Count == obj.Count)
                return;
        }
        else if (JsonNode.DeepEquals(expected, actual))
            return;
        // Report only locally known field names, never values or keys from an untrusted input.
        throw new InvalidDataException($"mismatch at {path}");
    }
}
