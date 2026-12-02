using System.Globalization;
using System.Security.Cryptography;
using System.Text;

internal sealed partial class SilvortexAccountSession
{
    private const string RotationPending = "leserpent.rotation-pending/v1";
    private sealed record SavedSession(string Subject, long Until, string Token);

    private static FileStream OpenAccountLease(SilvortexAccountOptions options)
    {
        var root = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Leserpent", "Account");
        Directory.CreateDirectory(root);
        var name = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(options.CredentialAccount)));
        try
        {
            // An empty file; never unlink it while another process can hold the inode.
            return new FileStream(Path.Combine(root, name + ".lock"), FileMode.OpenOrCreate,
                FileAccess.ReadWrite, FileShare.None);
        }
        catch (IOException e)
        {
            throw new InvalidOperationException("The account credential is busy or its lock is unavailable.", e);
        }
    }

    private static SavedSession? ReadSession(SilvortexAccountOptions options) =>
        DecodeSession(PlatformCredentialVault.Load(CredentialService, options.CredentialAccount));

    private static SavedSession? DecodeSession(string? stored)
    {
        // Legacy bare tokens are not subject-bound. Require interactive login rather than migrating blindly.
        if (stored?.Split('\n') is not ["v2", var subject, var until, var token]
            || !ValidSubject(subject)
            || !long.TryParse(until, NumberStyles.None, CultureInfo.InvariantCulture, out var expiry)
            || !ValidRefresh(token)) return null;
        return new(subject, expiry, token);
    }

    private static bool ValidRefresh(string token) => token.Length is >= 32 and <= 512
        && !token.Any(c => char.IsWhiteSpace(c) || char.IsControl(c));

    private static void SaveSession(SilvortexAccountOptions options, SavedSession saved)
    {
        if (!ValidRefresh(saved.Token) || !ValidSubject(saved.Subject))
            throw new InvalidDataException("Invalid refresh credential.");
        PlatformCredentialVault.Store(CredentialService, options.CredentialAccount,
            FormattableString.Invariant($"v2\n{saved.Subject}\n{saved.Until}\n{saved.Token}"));
    }

    private async Task RenewAtExpiryAsync(SilvortexAccountSnapshot authenticated, long expiresAt)
    {
        try
        {
            var delay = DateTimeOffset.FromUnixTimeSeconds(expiresAt) - DateTimeOffset.UtcNow;
            if (delay > TimeSpan.Zero) await Task.Delay(delay, lifetime.Token);
            await RestoreAsync(authenticated);
        }
        catch (OperationCanceledException) when (lifetime.IsCancellationRequested) { }
    }
}
