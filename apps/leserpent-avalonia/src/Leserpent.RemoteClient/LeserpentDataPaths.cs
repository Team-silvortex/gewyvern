public static class LeserpentDataPaths
{
    public static string LocalDirectory()
    {
        // A new Linux profile may not have an XDG data directory yet.
        // Merely planning a read must neither create it nor fall back to cwd.
        var root = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData,
            OperatingSystem.IsLinux() ? Environment.SpecialFolderOption.DoNotVerify
                : Environment.SpecialFolderOption.None);
        if (!Path.IsPathFullyQualified(root) || File.Exists(root))
            throw new InvalidOperationException("local application data directory is unavailable");
        return Path.Combine(root, "leserpent");
    }
}
