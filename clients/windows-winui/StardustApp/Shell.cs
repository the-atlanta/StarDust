using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Stardust.App;

/// <summary>Заголовок окна по макету: назад, панель, логотип, поиск команд.</summary>
internal sealed class TitleStrip : Grid
{
    private readonly Button _back = Icon("", "Назад");
    private readonly Button _pane = Icon("", "Свернуть панель");
    private readonly Button _search = new()
    {
        Width = 340,
        HorizontalAlignment = HorizontalAlignment.Center,
        HorizontalContentAlignment = HorizontalAlignment.Left,
        VerticalAlignment = VerticalAlignment.Center,
    };

    private Func<Task>? _open;

    private readonly Button _bell = Icon("\uEA8F", "Уведомления");
    private readonly InfoBadge _badge = new() { Visibility = Visibility.Collapsed, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top };

    /// <summary>Пустая часть заголовка, за которую тащат окно.</summary>
    public FrameworkElement Drag { get; }

    public TitleStrip(bool demo)
    {
        Height = 48;
        Padding = new Thickness(6, 0, 140, 0); // справа системные кнопки
        for (var i = 0; i < 3; i++)
            ColumnDefinitions.Add(new ColumnDefinition
            {
                Width = i == 1 ? new GridLength(1, GridUnitType.Star) : GridLength.Auto,
            });

        var title = Ui.Row(8, Art.Logo(16), Ui.Text("Stardust", 12));
        if (demo) title.Children.Add(Ui.Text("Демо-режим", 12, dim: true));
        foreach (var child in title.Children.OfType<FrameworkElement>()) child.VerticalAlignment = VerticalAlignment.Center;
        var drag = new Grid { Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent) };
        title.Margin = new Thickness(6, 0, 16, 0);
        title.HorizontalAlignment = HorizontalAlignment.Left;
        drag.Children.Add(title);
        Drag = drag;
        // Узкое окно: убираем подпись и сжимаем поиск, чтобы ничего не обрезалось.
        SizeChanged += (_, e) =>
        {
            var narrow = e.NewSize.Width < 820;
            title.Visibility = narrow ? Visibility.Collapsed : Visibility.Visible;
            _search.Width = narrow ? Math.Max(160, e.NewSize.Width - 290) : 340;
        };

        _bell.Click += (_, _) => new Flyout { Content = Notify.Panel() }.ShowAt(_bell);
        Notify.Changed += () =>
        {
            _badge.Value = Notify.Unread;
            _badge.Visibility = Notify.Unread > 0 ? Visibility.Visible : Visibility.Collapsed;
        };
        var bell = new Grid { VerticalAlignment = VerticalAlignment.Center };
        bell.Children.Add(_bell);
        bell.Children.Add(_badge);

        _search.Content = Ui.Row(10, Art.Icon("\uE721", 14), Ui.Text("Поиск и команды · Ctrl+K", 12, dim: true));
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(_search, "Поиск и команды");
        _search.Click += (_, _) => OpenPalette();

        var left = Ui.Row(4, _back, _pane);
        Add(left, 0);
        Add(drag, 1);
        Add(_search, 2);
        ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Add(bell, 3);
    }

    public void Attach(Action back, Action pane, IReadOnlyList<(string Title, string Glyph, Action Run)> commands)
    {
        _back.Click += (_, _) => back();
        _pane.Click += (_, _) => pane();
        _open = () => CommandPalette.ShowAsync(XamlRoot, ActualTheme, commands);
    }

    public void OpenPalette()
    {
        if (_search.Visibility == Visibility.Visible) _ = _open?.Invoke();
    }

    public bool Bare
    {
        set => _back.Visibility = _pane.Visibility = _search.Visibility = _bell.Visibility = value ? Visibility.Collapsed : Visibility.Visible;
    }

    private void Add(FrameworkElement child, int column)
    {
        SetColumn(child, column);
        Children.Add(child);
    }

    private static Button Icon(string glyph, string name)
    {
        var button = new Button
        {
            Content = Art.Icon(glyph, 14),
            Width = 36,
            Height = 32,
            Padding = new Thickness(0),
            Background = new Microsoft.UI.Xaml.Media.SolidColorBrush(Microsoft.UI.Colors.Transparent),
            BorderThickness = new Thickness(0),
            VerticalAlignment = VerticalAlignment.Center,
        };
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        return button;
    }
}
