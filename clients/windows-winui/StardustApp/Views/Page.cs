using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;

namespace Stardust.App.Views;

/// <summary>Каркас экрана: заголовок и подзаголовок демо, действия, прокрутка, загрузка и ошибка.</summary>
internal abstract class PageView : Grid
{
    private StackPanel _body = new() { Spacing = 12 };
    private readonly StackPanel _content;
    private bool _ready;
    private readonly Border _hero = new();
    private readonly StackPanel _actions = new() { Orientation = Orientation.Horizontal, Spacing = 8 };
    private readonly Border _footer = new() { Padding = new Thickness(28, 0, 28, 16), MaxWidth = Column, Visibility = Visibility.Collapsed };
    private int _generation;
    // Загрузки строго по очереди: две разом дописывали бы в одно тело страницы,
    // и блоки (например, список игроков) появлялись дважды.
    private readonly SemaphoreSlim _loading = new(1, 1);

    /// <summary>Шире колонка не растёт: на больших мониторах она по центру.</summary>
    protected const double Column = 1000;

    /// <param name="title">Пусто — экран рисует собственную шапку (Главная).</param>
    protected PageView(MainWindow shell, string title)
    {
        Shell = shell;
        var content = _content = new StackPanel { Spacing = 14, Padding = new Thickness(28, 20, 28, 20), MaxWidth = Column };
        if (title.Length > 0)
        {
            var heading = Ui.Col(0, Ui.Text(title, 28, bold: true));
            content.Children.Add(Ui.Split(heading, _actions));
        }
        content.Children.Add(_body);
        // Подвал живёт внутри прокрутки: на коротком экране он у нижнего края,
        // на длинном идёт после содержимого и ничего не перекрывает.
        var sheet = new Grid();
        sheet.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        sheet.RowDefinitions.Add(new RowDefinition());
        sheet.Children.Add(Ui.Col(0, _hero, content));
        _footer.VerticalAlignment = VerticalAlignment.Bottom;
        SetRow(_footer, 1);
        sheet.Children.Add(_footer);
        var scroller = new ScrollViewer { Content = sheet };
        scroller.SizeChanged += (_, e) => sheet.MinHeight = e.NewSize.Height;
        Children.Add(scroller);
        Loaded += async (_, _) => await ReloadAsync();
    }

    protected MainWindow Shell { get; }
    protected CoreClient Api => Shell.Api;
    protected CancellationTokenSource Leaving { get; private set; } = new();

    protected void Action(UIElement element) => _actions.Children.Add(element);
    protected void Add(UIElement element) => _body.Children.Add(element);

    private FrameworkElement? _cover;

    /// <summary>Содержимое на всю вкладку, без прокрутки и полей (карта).</summary>
    protected void Cover(FrameworkElement element)
    {
        _cover = element;
        Children.Add(element);
    }

    /// <summary>Шапка от края до края, над колонкой с содержимым.</summary>
    protected void Hero(UIElement element) => _hero.Child = element;

    /// <summary>Блок, прижатый к самому низу экрана.</summary>
    protected void Pin(UIElement element)
    {
        _footer.Child = element;
        _footer.Visibility = Visibility.Visible;
    }

    public async Task ReloadAsync()
    {
        var generation = ++_generation;
        Leaving.Cancel();
        Leaving = new CancellationTokenSource();
        await _loading.WaitAsync();
        try
        {
            // Пока ждали, попросили ещё раз — соберёт уже тот вызов.
            if (generation == _generation) await RebuildAsync(generation);
        }
        finally
        {
            _loading.Release();
        }
    }

    private async Task RebuildAsync(int generation)
    {
        // Уже открытую страницу не гасим: новая версия собирается в стороне
        // и подменяет старую целиком. Крутилка — только в самый первый раз.
        var shown = _content.Children.OfType<StackPanel>().Last();
        var body = _body = new StackPanel { Spacing = 12 };
        if (_cover is not null) Children.Remove(_cover);
        _cover = null;
        _footer.Child = null;
        _footer.Visibility = Visibility.Collapsed;
        var ring = new ProgressRing { IsActive = true, HorizontalAlignment = HorizontalAlignment.Center };
        if (!_ready) Swap(shown, body);
        if (!_ready) body.Children.Add(ring);
        try
        {
            await LoadAsync();
            _ready = generation == _generation;
        }
        catch (Grpc.Core.RpcException error) when (generation == _generation && error.StatusCode == Grpc.Core.StatusCode.Unavailable)
        {
            Shell.ShowCoreDown(error);
        }
        catch (Exception error) when (generation == _generation)
        {
            Add(Ui.Info(InfoBarSeverity.Error, "Не удалось загрузить", ErrorText.Of(error)));
            Add(Ui.Button("Повторить", ReloadAsync));
        }
        finally
        {
            body.Children.Remove(ring);
            if (generation == _generation) Swap(shown, body);
        }
    }

    private void Swap(StackPanel shown, StackPanel body)
    {
        var at = _content.Children.IndexOf(shown);
        if (at >= 0) _content.Children[at] = body;
    }

    /// <summary>Живые страницы (логи, карта) не держим в памяти.</summary>
    public virtual bool Cached => true;

    protected abstract Task LoadAsync();

    public void Close() => Leaving.Cancel();

    /// <summary>Пустое состояние по центру, как ContentUnavailableView на маке.</summary>
    protected static StackPanel Empty(string glyph, string title, string detail = "")
    {
        var panel = Ui.Col(8, Art.Icon(glyph, 40), Ui.Text(title, 18, bold: true));
        if (detail.Length > 0) panel.Children.Add(Ui.Text(detail, dim: true));
        panel.Margin = new Thickness(0, 60, 0, 0);
        foreach (var child in panel.Children.OfType<FrameworkElement>()) child.HorizontalAlignment = HorizontalAlignment.Center;
        return panel;
    }

    /// <summary>Сегментированный переключатель разделов.</summary>
    protected static SelectorBar Segments(int selected, Action<int> changed, params string[] titles)
    {
        var bar = new SelectorBar { HorizontalAlignment = HorizontalAlignment.Center };
        foreach (var title in titles) bar.Items.Add(new SelectorBarItem { Text = title });
        bar.SelectedItem = bar.Items[selected];
        bar.SelectionChanged += (s, _) => changed(s.Items.IndexOf(s.SelectedItem));
        return bar;
    }
}
