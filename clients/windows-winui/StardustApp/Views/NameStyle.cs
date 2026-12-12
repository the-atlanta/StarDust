using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Stardust.Client;
using Stardust.Core.V1;
using Windows.Foundation;

namespace Stardust.App.Views;

/// <summary>Значок и градиент ника с предпросмотром, как в чате игры.</summary>
internal static class NameStyle
{
    public static Border Card(CoreClient api, AccountProfile profile)
    {
        int? badge = profile.HasActiveBadgeId ? profile.ActiveBadgeId : null;
        int? gradient = profile.HasActiveGradientId ? profile.ActiveGradientId : null;
        var savedBadge = badge;
        var savedGradient = gradient;

        var name = Chat(22);
        var line = Chat(14);
        var save = new Button
        {
            Content = "Сохранить стиль",
            Style = (Style)Application.Current.Resources["AccentButtonStyle"],
            Visibility = Visibility.Collapsed,
        };

        void Fill(TextBlock target, string before, string after)
        {
            target.Inlines.Clear();
            target.Inlines.Add(Run(before, White()));
            if (profile.Badges.FirstOrDefault(b => b.Id == badge) is { } chosen)
                target.Inlines.Add(Run(chosen.Emoji + " ", Art.Hex(chosen.Color, "TextFillColorPrimaryBrush")));
            var color = profile.Gradients.FirstOrDefault(g => g.Id == gradient);
            target.Inlines.Add(Run(profile.Username, color is null ? White() : Gradient(color)));
            target.Inlines.Add(Run(after, White()));
        }

        void Refresh()
        {
            Fill(name, "", "");
            Fill(line, "<", "> Кто идёт на ферму?");
            save.Visibility = badge != savedBadge || gradient != savedGradient ? Visibility.Visible : Visibility.Collapsed;
        }

        var column = Ui.Col(10, Box(name), Box(line));
        if (profile.Badges.Count > 0)
        {
            var row = Ui.Row(8, Label("Значок"), Pick("Нет", () => { badge = null; Refresh(); }));
            foreach (var item in profile.Badges)
            {
                var button = Pick(item.Emoji, () => { badge = item.Id; Refresh(); });
                ToolTipService.SetToolTip(button, item.Label);
                row.Children.Add(button);
            }
            column.Children.Add(row);
        }
        if (profile.Gradients.Count > 0)
        {
            var row = Ui.Row(8, Label("Цвет ника"), Pick("Нет", () => { gradient = null; Refresh(); }));
            foreach (var item in profile.Gradients)
            {
                var button = Pick("", () => { gradient = item.Id; Refresh(); });
                button.Background = Gradient(item);
                ToolTipService.SetToolTip(button, item.Label);
                row.Children.Add(button);
            }
            column.Children.Add(row);
        }
        save.Click += async (_, _) =>
        {
            var request = new SetNameStyleRequest();
            if (badge is { } b) request.BadgeId = b;
            if (gradient is { } g) request.GradientId = g;
            try
            {
                await api.Account.SetNameStyleAsync(request);
                (savedBadge, savedGradient) = (badge, gradient);
                Notify.Toast("Стиль имени сохранён");
                Refresh();
            }
            catch (Exception error)
            {
                await Ui.Alert(save, ErrorText.Of(error));
            }
        };
        column.Children.Add(save);
        Refresh();
        return Ui.Card(column);
    }

    /// <summary>Подписи одной ширины и по центру кнопок.</summary>
    private static TextBlock Label(string text)
    {
        var block = Ui.Text(text);
        block.Width = 80;
        block.VerticalAlignment = VerticalAlignment.Center;
        return block;
    }

    private static TextBlock Chat(double size) => new() { FontFamily = new FontFamily("Cascadia Mono"), FontSize = size, TextWrapping = TextWrapping.Wrap };

    private static Border Box(TextBlock text) => new()
    {
        Child = text,
        Padding = new Thickness(10),
        CornerRadius = new CornerRadius(8),
        Background = new SolidColorBrush(Windows.UI.Color.FromArgb(192, 0, 0, 0)),
    };

    private static Brush White() => new SolidColorBrush(Microsoft.UI.Colors.White);

    private static Microsoft.UI.Xaml.Documents.Run Run(string text, Brush brush) => new() { Text = text, Foreground = brush };

    private static Button Pick(string label, Action choose)
    {
        var button = new Button { Content = label, Width = 52, Height = 32, Padding = new Thickness(0) };
        button.Click += (_, _) => choose();
        return button;
    }

    private static Brush Gradient(NameGradient item)
    {
        var brush = new LinearGradientBrush { StartPoint = new Point(0, 0), EndPoint = new Point(1, 0) };
        brush.GradientStops.Add(new GradientStop { Color = ((SolidColorBrush)Art.Hex(item.ColorStart, "TextFillColorPrimaryBrush")).Color, Offset = 0 });
        brush.GradientStops.Add(new GradientStop { Color = ((SolidColorBrush)Art.Hex(item.ColorEnd, "TextFillColorPrimaryBrush")).Color, Offset = 1 });
        return brush;
    }
}
