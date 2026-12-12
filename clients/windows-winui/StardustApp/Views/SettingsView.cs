using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Настройки игры принадлежат ядру: читаем и патчим.</summary>
internal sealed class SettingsView : PageView
{
    public SettingsView(MainWindow shell) : base(shell, "Настройки") { }

    private int _tab;

    protected override async Task LoadAsync()
    {
        var tabs = Segments(_tab, i => { _tab = i; _ = ReloadAsync(); }, "Игра", "О программе");
        tabs.HorizontalAlignment = HorizontalAlignment.Left;
        Add(tabs);
        if (_tab == 1)
        {
            var version = Shell.Version;
            Add(Ui.Setting("\uE946", "Версия", Ui.Text($"Ядро {version.Core} · протокол {version.Protocol}", 12, dim: true), new Grid()));
            var java = (await Api.Minecraft.ListJavaRuntimesAsync(new Empty())).Runtimes;
            Add(Ui.Text("Найденные Java", 14, bold: true));
            if (java.Count == 0) Add(Ui.Text("Пока нет: ядро скачает нужную при запуске.", dim: true));
            foreach (var runtime in java)
                Add(Ui.Card(Ui.Col(2, Ui.Text($"{runtime.Vendor} {runtime.VersionString}"), Ui.Text(runtime.Path, 12, dim: true))));
            AddBanner();
            AddClassicDesign();
            await AddDeveloper();
            return;
        }
        var s = await Api.Settings.GetSettingsAsync(new Empty());
        var memory = new Slider { Minimum = 0, Maximum = 16384, StepFrequency = 512, Value = s.MemoryMb, Width = 220 };
        var memoryText = Ui.Text(Memory(s.MemoryMb), 12, dim: true);
        memory.ValueChanged += async (_, e) =>
        {
            memoryText.Text = Memory((uint)e.NewValue);
            await Patch(memory, new SettingsPatch { MemoryMb = (uint)e.NewValue });
        };
        Add(Ui.Setting("\uE950", "Память для игры", memoryText, memory));
        Add(Choice("\uE7B8", "Java", "Какой сборкой Java запускать игру", s.JavaProvider,
            new[] { "auto", "temurin", "corretto", "system" }, v => new SettingsPatch { JavaProvider = v }));
        Add(Choice("\uE774", "Прокси игры", "Как игра выходит в сеть", s.ProxyType,
            new[] { "none", "system", "builtin", "builtin_socks" }, v => new SettingsPatch { ProxyType = v }));
        Add(Toggle("\uE896", "Подгружать выключенные моды", "Быстрее переключать, нужно больше места",
            s.PreloadDisabledMods, v => new SettingsPatch { PreloadDisabledMods = v }));
    }

    private void AddBanner()
    {
        var box = new ComboBox { MinWidth = 170 };
        foreach (var name in new[] { "Город", "Свет и звёзды", "Мягкие холмы" }) box.Items.Add(name);
        box.SelectedIndex = (int)Banner.Choice;
        box.SelectionChanged += (_, _) => Banner.Choice = (BannerKind)box.SelectedIndex;
        Add(Ui.Setting("\uE771", "Баннер на главной", Ui.Text("Город и холмы меняются вместе с темой", 12, dim: true), box));
    }

    /// <summary>Вернуться к классическому дизайну: ядро остановит это окно и откроет то.</summary>
    // Force: игра и загрузки живут в ядре, закрытие окна их не трогает.
    private void AddClassicDesign()
    {
        var back = new Button { Content = "Переключить" };
        back.Click += async (_, _) =>
        {
            back.IsEnabled = false;
            try
            {
                await Api.Settings.UpdateSettingsAsync(new SettingsPatch { LegacyDesign = true });
                await Api.Launcher.SwitchLauncherAsync(new SwitchLauncherRequest
                    { Variant = LauncherVariant.Gpui, Force = true });
            }
            // Ядро закрывает нас по ходу переключения: ответ может не дойти, это успех.
            catch (Grpc.Core.RpcException error) when (error.Status.Detail.StartsWith("launcher."))
            {
                await Api.Settings.UpdateSettingsAsync(new SettingsPatch { LegacyDesign = false });
                Notify.Toast("Не получилось открыть классический дизайн");
                back.IsEnabled = true;
            }
            catch (Grpc.Core.RpcException) { }
        };
        Add(Ui.Setting("\uE790", "Классический дизайн", Ui.Text("Как в прежнем лаунчере", 12, dim: true), back));
    }

    /// <summary>Режим разработчика, как на маке: сводка одним текстом и копирование.</summary>
    private async Task AddDeveloper()
    {
        var toggle = new ToggleSwitch { IsOn = DeveloperInfo.Enabled, MinWidth = 90, OnContent = "Вкл", OffContent = "Выкл" };
        toggle.Toggled += (_, _) => { DeveloperInfo.Enabled = toggle.IsOn; _ = ReloadAsync(); };
        Add(Ui.Setting("\uEC7A", "Режим разработчика", Ui.Text("Сведения о лаунчере, ядре и сборке", 12, dim: true), toggle));
        if (!toggle.IsOn) return;
        var dump = await DeveloperInfo.TextAsync(Shell);
        var text = Ui.Text(dump, 12);
        text.FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Cascadia Mono");
        text.IsTextSelectionEnabled = true;
        var copy = new Button { Content = "Скопировать", HorizontalAlignment = HorizontalAlignment.Right };
        copy.Click += (_, _) =>
        {
            var package = new Windows.ApplicationModel.DataTransfer.DataPackage();
            package.SetText(dump);
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(package);
            Notify.Toast("Скопировано");
        };
        Add(Ui.Card(Ui.Col(8, text, copy)));
    }

    private static string Label(string value) => value switch
    {
        "auto" => "Автоматически",
        "temurin" => "Temurin",
        "corretto" => "Corretto",
        "system" => "Системная",
        "none" => "Без прокси",
        "builtin" => "Встроенный",
        "builtin_socks" => "Встроенный SOCKS",
        _ => value,
    };

    private static string Memory(uint mb) => mb == 0 ? "Авто (по пресету)" : $"{mb} МБ";

    private Border Choice(string glyph, string title, string detail, string current, string[] values, Func<string, SettingsPatch> patch)
    {
        var box = new ComboBox { ItemsSource = values.Select(Label).ToList(), SelectedIndex = Array.IndexOf(values, current), MinWidth = 180 };
        box.SelectionChanged += async (_, _) => await Patch(box, patch(values[box.SelectedIndex]));
        return Ui.Setting(glyph, title, Ui.Text(detail, 12, dim: true), box);
    }

    private Border Toggle(string glyph, string title, string detail, bool current, Func<bool, SettingsPatch> patch)
    {
        var toggle = new ToggleSwitch { IsOn = current, MinWidth = 90, OnContent = "Вкл", OffContent = "Выкл" };
        toggle.Toggled += async (_, _) => await Patch(toggle, patch(toggle.IsOn));
        return Ui.Setting(glyph, title, Ui.Text(detail, 12, dim: true), toggle);
    }

    private async Task Patch(FrameworkElement owner, SettingsPatch patch)
    {
        try { await Api.Settings.UpdateSettingsAsync(patch); }
        catch (Exception error) { await Ui.Alert(owner, ErrorText.Of(error)); }
    }
}
