using System.Net.Security;
using System.Runtime.InteropServices;
using System.Security.Cryptography.X509Certificates;

// SocketsHttpHandler can build a generic X509 chain without the SSL policy's hostname.
// Re-evaluate only a missing trust anchor with macOS user/system trust for the exact host.
internal static class MacAccountTls
{
    public static void Apply(SocketsHttpHandler handler, string host) =>
        handler.SslOptions.RemoteCertificateValidationCallback = (_, leaf, chain, errors) =>
        {
            if (errors == SslPolicyErrors.None) return true;
            if (errors != SslPolicyErrors.RemoteCertificateChainErrors || leaf is null || chain is null
                || chain.ChainElements.Count is < 1 or > 12
                || chain.ChainStatus.Any(s => (s.Status & ~(X509ChainStatusFlags.UntrustedRoot
                    | X509ChainStatusFlags.PartialChain)) != 0)
                || !leaf.GetRawCertData().AsSpan().SequenceEqual(chain.ChainElements[0].Certificate.RawData))
                return false;
            return Verify(chain, host);
        };

    private static bool Verify(X509Chain chain, string host)
    {
        var certs = new nint[chain.ChainElements.Count];
        nint array = 0, name = 0, policy = 0, trust = 0;
        try
        {
            for (var i = 0; i < certs.Length; i++)
            {
                var der = chain.ChainElements[i].Certificate.RawData;
                var data = CFDataCreate(0, der, der.Length);
                if (data == 0) return false;
                try { certs[i] = SecCertificateCreateWithData(0, data); }
                finally { CFRelease(data); }
                if (certs[i] == 0) return false;
            }
            array = CFArrayCreate(0, certs, certs.Length, 0);
            name = CFStringCreateWithCString(0, host, 0x08000100);
            if (name == 0 || array == 0) return false;
            policy = SecPolicyCreateSSL(1, name);
            return policy != 0 && SecTrustCreateWithCertificates(array, policy, out trust) == 0
                && SecTrustSetNetworkFetchAllowed(trust, 0) == 0 && SecTrustEvaluateWithError(trust, 0) != 0;
        }
        finally
        {
            foreach (var handle in new[] { trust, policy, name, array }) if (handle != 0) CFRelease(handle);
            foreach (var cert in certs) if (cert != 0) CFRelease(cert);
        }
    }

    private const string CF = "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation";
    private const string Security = "/System/Library/Frameworks/Security.framework/Security";
    [DllImport(CF)] private static extern nint CFDataCreate(nint allocator, byte[] data, nint length);
    [DllImport(CF)] private static extern nint CFArrayCreate(nint allocator, [In] nint[] values, nint count, nint callbacks);
    [DllImport(CF)] private static extern nint CFStringCreateWithCString(nint allocator, [MarshalAs(UnmanagedType.LPUTF8Str)] string value, uint encoding);
    [DllImport(CF)] private static extern void CFRelease(nint handle);
    [DllImport(Security)] private static extern nint SecCertificateCreateWithData(nint allocator, nint data);
    [DllImport(Security)] private static extern nint SecPolicyCreateSSL(byte server, nint host);
    [DllImport(Security)] private static extern int SecTrustCreateWithCertificates(nint certificates, nint policies, out nint trust);
    [DllImport(Security)] private static extern int SecTrustSetNetworkFetchAllowed(nint trust, byte allowed);
    [DllImport(Security)] private static extern byte SecTrustEvaluateWithError(nint trust, nint error);
}
