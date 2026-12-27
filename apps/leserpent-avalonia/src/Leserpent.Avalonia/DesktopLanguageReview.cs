using Avalonia.Input;

internal sealed record DesktopLanguageChoice(
    string Preference,
    DesktopLocaleDefinition Locale,
    string DisplayName)
{
    public override string ToString() => DisplayName;
}

internal sealed class DesktopLanguageReview
{
    private readonly DesktopLocalization localization;
    public IReadOnlyList<DesktopLanguageChoice> Choices { get; }
    public DesktopLanguageChoice Current => Choices.Single(c => c.Preference == localization.Preference);

    public DesktopLanguageReview(DesktopLocalization localization)
    {
        this.localization = localization;
        var system = localization.SystemLanguage;
        Choices =
        [
            new(DesktopLocalization.SystemPreference, system,
                $"{localization.Text(DesktopTextKey.FollowSystem)} · {system.NativeName}"),
            .. DesktopLocalization.OfficialLocales.Select(locale => new DesktopLanguageChoice(
                locale.Locale, locale, locale.NativeName == locale.Name
                    ? locale.Name : $"{locale.NativeName} · {locale.Name}")),
        ];
    }

    // A pinned locale and Follow System are distinct even when both resolve to English today.
    public bool IsPending(DesktopLanguageChoice? choice) =>
        choice != null && choice.Preference != localization.Preference;

    public string Describe(DesktopLanguageChoice? choice)
    {
        var current = localization.Format(DesktopTextKey.LanguageCurrent, Current.DisplayName);
        return choice != null && IsPending(choice)
            ? current + "\n" + localization.Format(DesktopTextKey.LanguagePending, choice.DisplayName)
            : current;
    }

    internal enum Shortcut { None, CloseMenu, Cancel, Apply, Block }
    internal static KeyModifiers ApplyModifier => OperatingSystem.IsMacOS() ? KeyModifiers.Meta : KeyModifiers.Control;

    internal static Shortcut ResolveShortcut(Key key, KeyModifiers modifiers, bool menuOpen, bool canApply)
    {
        if (key == Key.Escape && modifiers == KeyModifiers.None)
            return menuOpen ? Shortcut.CloseMenu : Shortcut.Cancel;
        if (key != Key.Enter || modifiers != ApplyModifier) return Shortcut.None;
        return canApply && !menuOpen ? Shortcut.Apply : Shortcut.Block;
    }

    public static void VerifyContract()
    {
        foreach (var locale in DesktopLocalization.OfficialLocales)
        {
            var system = locale.Locale == "zh-CN" ? "en-US" : "zh-Hans-CN";
            var expected = locale.Locale == "zh-CN" ? "en" : "zh-CN";
            var local = DesktopLocalization.ForVerification(locale.Locale, system);
            var review = new DesktopLanguageReview(local);
            var following = review.Choices[0];
            var current = review.Describe(null);
            if (review.Choices.Count != 31 || review.Current.Locale != locale
                || !current.Contains(review.Current.DisplayName, StringComparison.Ordinal)
                || following.Preference != DesktopLocalization.SystemPreference
                || following.Locale.Locale != expected
                || !following.DisplayName.Contains(following.Locale.NativeName, StringComparison.Ordinal)
                || review.IsPending(null))
                throw new InvalidDataException("Language preview confused the pinned and system choices");

            foreach (var choice in review.Choices)
            {
                var pending = choice.Preference != locale.Locale;
                var description = review.Describe(choice);
                if (review.IsPending(choice) != pending
                    || (description != current) != pending
                    || !description.StartsWith(current, StringComparison.Ordinal)
                    || !description.Contains(choice.DisplayName, StringComparison.Ordinal)
                    || local.Preference != locale.Locale || local.Active != locale)
                    throw new InvalidDataException("Review did not preserve the active language");
            }
        }

        var auto = DesktopLocalization.ForVerification(DesktopLocalization.SystemPreference, "en-US");
        var same = new DesktopLanguageReview(auto);
        var english = same.Choices.Single(c => c.Preference == "en");
        if (same.Current.Locale != english.Locale || !same.IsPending(english)
            || same.IsPending(same.Current) || same.Describe(english) == same.Describe(null))
            throw new InvalidDataException("An explicit pin was lost in the language preview");

        if (ResolveShortcut(Key.Enter, ApplyModifier, false, true) != Shortcut.Apply
            || ResolveShortcut(Key.Enter, ApplyModifier, true, true) != Shortcut.Block
            || ResolveShortcut(Key.Enter, ApplyModifier, false, false) != Shortcut.Block
            || ResolveShortcut(Key.Enter, ApplyModifier | KeyModifiers.Shift, false, true) != Shortcut.None
            || ResolveShortcut(Key.Enter, KeyModifiers.None, false, true) != Shortcut.None
            || ResolveShortcut(Key.Escape, KeyModifiers.None, true, true) != Shortcut.CloseMenu
            || ResolveShortcut(Key.Escape, KeyModifiers.None, false, false) != Shortcut.Cancel
            || ResolveShortcut(Key.Escape, KeyModifiers.Alt, false, true) != Shortcut.None)
            throw new InvalidDataException("Language settings shortcut ownership drifted");
    }
}
