using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Stardust.Client;

namespace Stardust.App;

/// <summary>Короткие построители контролов в стиле Fluent.</summary>
internal static class Ui
{
    public static Brush Res(string key) => (Brush)Application.Current.Resources[key];

    // Цвета только через ThemeResource: кисть, взятая из ресурсов приложения,
    // не меняется вместе с темой и не знает про тёмный баннер в светлой теме.
    private static Style Themed(string target, string setters) => (Style)XamlReader.Load(
        $"<Style xmlns='http://schemas.microsoft.com/winfx/2006/xaml/presentation' TargetType='{target}'>{setters}</Style>");

    private static string Theme(string property, string key) => $"<Setter Property='{property}' Value='{{ThemeResource {key}}}'/>";

    private static Style? _dim, _card, _floating;

    public static TextBlock Text(string text, double size = 14, bool bold = false, bool dim = false)
    {
        var block = new TextBlock { Text = text, FontSize = size, TextWrapping = TextWrapping.Wrap };
        if (bold) block.FontWeight = FontWeights.SemiBold;
        if (dim) block.Style = _dim ??= Themed("TextBlock", Theme("Foreground", "TextFillColorSecondaryBrush"));
        return block;
    }

    public static StackPanel Col(double spacing, params UIElement[] items) => Stack(Orientation.Vertical, spacing, items);

    public static StackPanel Row(double spacing, params UIElement[] items) => Stack(Orientation.Horizontal, spacing, items);

    private static StackPanel Stack(Orientation orientation, double spacing, UIElement[] items)
    {
        var panel = new StackPanel { Orientation = orientation, Spacing = spacing };
        foreach (var item in items) panel.Children.Add(item);
        return panel;
    }

    /// <summary>Строка: растянутое содержимое слева, действия справа.</summary>
    public static Grid Split(FrameworkElement left, FrameworkElement right)
    {
        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        left.VerticalAlignment = right.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(right, 1);
        grid.Children.Add(left);
        grid.Children.Add(right);
        return grid;
    }

    /// <summary>Непрозрачная плашка под кнопки поверх карты: на светлой местности
    /// стандартная полупрозрачная кнопка не видна.</summary>
    public static Border Floating(FrameworkElement child)
    {
        var plate = new Border
        {
            Child = child,
            Padding = new Thickness(4),
            CornerRadius = WinStyle.Radius(10),
            Style = _floating ??= Themed("Border", Theme("Background", "SolidBackgroundFillColorBaseBrush")),
            HorizontalAlignment = HorizontalAlignment.Left,
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(12),
        };
        return plate;
    }

    public static Border Card(UIElement child) => new()
    {
        Child = child,
        Padding = new Thickness(16, 14, 16, 14),
        CornerRadius = WinStyle.Radius(8),
        BorderThickness = new Thickness(WinStyle.Ten ? 0 : 1),
        Style = _card ??= Themed("Border",
            Theme("BorderBrush", "CardStrokeColorDefaultBrush") + Theme("Background", "CardBackgroundFillColorDefaultBrush")),
    };

    /// <summary>Карточка настройки: значок, название с подписью, контрол справа.</summary>
    public static Border Setting(string glyph, string title, FrameworkElement detail, FrameworkElement control)
    {
        var icon = new FontIcon { Glyph = glyph, FontSize = 20 };
        icon.VerticalAlignment = VerticalAlignment.Center;
        var card = Card(Split(Row(18, icon, Col(2, Text(title), detail)), control));
        card.MinHeight = 64;
        return card;
    }

    public static Button Button(string label, Func<Task> action, bool accent = false)
    {
        var button = new Button { Content = label };
        if (accent) button.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await action(); }
            catch (Exception error) { await Alert(button, ErrorText.Of(error)); }
            finally { button.IsEnabled = true; }
        };
        return button;
    }

    public static async Task Alert(FrameworkElement owner, string message)
    {
        if (owner.XamlRoot is null) return;
        var dialog = new ContentDialog { XamlRoot = owner.XamlRoot, Content = message, CloseButtonText = "Понятно" };
        await dialog.ShowAsync();
    }

    public static InfoBar Info(InfoBarSeverity severity, string title, string message = "") =>
        new() { IsOpen = true, IsClosable = false, Severity = severity, Title = title, Message = message };

    public static async Task<BitmapImage> Png(byte[] bytes)
    {
        var image = new BitmapImage();
        using var stream = new MemoryStream(bytes);
        await image.SetSourceAsync(stream.AsRandomAccessStream());
        return image;
    }

    public static string Size(ulong bytes) => bytes >= 1UL << 30
        ? $"{bytes / (double)(1UL << 30):0.0} ГБ"
        : $"{bytes / (double)(1UL << 20):0.0} МБ";
}
