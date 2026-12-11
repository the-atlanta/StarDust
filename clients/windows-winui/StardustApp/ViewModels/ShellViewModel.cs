using System.Collections.ObjectModel;
using System.ComponentModel;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Stardust.Client;

namespace Stardust.App.ViewModels;

/// <summary>
/// Общее состояние оболочки: подключение к ядру, настройки, логи и
/// демонстрационные данные разделов. Бизнес-логики нет: всё, что касается
/// игры, файлов и секретов, остаётся в ядре.
/// </summary>
public partial class ShellViewModel : ObservableObject
{
    private readonly ILauncherBackend _backend;
    private bool _suppressSettingsPush;

    public ShellViewModel(ILauncherBackend backend, bool isMock)
    {
        _backend = backend ?? throw new ArgumentNullException(nameof(backend));
        IsMock = isMock;

        foreach (var mod in Mods)
        {
            mod.PropertyChanged += OnModChanged;
        }

        RefreshBuildSummary();
    }

    public bool IsMock { get; }

    public string ModeLabel => IsMock ? "Демо-режим (mock)" : "Локальное ядро";

    // ------------------------------------------------------------------
    // Подключение к ядру
    // ------------------------------------------------------------------

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasConnectionError))]
    private string? _connectionError;

    [ObservableProperty]
    private string _coreVersionText = "не подключено";

    [ObservableProperty]
    private bool _isConnected;

    public bool HasConnectionError => !string.IsNullOrEmpty(ConnectionError);

    [RelayCommand]
    private async Task ConnectAsync(CancellationToken cancellationToken)
    {
        IsConnected = false;
        ConnectionError = null;

        try
        {
            var version = await _backend.VersionAsync(cancellationToken);
            var healthy = await _backend.HealthAsync(cancellationToken);
            if (!healthy)
            {
                throw new LauncherBackendException(
                    LauncherBackendErrorKind.Unavailable,
                    "Ядро запущено, но не готово принимать запросы.");
            }

            CoreVersionText = $"ядро {version.Core} · протокол {version.Protocol}";
            IsConnected = true;

            await LoadSettingsAsync(cancellationToken);
            await LoadLogsAsync(cancellationToken);
        }
        catch (OperationCanceledException)
        {
            // Отмена из UI - не ошибка подключения.
        }
        catch (LauncherBackendException error)
        {
            ConnectionError = error.Message;
        }
        catch (Exception error)
        {
            ConnectionError = $"Не удалось подключиться к локальному ядру Stardust: {error.Message}";
        }
    }

    // ------------------------------------------------------------------
    // Главная: демонстрационные данные сборки и запуска
    // ------------------------------------------------------------------

    [ObservableProperty]
    private string _buildName = "Stardust";

    [ObservableProperty]
    private string _buildVersion = "0.4.9";

    [ObservableProperty]
    private string _minecraftVersion = "1.21.1";

    [ObservableProperty]
    private string _loaderName = "NeoForge 21.1.234";

    [ObservableProperty]
    private double _launchProgress;

    [ObservableProperty]
    private string _launchStatus = "Готово к запуску";

    [ObservableProperty]
    private bool _isLaunchBusy;

    [ObservableProperty]
    private bool _isInstalled;

    [ObservableProperty]
    private string _playButtonText = "Установить";

    public string BuildSubtitle => $"Minecraft {MinecraftVersion} · {LoaderName}";

    [RelayCommand(CanExecute = nameof(CanPlay))]
    private async Task PlayAsync()
    {
        if (!IsMock)
        {
            LaunchStatus = "Управление сборкой и запуском ещё не подключено к ядру.";
            return;
        }

        IsLaunchBusy = true;
        try
        {
            if (!IsInstalled)
            {
                PlayButtonText = "Установка…";
                for (var step = 1; step <= 10; step++)
                {
                    LaunchProgress = step * 10;
                    LaunchStatus = $"Скачивание сборки… {step * 10}%";
                    await Task.Delay(120);
                }

                IsInstalled = true;
                LaunchStatus = "Сборка установлена";
                PlayButtonText = "Играть";
            }
            else
            {
                PlayButtonText = "Запуск…";
                for (var step = 1; step <= 10; step++)
                {
                    LaunchProgress = step * 10;
                    LaunchStatus = $"Запуск Minecraft… {step * 10}%";
                    await Task.Delay(100);
                }

                LaunchStatus = "Игра запущена (демонстрация)";
                PlayButtonText = "Играть";
            }
        }
        finally
        {
            IsLaunchBusy = false;
        }
    }

    private bool CanPlay() => !IsLaunchBusy;

    partial void OnIsLaunchBusyChanged(bool value) => PlayCommand.NotifyCanExecuteChanged();

    // ------------------------------------------------------------------
    // Сборка: профили и моды (демонстрационные данные)
    // ------------------------------------------------------------------

    public ObservableCollection<string> Profiles { get; } = new() { "Производительность", "Качество" };

    public ObservableCollection<ModItem> Mods { get; } = new()
    {
        new ModItem("Sodium", "Оптимизация рендера", 1.4, "Производительность", true),
        new ModItem("Iris Shaders", "Поддержка шейдеров", 12.8, "Качество", true),
        new ModItem("Distant Horizons", "Дальний LOD без просадок", 8.1, "Качество", true, "Voxy"),
        new ModItem("Voxy", "Альтернативный LOD-рендер", 6.7, "Качество", true, "Distant Horizons"),
        new ModItem("Lithium", "Оптимизация игровой логики", 0.9, "Производительность", true),
        new ModItem("FancyMenu", "Кастомизация меню", 3.2, null, false),
        new ModItem("Better Clouds", "Красивые облака", 2.1, "Качество", false),
        new ModItem("AsyncParticles", "Асинхронные частицы", 0.4, "Производительность", true),
        new ModItem("Continuity", "Связанные текстуры", 1.1, "Качество", true),
        new ModItem("ModMenu", "Меню модов", 0.7, null, true),
    };

    [ObservableProperty]
    private int _selectedProfileIndex;

    [ObservableProperty]
    private string _enabledModCountText = string.Empty;

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasConflict))]
    private string? _conflictText;

    [ObservableProperty]
    private ModItem? _conflictingMod;

    public bool HasConflict => !string.IsNullOrEmpty(ConflictText);

    public string BuildHeader => $"Stardust {BuildVersion}";

    public string BuildSummary => $"Minecraft {MinecraftVersion} · {LoaderName} · {Mods.Count} модов · 2.4 ГБ";

    partial void OnSelectedProfileIndexChanged(int value) => ApplyProfile(value);

    private void ApplyProfile(int index)
    {
        if (index < 0 || index >= Profiles.Count)
        {
            return;
        }

        var profile = Profiles[index];
        foreach (var mod in Mods)
        {
            if (mod.Profile is null)
            {
                continue;
            }

            mod.IsLocked = mod.Profile != profile;
            if (mod.IsLocked)
            {
                mod.IsEnabled = false;
            }
        }
    }

    private void OnModChanged(object? sender, PropertyChangedEventArgs args)
    {
        if (args.PropertyName is nameof(ModItem.IsEnabled) or nameof(ModItem.IsLocked))
        {
            RefreshBuildSummary();
        }
    }

    private void RefreshBuildSummary()
    {
        var enabled = Mods.Where(mod => mod.IsEnabled).ToList();
        EnabledModCountText = $"включено {enabled.Count} из {Mods.Count}";

        var conflict = FindConflict(enabled);
        ConflictText = conflict is null
            ? null
            : $"Конфликт: {conflict.Value.First.Name} ↔ {conflict.Value.Second.Name} - оба включены.";
        ConflictingMod = conflict?.Second;
    }

    private static (ModItem First, ModItem Second)? FindConflict(IReadOnlyList<ModItem> enabled)
    {
        for (var i = 0; i < enabled.Count; i++)
        {
            for (var j = i + 1; j < enabled.Count; j++)
            {
                var first = enabled[i];
                var second = enabled[j];
                if (first.ConflictsWith.Contains(second.Name) || second.ConflictsWith.Contains(first.Name))
                {
                    return (first, second);
                }
            }
        }

        return null;
    }

    [RelayCommand]
    private void DisableConflictingMod()
    {
        if (ConflictingMod is { } mod)
        {
            mod.IsEnabled = false;
        }
    }

    // ------------------------------------------------------------------
    // Настройки
    // ------------------------------------------------------------------

    [ObservableProperty]
    private bool _animations = true;

    [ObservableProperty]
    private bool _legacyDesign;

    [ObservableProperty]
    private double _memoryGb = 6;

    [ObservableProperty]
    private int _javaProviderIndex;

    [ObservableProperty]
    private int _proxyIndex;

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasSettingsError))]
    private string? _settingsError;

    public bool HasSettingsError => !string.IsNullOrEmpty(SettingsError);

    public IReadOnlyList<string> JavaProviders { get; } = new[]
    {
        "Temurin (авто)", "Corretto", "Microsoft", "Zulu", "Системная", "Свой путь",
    };

    public IReadOnlyList<string> Proxies { get; } = new[]
    {
        "Встроенный", "SOCKS5", "Системный", "Без прокси",
    };

    public string MemoryText => $"{MemoryGb:0} ГБ";

    partial void OnMemoryGbChanged(double value) => OnPropertyChanged(nameof(MemoryText));

    partial void OnAnimationsChanged(bool value) => PushSettings();

    partial void OnLegacyDesignChanged(bool value) => PushSettings();

    private void PushSettings()
    {
        if (_suppressSettingsPush)
        {
            return;
        }

        _ = PushSettingsAsync();
    }

    private async Task PushSettingsAsync()
    {
        try
        {
            await _backend.UpdateSettingsAsync(
                new LauncherSettingsPatch(Animations: Animations, LegacyDesign: LegacyDesign));
            SettingsError = null;
        }
        catch (Exception error) when (error is LauncherBackendException or NotSupportedException)
        {
            SettingsError = error.Message;
        }
    }

    private async Task LoadSettingsAsync(CancellationToken cancellationToken)
    {
        try
        {
            ApplySettings(await _backend.GetSettingsAsync(cancellationToken));
            SettingsError = null;
        }
        catch (Exception error) when (error is LauncherBackendException or NotSupportedException)
        {
            SettingsError = error.Message;
        }
    }

    private void ApplySettings(LauncherSettings settings)
    {
        _suppressSettingsPush = true;
        try
        {
            Animations = settings.Animations;
            LegacyDesign = settings.LegacyDesign;
        }
        finally
        {
            _suppressSettingsPush = false;
        }
    }

    // ------------------------------------------------------------------
    // Логи
    // ------------------------------------------------------------------

    public ObservableCollection<LauncherLogEntry> Logs { get; } = new();

    public IReadOnlyList<string> LogLevels { get; } = new[]
    {
        "Все уровни", "DEBUG", "INFO", "WARN", "ERROR", "Без уровня",
    };

    [ObservableProperty]
    private int _logLevelIndex;

    [ObservableProperty]
    private string _logSearch = string.Empty;

    [ObservableProperty]
    private string _filteredLogText = string.Empty;

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasLogsError))]
    private string? _logsError;

    public bool HasLogsError => !string.IsNullOrEmpty(LogsError);

    partial void OnLogSearchChanged(string value) => ApplyLogFilter();

    partial void OnLogLevelIndexChanged(int value) => ApplyLogFilter();

    [RelayCommand]
    private async Task RefreshLogsAsync(CancellationToken cancellationToken) =>
        await LoadLogsAsync(cancellationToken);

    private async Task LoadLogsAsync(CancellationToken cancellationToken)
    {
        try
        {
            var entries = await _backend.GetLogsAsync(cancellationToken);
            Logs.Clear();
            foreach (var entry in entries)
            {
                Logs.Add(entry);
            }

            LogsError = null;
        }
        catch (NotSupportedException error)
        {
            Logs.Clear();
            LogsError = error.Message;
        }
        catch (LauncherBackendException error)
        {
            Logs.Clear();
            LogsError = error.Message;
        }

        ApplyLogFilter();
    }

    private void ApplyLogFilter()
    {
        IEnumerable<LauncherLogEntry> filtered = Logs;
        filtered = LogLevelIndex switch
        {
            1 => filtered.Where(entry => entry.Level == LauncherLogLevel.Debug),
            2 => filtered.Where(entry => entry.Level == LauncherLogLevel.Info),
            3 => filtered.Where(entry => entry.Level == LauncherLogLevel.Warn),
            4 => filtered.Where(entry => entry.Level == LauncherLogLevel.Error),
            5 => filtered.Where(entry => entry.Level == LauncherLogLevel.Unspecified),
            _ => filtered,
        };

        var search = LogSearch.Trim();
        if (search.Length > 0)
        {
            filtered = filtered.Where(entry =>
                entry.Rendered.Contains(search, StringComparison.OrdinalIgnoreCase));
        }

        var rows = filtered.Select(entry => entry.Rendered).ToList();
        FilteredLogText = rows.Count == 0
            ? HasLogsError ? string.Empty : "Нет строк - измените фильтр или поиск."
            : string.Join(Environment.NewLine, rows);
    }

    // ------------------------------------------------------------------
    // Сервер и новости (демонстрационные данные)
    // ------------------------------------------------------------------

    public string ServerHost { get; } = "play.stardust-mc.xyz";

    public string ServerSummary { get; } = "онлайн · 8 из 20 игроков · пинг 42 мс";

    public string ServerPlayersText { get; } = "8 / 20";

    public string ServerPingText { get; } = "42 мс";

    public string ServerTpsText { get; } = "19.8";

    public string ServerMsptText { get; } = "24.3 мс";

    public string ServerUptimeText { get; } = "6 д 4 ч";

    public ObservableCollection<string> ServerPlayers { get; } = new()
    {
        "Nikki", "Steve", "Alex", "Kai", "Mira", "Dima", "Lera", "Sasha",
    };

    public ObservableCollection<NewsItem> News { get; } = new()
    {
        new NewsItem
        {
            Title = "Сборка 0.4.9: новые моды и исправления",
            Meta = "Nikki · сегодня · закреплено",
            Marker = "●",
            Body = "Обновили профили «Производительность» и «Качество», починили краш при выходе "
                + "из мира и добавили три новых опциональных мода. Синхронизация пройдёт "
                + "автоматически при следующем запуске.",
        },
        new NewsItem
        {
            Title = "Сезон 2 стартовал",
            Meta = "Nikki · вчера",
            Marker = "●",
            Body = "Статистика прошлого сезона заархивирована, лидерборды обнулены. Спасибо всем, "
                + "кто играл: в сезоне 1 было 128 игроков и 9400 часов онлайна.",
        },
        new NewsItem
        {
            Title = "Новый клиент для Windows",
            Meta = "Nikki · 3 дня назад",
            Marker = string.Empty,
            Body = "Переносим лаунчер на нативный WinUI 3. Старый интерфейс останется доступен, "
                + "пока новый набирает форму.",
        },
    };
}
