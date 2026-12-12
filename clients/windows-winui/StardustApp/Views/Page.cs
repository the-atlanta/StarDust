using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;

namespace Stardust.App.Views;

/// <summary>Каркас экрана: заголовок и подзаголовок демо, действия, прокрутка, загрузка и ошибка.</summary>
internal abstract class PageView : Grid
{
    private readonly StackPanel _body = new() { Spacing = 12 };
    private readonly StackPanel _actions = new() { Orientation = Orientation.Horizontal, Spacing = 8 };
    private readonly Border _footer = new() { Padding = new Thickness(28, 0, 28, 20), MaxWidth = Column, Visibility = Visibility.Collapsed };
    private int _generation;

    /// <summary>Шире колонка не растёт: на больших мониторах она по центру.</summary>
    protected const double Column = 1000;

    /// <param name="title">Пусто — экран рисует собственную шапку (Главная).</param>
    protected PageView(MainWindow shell, string title)
    {
        Shell = shell;
        var content = new StackPanel { Spacing = 14, Padding = new Thickness(28, 20, 28, 20), MaxWidth = Column };
        if (title.Length > 0)
        {
            var heading = Ui.Col(0, Ui.Text(title, 28, bold: true));
            content.Children.Add(Ui.Split(heading, _actions));
        }
        content.Children.Add(_body);
        RowDefinitions.Add(new RowDefinition());
        RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Children.Add(new ScrollViewer { Content = content });
        SetRow(_footer, 1);
        Children.Add(_footer);
        Loaded += async (_, _) => await ReloadAsync();
    }

    protected MainWindow Shell { get; }
    protected CoreClient Api => Shell.Api;
    protected CancellationTokenSource Leaving { get; private set; } = new();

    protected void Action(UIElement element) => _actions.Children.Add(element);
    protected void Add(UIElement element) => _body.Children.Add(element);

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
        _body.Children.Clear();
        _footer.Child = null;
        _footer.Visibility = Visibility.Collapsed;
        var ring = new ProgressRing { IsActive = true, HorizontalAlignment = HorizontalAlignment.Center };
        _body.Children.Add(ring);
        try
        {
            await LoadAsync();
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
            _body.Children.Remove(ring);
        }
    }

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
