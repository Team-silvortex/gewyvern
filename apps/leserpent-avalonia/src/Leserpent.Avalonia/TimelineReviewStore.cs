using System.Security.Cryptography;
using System.Text.Json;

// One opt-in slot per OS profile. The adjacent private key prevents an exported
// progress file alone from disclosing selectors or supplying a substitute plan.
// It is not a trust boundary against another process running as this same user.
internal sealed class TimelineReviewStore(string? parent = null, Action<TimelineReviewStore.Boundary>? probe = null)
{
    // Only disposable desktop fixtures pause here; never pass the record or its location.
    internal enum Boundary { Inspecting, Empty, Decoded, Saving, Staged, Published, Removing, Removed }
    internal sealed class Changed : Exception;
    internal readonly record struct Version(string? Content, Guid EmptyGeneration = default)
    {
        internal bool HasProgress => Content != null;
    }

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
    private string EmptyStamp => Path.Combine(Root, "empty.version");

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
    internal Version Inspect()
    {
        probe?.Invoke(Boundary.Inspecting);
        return Revision(out _);
    }

    private Version Revision(out byte[]? payload)
    {
        payload = null;
        CheckRoot();
        CheckPath(Slot, directory: false, owned: true);
        if (!File.Exists(Slot))
        {
            probe?.Invoke(Boundary.Empty);
            var empty = EmptyVersion();
            // Forget prepares its marker while the old record still wins.
            // Never combine an earlier absence with that future marker.
            if (File.Exists(Slot)) throw new Changed();
            return empty;
        }
        var info = new FileInfo(Slot);
        if (info.Length > MaxBytes)
            return new(FormattableString.Invariant($"oversize:{info.Length}:{info.LastWriteTimeUtc.Ticks}"));
        payload = Read(Slot, MaxBytes);
        return new(Convert.ToHexString(SHA256.HashData(payload)));
    }

    private Version EmptyVersion()
    {
        CheckPath(EmptyStamp, directory: false, owned: true);
        if (!File.Exists(EmptyStamp)) return default;
        var stamp = Read(EmptyStamp, 16);
        var generation = stamp.Length == 16 ? new Guid(stamp) : Guid.Empty;
        if (generation == Guid.Empty) throw new InvalidDataException("Invalid empty review version");
        return new(null, generation);
    }

    private byte[] KeyBytes()
    {
        var key = Read(Key, KeySize);
        if (key.Length != KeySize) throw new InvalidDataException("Invalid local review key");
        return key;
    }

    internal TimelineReview Load(Version expected)
    {
        TimelineReview review;
        try { review = Decode(expected); }
        catch (Exception error) when (error is IOException or InvalidDataException or CryptographicException
            or JsonException)
        {
            // A concurrent forget/replacement can also invalidate the old key.
            if (Inspect() != expected) throw new Changed();
            throw;
        }
        probe?.Invoke(Boundary.Decoded);
        if (Inspect() != expected) throw new Changed();
        return review;
    }

    private TimelineReview Decode(Version expected)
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
            if (probe != null && path == Slot) probe(Boundary.Staged);
            File.Move(Pending, path, overwrite: true);
            if (probe != null && path == Slot) probe(Boundary.Published);
        }
        finally { File.Delete(Pending); }
    }

    internal Version Save(Version expected, TimelineReview review)
    {
        review.Validate();
        probe?.Invoke(Boundary.Saving);
        using var lease = Acquire();
        if (Inspect() != expected) throw new Changed();
        var bytes = JsonSerializer.SerializeToUtf8Bytes(review, TimelineReviewJson.Default.TimelineReview);
        if (bytes.Length > MaxBytes - Nonce - Tag) throw new InvalidDataException("Review too large");
        var key = expected.HasProgress ? KeyBytes() : RandomNumberGenerator.GetBytes(KeySize);
        try
        {
            var payload = new byte[Nonce + Tag + bytes.Length];
            RandomNumberGenerator.Fill(payload.AsSpan(0, Nonce));
            using var aes = new AesGcm(key, Tag);
            aes.Encrypt(payload.AsSpan(0, Nonce), bytes, payload.AsSpan(Nonce + Tag),
                payload.AsSpan(Nonce, Tag), "leserpent.timeline-review/1"u8);
            if (!expected.HasProgress)
            {
                CheckPath(Key, directory: false, owned: true);
                Write(Key, key);
            }
            Write(Slot, payload);
            return new(Convert.ToHexString(SHA256.HashData(payload)));
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(bytes);
        }
    }

    internal Version Forget(Version expected)
    {
        using var lease = Acquire();
        if (!expected.HasProgress || Inspect() != expected) throw new Changed();
        CheckPath(Key, directory: false, owned: true);
        CheckPath(EmptyStamp, directory: false, owned: true);
        // Publish the next empty version first. Until the slot disappears its
        // payload still wins; afterwards no earlier empty window can recreate it.
        var empty = Guid.NewGuid();
        Write(EmptyStamp, empty.ToByteArray());
        probe?.Invoke(Boundary.Removing);
        File.Delete(Slot);
        probe?.Invoke(Boundary.Removed);
        File.Delete(Key);
        return new(null, empty);
    }
}
