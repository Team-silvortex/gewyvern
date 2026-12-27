using System.Diagnostics;

// Single-shot, bounded local request. Never pass data as process arguments.
internal static class LocalReader
{
    public static async Task<ReadOnlyMemory<byte>> RunAsync(
        string executable, string operation, byte[] request, int responseLimit,
        int seconds, CancellationToken lifetime, bool requireSilent = false)
    {
        lifetime.ThrowIfCancellationRequested();
        var info = new ProcessStartInfo(executable)
        {
            UseShellExecute = false,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = requireSilent,
            CreateNoWindow = true,
            ArgumentList = { operation },
        };
        info.Environment.Clear();
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
        deadline.CancelAfter(TimeSpan.FromSeconds(seconds));
        var token = deadline.Token;
        using var child = Process.Start(info) ?? throw new IOException("Missing local reader");
        try
        {
            await child.StandardInput.BaseStream.WriteAsync(request, token).ConfigureAwait(false);
            child.StandardInput.Close();
            var response = new byte[responseLimit + 1];
            var size = await child.StandardOutput.BaseStream.ReadAtLeastAsync(
                response, response.Length, throwOnEndOfStream: false, cancellationToken: token)
                .ConfigureAwait(false);
            if (size == response.Length)
                throw new InvalidDataException("Oversized local response");
            await child.WaitForExitAsync(token).ConfigureAwait(false);
            token.ThrowIfCancellationRequested();
            if (child.ExitCode != 0)
                throw new InvalidDataException("Local reader rejected the request");
            if (requireSilent &&
                await child.StandardError.BaseStream.ReadAsync(new byte[1], token).ConfigureAwait(false) != 0)
                throw new InvalidDataException("Unexpected diagnostics with a local receipt");
            return response.AsMemory(0, size);
        }
        finally
        {
            if (!child.HasExited)
            {
                try { child.Kill(); }
                catch (InvalidOperationException) when (child.HasExited) { }
                await child.WaitForExitAsync().ConfigureAwait(false);
            }
        }
    }
}
