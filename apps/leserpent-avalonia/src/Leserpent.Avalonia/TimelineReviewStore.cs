using System.Security.Cryptography;
using System.Text.Json;

// One opt-in slot per OS profile. The adjacent private key prevents an exported
// progress file alone from disclosing selectors or supplying a substitute plan.
// It is not a trust boundary against another process running as this same user.
internal sealed class TimelineReviewStore(string? parent = null)
{
    internal sealed class Changed : Exception;

    private const int MaxBytes = 64 * 1024;
    private const int Nonce = 12;
    private const int Tag = 16;
    private const int KeySize = 32;
    private const UnixFileMode PrivateFile = UnixFileMode.UserRead | UnixFileMode.UserWrite;
    private const UnixFileMode PrivateDirectory = PrivateFile | UnixFileMode.UserExecute;

    private string Root => Path.Combine(parent ?? LeserpentDataPaths.LocalDirectory(), "timeline-review-v1");
    private string Slot => Path.Combine(Root, "progress");
    private string Key => Path.Combine(Root, "profile.key");
    private string Pending => Path.Combine(Root, "pending");

    private static void CheckPath(string path, bool directory, bool owned)
    {
        if (new FileInfo(path).LinkTarget != null)
            throw new InvalidDataException("Refusing a linked review path");
        if (!File.Exists(path) && !Directory.Exists(path)) return;
        var attributes = File.GetAttributes(path);
        if ((attributes & (FileAttributes.ReparsePoint | FileAttributes.Device)) != 0
            || attributes.HasFlag(FileAttributes.Directory) != directory
            || (owned && !OperatingSystem.IsWindows()
                && File.GetUnixFileMode(path) != (directory ? PrivateDirectory : PrivateFile)))
            throw new InvalidDataException("Unsafe local review location");
    }

    private void CheckRoot()
    {
        CheckPath(Path.GetDirectoryName(Root)!, directory: true, owned: false);
        CheckPath(Root, directory: true, owned: true);
    }

    private static FileStream Create(string path, FileMode mode)
    {
        CheckPath(path, directory: false, owned: true);
        var options = new FileStreamOptions { Mode = mode, Access = FileAccess.ReadWrite, Share = FileShare.None };
        if (!OperatingSystem.IsWindows()) options.UnixCreateMode = PrivateFile;
        return new FileStream(path, options);
    }

    private FileStream Acquire()
    {
        CheckRoot();
        if (OperatingSystem.IsWindows()) Directory.CreateDirectory(Root);
        else Directory.CreateDirectory(Root, PrivateDirectory);
        CheckRoot();
        // Never unlink the lock while another writer could hold this inode.
        return Create(Path.Combine(Root, "writer.lock"), FileMode.OpenOrCreate);
    }

    private static byte[] Read(string path, int limit)
    {
        CheckPath(path, directory: false, owned: true);
        using var file = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read | FileShare.Delete);
        var length = file.Length;
        if (length > limit) throw new InvalidDataException("Oversized review file");
        var data = new byte[(int)length];
        file.ReadExactly(data);
        if (file.ReadByte() != -1) throw new InvalidDataException("Review file changed");
        return data;
    }

    // Inspecting a new profile does not create even the parent directory.
    internal string? Inspect() => Revision(out _);

    private string? Revision(out byte[]? payload)
    {
        payload = null;
        CheckRoot();
        CheckPath(Slot, directory: false, owned: true);
        if (!File.Exists(Slot)) return null;
        var info = new FileInfo(Slot);
        if (info.Length > MaxBytes)
            return FormattableString.Invariant($"oversize:{info.Length}:{info.LastWriteTimeUtc.Ticks}");
        payload = Read(Slot, MaxBytes);
        return Convert.ToHexString(SHA256.HashData(payload));
    }

    private byte[] KeyBytes()
    {
        var key = Read(Key, KeySize);
        if (key.Length != KeySize) throw new InvalidDataException("Invalid local review key");
        return key;
    }

    internal TimelineReview Load(string expected)
    {
        if (Revision(out var payload) != expected) throw new Changed();
        if (payload == null || payload.Length <= Nonce + Tag || !File.Exists(Key))
            throw new InvalidDataException("Incomplete local review");
        var bytes = new byte[payload.Length - Nonce - Tag];
        var key = KeyBytes();
        try
        {
            using var aes = new AesGcm(key, Tag);
            aes.Decrypt(payload.AsSpan(0, Nonce), payload.AsSpan(Nonce + Tag), payload.AsSpan(Nonce, Tag),
                bytes, "leserpent.timeline-review/1"u8);
            var review = JsonSerializer.Deserialize(bytes, TimelineReviewJson.Default.TimelineReview)
                ?? throw new InvalidDataException("Empty local review");
            review.Validate();
            return review;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(bytes);
        }
    }

    private void Write(string path, byte[] bytes)
    {
        // A crash can leave a staging file. Only the current lock owner may reclaim it.
        CheckPath(Pending, directory: false, owned: true);
        File.Delete(Pending);
        try
        {
            using (var stream = Create(Pending, FileMode.CreateNew))
            {
                stream.Write(bytes);
                stream.Flush(true);
            }
            File.Move(Pending, path, overwrite: true);
        }
        finally { File.Delete(Pending); }
    }

    internal string Save(string? expected, TimelineReview review)
    {
        review.Validate();
        using var lease = Acquire();
        if (Inspect() != expected) throw new Changed();
        var bytes = JsonSerializer.SerializeToUtf8Bytes(review, TimelineReviewJson.Default.TimelineReview);
        if (bytes.Length > MaxBytes - Nonce - Tag) throw new InvalidDataException("Review too large");
        var key = expected == null ? RandomNumberGenerator.GetBytes(KeySize) : KeyBytes();
        try
        {
            var payload = new byte[Nonce + Tag + bytes.Length];
            RandomNumberGenerator.Fill(payload.AsSpan(0, Nonce));
            using var aes = new AesGcm(key, Tag);
            aes.Encrypt(payload.AsSpan(0, Nonce), bytes, payload.AsSpan(Nonce + Tag),
                payload.AsSpan(Nonce, Tag), "leserpent.timeline-review/1"u8);
            if (expected == null)
            {
                CheckPath(Key, directory: false, owned: true);
                Write(Key, key);
            }
            Write(Slot, payload);
            return Convert.ToHexString(SHA256.HashData(payload));
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(bytes);
        }
    }

    internal void Forget(string expected)
    {
        using var lease = Acquire();
        if (Inspect() != expected) throw new Changed();
        CheckPath(Key, directory: false, owned: true);
        CheckPath(Pending, directory: false, owned: true);
        File.Delete(Pending);
        File.Delete(Slot);
        File.Delete(Key);
    }
}
