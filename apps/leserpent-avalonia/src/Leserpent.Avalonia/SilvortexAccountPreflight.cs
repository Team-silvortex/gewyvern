using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

internal sealed partial class SilvortexAccountSession
{
    public static async Task<int> VerifyDesktopPreflightAsync()
    {
        if (!OperatingSystem.IsMacOS()) return 2;
        var config = SilvortexAccountConfigurationLoader.Load();
        if (config.Source != SilvortexAccountConfigurationSource.PackagedBundle || config.Options is not { } client)
            return 2;
        var stage = "callback";
        try
        {
            using (var first = new LoopbackCallbackServer(client))
            {
                first.Start();
                using var busy = new LoopbackCallbackServer(client);
                try { busy.Start(); throw new InvalidDataException("duplicate listener"); }
                catch (InvalidOperationException e) when (e.InnerException is SocketException) { }
                using var cancel = new CancellationTokenSource();
                var waiting = first.ReceiveCodeAsync("synthetic-state", cancel.Token);
                cancel.Cancel();
                try { await waiting; throw new InvalidDataException("not cancelled"); }
                catch (OperationCanceledException) { }
            }
            using (var next = new LoopbackCallbackServer(client)) next.Start();
            Console.WriteLine("fixed_callback=pass busy=refused cancellation=released");

            stage = "keychain";
            var id = Guid.NewGuid().ToString("N");
            var fixture = FixtureOptions(id);
            try
            {
                foreach (var phase in new[] { "seed", "rotate", "logout", "empty",
                    "seed", "lost", "empty", "seed", "invalid-grant", "empty",
                    "seed", "changed-subject", "empty", "expired", "empty" })
                {
                    var start = new ProcessStartInfo(Environment.ProcessPath!) { UseShellExecute = false };
                    foreach (var arg in new[] { "--verify-silvortex-test-vault", id, phase }) start.ArgumentList.Add(arg);
                    using var child = Process.Start(start) ?? throw new InvalidOperationException("child not started");
                    await child.WaitForExitAsync();
                    if (child.ExitCode != 0) throw new InvalidDataException("fixture phase failed: " + phase);
                }
            }
            finally { DeleteStoredRefreshToken(fixture); }
            Console.WriteLine("keychain=pass synthetic_restart_rotation=pass offline_logout=pass ambiguous_refresh=no_replay invalid_grant=cleared changed_subject=refused expired=cleared");

            stage = "discovery";
            using var live = FromRuntimeConfiguration();
            var md = await live.DiscoverAsync(CancellationToken.None);
            stage = "jwks";
            using var request = new HttpRequestMessage(HttpMethod.Get, md.JwksUri);
            using var response = await live.http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead);
            response.EnsureSuccessStatusCode();
            using var doc = await live.ReadJsonAsync(response, CancellationToken.None);
            var candidate = doc.RootElement.GetProperty("keys").EnumerateArray().First(k =>
                OptionalString(k, "kty", 16) == "RSA" && OptionalString(k, "alg", 16) == "RS256");
            using var key = await live.LoadSigningKeyAsync(md.JwksUri, RequiredString(candidate, "kid", 128), CancellationToken.None);
            Console.WriteLine("application_tls=pass discovery=pass jwks_rs256=pass interactive_mfa=not_tested");
            return 0;
        }
        catch (Exception e)
        {
            var category = e is HttpRequestException httpError ? httpError.HttpRequestError.ToString() : e.GetType().Name;
            Console.Error.WriteLine($"desktop_preflight=failed stage={stage} category={category}");
            return 1;
        }
    }

    private const string FixtureSubject = "svx_0123456789abcdef0123";
    private static SilvortexAccountOptions FixtureOptions(string id) => SilvortexAccountOptions.Create(
        "https://identity-fixture.invalid/", "svx_fixture_" + id, SilvortexAccountOptions.DefaultCallbackPort);

    internal static async Task<int> ProbeVaultChildAsync(string id, string phase)
    {
        if (!OperatingSystem.IsMacOS() || !Guid.TryParseExact(id, "N", out _)
            || phase is not ("seed" or "rotate" or "logout" or "empty" or "lost" or "expired" or "invalid-grant" or "changed-subject")) return 2;
        var client = FixtureOptions(id);
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        try
        {
            if (phase is "seed" or "expired")
            {
                SaveSession(client, new(FixtureSubject, now + (phase == "expired" ? -1 : 3600), new string('t', 40)));
                if (phase == "seed") return 0;
            }
            using var signer = RSA.Create(2048);
            var handler = new AcceptanceHandler(client, signer, phase);
            using var s = new SilvortexAccountSession(client, "fixture", SilvortexAccountStatus.Raw, null, handler);
            s.metadata = new(client.Issuer, new(client.Issuer,"auth"), new(client.Issuer,"token"),
                new(client.Issuer,"user"), new(client.Issuer,"keys"), new(client.Issuer,"revoke"));
            if (phase == "logout")
            {
                if (ReadSession(client)?.Token != new string('r',40)) return 1;
                await s.SignOutAsync();
                return s.Snapshot.Phase == SilvortexAccountPhase.SignedOut && handler.RevokedLocallyFirst ? 0 : 1;
            }
            await s.RestoreForProofAsync();
            return phase switch
            {
                "rotate" when s.Snapshot.AccountKey == (client.Issuer.AbsoluteUri.TrimEnd('/'), FixtureSubject)
                    && ReadSession(client)?.Token == new string('r',40) && handler.RefreshCalls == 1 => 0,
                "lost" or "invalid-grant" or "changed-subject" when handler.RefreshCalls == 1
                    && !s.Snapshot.IsSignedIn && ReadSession(client) is null => 0,
                "expired" or "empty" when handler.RefreshCalls == 0 && s.Snapshot.Phase == SilvortexAccountPhase.SignedOut
                    && PlatformCredentialVault.Load(CredentialService,client.CredentialAccount) is null => 0,
                _ => 1,
            };
        }
        catch (Exception e)
        {
            Console.Error.WriteLine($"synthetic_keychain_phase={phase} category={e.GetType().Name}");
            return 1;
        }
    }

    private sealed class AcceptanceHandler(SilvortexAccountOptions client, RSA signer, string phase) : HttpMessageHandler
    {
        public int RefreshCalls;
        public bool RevokedLocallyFirst;
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage req, CancellationToken ct)
        {
            string body;
            var sub = phase == "changed-subject" ? "svx_abcdef01234567890123" : FixtureSubject;
            switch (req.RequestUri?.AbsolutePath)
            {
                case "/token":
                    RefreshCalls++;
                    if (PlatformCredentialVault.Load(CredentialService, client.CredentialAccount) != RotationPending)
                        throw new InvalidDataException("missing rotation fence");
                    if (phase == "lost") throw new HttpRequestException("fixture response lost");
                    if (phase == "invalid-grant")
                        return Task.FromResult(new HttpResponseMessage(HttpStatusCode.BadRequest) {
                            Content = new StringContent("{\"error\":\"invalid_grant\"}", Encoding.UTF8, "application/json") });
                    var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
                    var header = Base64Url("{\"alg\":\"RS256\",\"kid\":\"fixture\"}"u8);
                    var claims = Base64Url(Encoding.UTF8.GetBytes($$"""{"iss":"https://identity-fixture.invalid","aud":"{{client.ClientId}}","sub":"{{sub}}","iat":{{now}},"exp":{{now+900}},"acr":"urn:silvortex:assurance:mfa"}"""));
                    var jwt = header + "." + claims + "." + Base64Url(signer.SignData(Encoding.ASCII.GetBytes(header+"."+claims),HashAlgorithmName.SHA256,RSASignaturePadding.Pkcs1));
                    body = $$"""{"token_type":"Bearer","id_token":"{{jwt}}","access_token":"{{new string('a',40)}}","refresh_token":"{{new string('r',40)}}"}""";
                    break;
                case "/keys":
                    var k = signer.ExportParameters(false);
                    body = $$"""{"keys":[{"kid":"fixture","kty":"RSA","alg":"RS256","use":"sig","n":"{{Base64Url(k.Modulus!)}}","e":"{{Base64Url(k.Exponent!)}}"}]}""";
                    break;
                case "/user":
                    if (req.Headers.Authorization?.Parameter != new string('a',40)) throw new InvalidDataException("missing bearer");
                    body = $$"""{"sub":"{{sub}}"}""";
                    break;
                case "/revoke":
                    RevokedLocallyFirst = PlatformCredentialVault.Load(CredentialService,client.CredentialAccount) is null;
                    throw new HttpRequestException("fixture offline");
                default: throw new InvalidOperationException("Unexpected fixture endpoint.");
            }
            return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK) { Content=new StringContent(body,Encoding.UTF8,"application/json") });
        }
    }
}
