namespace Stardust.Client;

/// <summary>Пользовательские настройки клиента, которыми владеет ядро. Секретов здесь нет.</summary>
public sealed record LauncherSettings(
    bool DynamicColor = true,
    bool LegacyDesign = false,
    bool Animations = true);
