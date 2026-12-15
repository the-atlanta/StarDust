using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.App.Views;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App;

/// <summary>Оболочка: подключение → (ядро недоступно | вход | разделы).</summary>
public sealed partial class MainWindow : Window
{
    private readonly Dictionary<string, (string Title, string Glyph, Func<MainWindow, PageView> Make)> _pages = new()
    {
        ["home"] = ("Главная", "\uE80F", s => new HomeView(s)),
        ["build"] = ("Сборка", "\uE7B8", s => new BuildView(s)),
        ["rating"] = ("Рейтинг", "\uE9D2", s => new RatingView(s)),
        ["achievements"] = ("Достижения", "\uE734", s => new AchievementsView(s)),
        ["map"] = ("Карта", "\uE707", s => new MapView(s)),
        ["server"] = ("Статус", "\uE968", s => new ServerView(s)),
        ["news"] = ("Новости", "\uE789", s => new NewsView(s)),
        ["logs"] = ("Логи", "\uE8E4", s => new LogsView(s)),
        ["account"] = ("Аккаунт", "\uE77B", s => new AccountView(s)),
        ["settings"] = ("Настройки", "\uE713", s => new SettingsView(s)),
    };

    private PageView? _page;
    private readonly Dictionary<string, PageView> _kept = [];
    private NavigationView? _nav;
    private NavigationViewItem? _account;
    private TitleStrip? _strip;
    private readonly Stack<string> _history = new();
    private string _current = "";

    public MainWindow()
    {
        InitializeComponent();
        SystemBackdrop = WinStyle.Backdrop();
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "stardust.ico"));
        ExtendsContentIntoTitleBar = true;
        AppWindow.TitleBar.PreferredHeightOption = Microsoft.UI.Windowing.TitleBarHeightOption.Tall;
        // Не больше рабочей области: на невысоких экранах окно целиком
        // уезжало вниз и футер меню (аккаунт/настройки) срезался.
        var work = Microsoft.UI.Windowing.DisplayArea
            .GetFromWindowId(AppWindow.Id, Microsoft.UI.Windowing.DisplayAreaFallback.Primary).WorkArea;
        AppWindow.Resize(new Windows.Graphics.SizeInt32(
            Math.Min(1180, work.Width), Math.Min(780, work.Height)));
        MinimumSize.Apply(this, 530, 400);
        Api = new CoreClient(CoreProcess.Address);
        Launch = new LaunchSession(Api);
        var find = new Microsoft.UI.Xaml.Input.KeyboardAccelerator
        {
            Key = Windows.System.VirtualKey.K,
            Modifiers = Windows.System.VirtualKeyModifiers.Control,
        };
        find.Invoked += (_, e) => { _strip?.OpenPalette(); e.Handled = true; };
        Root.KeyboardAccelerators.Add(find);
        Root.KeyboardAcceleratorPlacementMode = Microsoft.UI.Xaml.Input.KeyboardAcceleratorPlacementMode.Hidden;
        string[] sections = ["home", "build", "rating", "achievements", "map", "server"];
        for (var i = 0; i < sections.Length; i++)
        {
            var key = sections[i];
            Shortcut(Windows.System.VirtualKey.Number1 + i, () => Navigate(key));
        }
        Shortcut(Windows.System.VirtualKey.Enter, () => _ = Game(start: true));
        Shortcut((Windows.System.VirtualKey)190, () => _ = Game(start: false)); // Ctrl+.
        Root.Loaded += async (_, _) => await StartAsync();
        Closed += (_, _) => Api.Dispose();
    }

    public CoreClient Api { get; }
    internal LaunchSession Launch { get; }
    /// <summary>Просьба запустить игру с клавиатуры или из поиска команд.</summary>
    public bool PlayRequested { get; set; }

    private void Shortcut(Windows.System.VirtualKey key, Action action)
    {
        var accelerator = new Microsoft.UI.Xaml.Input.KeyboardAccelerator { Key = key, Modifiers = Windows.System.VirtualKeyModifiers.Control };
        accelerator.Invoked += (_, e) => { e.Handled = true; if (_nav is not null) action(); };
        Root.KeyboardAccelerators.Add(accelerator);
    }

    private async Task Game(bool start)
    {
        if (start)
        {
            PlayRequested = true;
            if (_current == "home") Open("home");
            else Navigate("home");
            return;
        }
        try
        {
            var state = await Api.Minecraft.GetGameStateAsync(new Empty());
            if (state.State == "running")
                await Api.Minecraft.CancelLaunchAsync(new CancelLaunchRequest { OperationId = state.OperationId });
        }
        catch (Exception error) { await Ui.Alert(Root, ErrorText.Of(error)); }
    }
    public VersionInfo Version { get; private set; } = new();
    public Grid Surface => Root;

    private void Show(UIElement content)
    {
        _page?.Close();
        _page = null;
        _kept.Clear();
        _nav = null;
        Root.Children.Clear();
        Root.RowDefinitions.Clear();
        Root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Root.RowDefinitions.Add(new RowDefinition());
        _strip = new TitleStrip(Version.DemoMode) { Bare = true };
        Root.Children.Add(_strip);
        // Область перетаскивания задаём после раскладки и при каждом изменении
        // ширины, иначе она накрывает поиск и колокольчик.
        var drag = _strip.Drag;
        drag.Loaded += (_, _) => SetTitleBar(drag);
        drag.SizeChanged += (_, _) => SetTitleBar(drag);
        Grid.SetRow((FrameworkElement)content, 1);
        Root.Children.Add(content);
        Grid.SetRow(Notify.Host, 1);
        Root.Children.Add(Notify.Host);
    }

    public async Task StartAsync()
    {
        Show(Splash("Подключение к ядру…"));
        try
        {
            Version = await CoreProcess.EnsureAsync(Api);
            await RegisterSelfAsync();
            var session = await Api.Auth.GetSessionAsync(new Empty());
            if (session.Authenticated) ShowMain();
            else ShowLogin();
        }
        catch (Exception error)
        {
            ShowCoreDown(error);
        }
        if (Shots.Requested is { } folder) await Shots.RunAsync(this, folder);
    }

    /// <summary>Сказать ядру свой pid: без этого смена дизайна нас не остановит.
    /// Отказ не мешает работе (ядро постарше или клиент запущен из другого места).</summary>
    private async Task RegisterSelfAsync()
    {
        try
        {
            await Api.Launcher.RegisterLauncherAsync(new RegisterLauncherRequest
            {
                Pid = Environment.ProcessId,
                Variant = LauncherVariant.Winui,
            }, deadline: DateTime.UtcNow.AddSeconds(5));
        }
        catch (Grpc.Core.RpcException) { }
    }

    private static StackPanel Splash(string status)
    {
        var logo = Art.Logo(96);
        var name = Ui.Text("Stardust", 28, bold: true);
        var text = Ui.Text(status, dim: true);
        foreach (var item in new FrameworkElement[] { logo, name, text }) item.HorizontalAlignment = HorizontalAlignment.Center;
        var panel = Ui.Col(12, logo, name, new ProgressBar { IsIndeterminate = true, Width = 220 }, text);
        panel.HorizontalAlignment = HorizontalAlignment.Center;
        panel.VerticalAlignment = VerticalAlignment.Center;
        return panel;
    }

    public void ShowCoreDown(Exception error)
    {
        var reason = error is Grpc.Core.RpcException rpc ? rpc.StatusCode.ToString() : error.GetType().Name;
        Show(new CoreDownView(this, string.Join('\n',
            $"{DateTime.Now:HH:mm:ss} нет ответа от ядра ({reason})",
            $"адрес: {CoreProcess.Address}",
            $"программа ядра: {CoreProcess.Find() ?? "не найдена рядом с лаунчером"}")));
    }

    public void ShowLogin() => Show(new LoginView(this));

    public void ShowMain()
    {
        var nav = new NavigationView
        {
            IsSettingsVisible = false,
            IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
            OpenPaneLength = 220,
            IsPaneToggleButtonVisible = false,
            CompactModeThresholdWidth = 0,
            ExpandedModeThresholdWidth = 800,
        };
        foreach (var (key, page) in _pages)
        {
            var item = new NavigationViewItem
            {
                Content = page.Title,
                Tag = key,
                Icon = new FontIcon { Glyph = page.Glyph },
            };
            // Высота сразу как с головой и ником: если пункт вырастает позже,
            // подвал меню уже отмерен и получает ненужную прокрутку.
            if (key == "account") (_account = item).MinHeight = 48;
            // Группы меню, как в макете.
            if (key == "rating") nav.MenuItems.Add(new NavigationViewItemHeader { Content = "СООБЩЕСТВО" });
            if (key == "server") nav.MenuItems.Add(new NavigationViewItemHeader { Content = "СЕРВЕР" });
            if (key is "account" or "settings") nav.FooterMenuItems.Add(item);
            else nav.MenuItems.Add(item);
        }
        nav.SelectionChanged += (_, e) =>
        {
            if (e.SelectedItem is NavigationViewItem { Tag: string key }) Open(key);
        };
        Show(nav);
        _nav = nav;
        _history.Clear();
        _current = "";
        var commands = _pages.Select(p => (p.Value.Title, p.Value.Glyph, (Action)(() => Navigate(p.Key)))).ToList();
        commands.Add(("Играть", "\uE768", () => _ = Game(start: true)));
        commands.Add(("Остановить игру", "\uE71A", () => _ = Game(start: false)));
        commands.Add(("Гардероб", "\uE771", () => _ = Wardrobe.ShowAsync(this, Root.XamlRoot)));
        commands.Add(("Советы", "\uEA80", () => _ = Dialogs.Tips(Root.XamlRoot)));
        _strip!.Bare = false;
        _strip.Attach(Back, () => nav.IsPaneOpen = !nav.IsPaneOpen, commands);
        _ = NameAccount(nav);
        _ = OfferAchievements(nav, commands);
        nav.SelectedItem = nav.MenuItems[0];
    }

    /// <summary>Как на маке: пока сервер не отдаёт достижения, вкладки нет вовсе.</summary>
    private async Task OfferAchievements(NavigationView nav, List<(string Title, string Glyph, Action Run)> commands)
    {
        var item = nav.MenuItems.OfType<NavigationViewItem>().First(i => (string)i.Tag == "achievements");
        item.Visibility = Visibility.Collapsed;
        commands.RemoveAll(c => c.Title == item.Content as string);
        try
        {
            var reply = await Api.Achievements.GetAchievementsAsync(new GetAchievementsRequest());
            if (reply.Source == AchievementsSource.Unavailable) return;
        }
        catch (Exception)
        {
            return;
        }
        item.Visibility = Visibility.Visible;
        commands.Add((_pages["achievements"].Title, _pages["achievements"].Glyph, () => Navigate("achievements")));
    }

    /// <summary>Строка аккаунта как на маке: голова скина и ник.</summary>
    private async Task NameAccount(NavigationView nav)
    {
        var session = await Api.Auth.GetSessionAsync(new Empty());
        if (_account is null || session.Profile is null) return;
        _account.Icon = null;
        var name = Ui.Text(session.Profile.Username, 13, bold: true);
        try
        {
            var profile = await Api.Account.GetProfileAsync(new Empty());
            if (profile.Gradients.FirstOrDefault(g => g.Id == profile.ActiveGradientId) is { } chosen && profile.HasActiveGradientId)
                name.Foreground = Gradient(chosen.ColorStart, chosen.ColorEnd);
        }
        catch (Exception)
        {
            // Профиль не пришёл — ник обычным цветом.
        }
        var words = Ui.Col(0, name, Ui.Text("Аккаунт", 11, dim: true));
        _account.Content = Ui.Row(10, Art.Head(Api, session.Profile.Username, 28), words);
        _account.MinHeight = 48;
    }

    private static Microsoft.UI.Xaml.Media.LinearGradientBrush Gradient(string from, string to)
    {
        static Windows.UI.Color Parse(string hex) => Art.Hex(hex, "TextFillColorPrimaryBrush") is Microsoft.UI.Xaml.Media.SolidColorBrush b
            ? b.Color : Microsoft.UI.Colors.White;
        var brush = new Microsoft.UI.Xaml.Media.LinearGradientBrush { StartPoint = new(0, 0), EndPoint = new(1, 0) };
        brush.GradientStops.Add(new Microsoft.UI.Xaml.Media.GradientStop { Color = Parse(from), Offset = 0 });
        brush.GradientStops.Add(new Microsoft.UI.Xaml.Media.GradientStop { Color = Parse(to.Length > 0 ? to : from), Offset = 1 });
        return brush;
    }

    private void Open(string key)
    {
        if (_nav is null) return;
        if (_current.Length > 0 && _current != key) _history.Push(_current);
        _current = key;
        _page?.Close();
        if (!_kept.TryGetValue(key, out var page))
        {
            page = _pages[key].Make(this);
            if (page.Cached) _kept[key] = page;
        }
        _page = page;
        _nav.Content = _page;
    }

    private void Back()
    {
        if (!_history.TryPop(out var key)) return;
        _current = "";
        Navigate(key);
    }

    public IEnumerable<string> PageKeys => _pages.Keys;

    public void Navigate(string key)
    {
        if (_nav is null) return;
        var target = _nav.MenuItems.Concat(_nav.FooterMenuItems)
            .OfType<NavigationViewItem>().FirstOrDefault(i => (string)i.Tag == key);
        if (target is { Visibility: Visibility.Visible }) _nav.SelectedItem = target;
    }
}
