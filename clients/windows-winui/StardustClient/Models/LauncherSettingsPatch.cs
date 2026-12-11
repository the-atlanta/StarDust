namespace Stardust.Client;

/// <summary>
/// Частичное обновление настроек. <c>null</c> означает «не менять»,
/// поэтому патч с одним полем сохраняет остальные значения.
/// </summary>
public sealed record LauncherSettingsPatch(
    bool? DynamicColor = null,
    bool? LegacyDesign = null,
    bool? Animations = null);
