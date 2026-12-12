using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Stardust.App;

/// <summary>Палитра команд как на маке: попап с полем поиска и списком со значками.</summary>
internal static class CommandPalette
{
    private static bool _open;

    public static async Task ShowAsync(XamlRoot root, ElementTheme theme,
        IReadOnlyList<(string Title, string Glyph, Action Run)> commands)
    {
        if (_open) return;

        var query = new TextBox { PlaceholderText = "Команда или раздел…" };
        var list = new ListView { Height = 320, SelectionMode = ListViewSelectionMode.Single, IsItemClickEnabled = true };
        var nothing = Ui.Text("Ничего не нашлось", 13, dim: true);
        nothing.HorizontalAlignment = HorizontalAlignment.Center;
        var body = new StackPanel { Spacing = 8, Width = 400 };
        body.Children.Add(query);
        body.Children.Add(nothing);
        body.Children.Add(list);
        body.Children.Add(Ui.Text("↑↓ выбрать · Enter открыть · Esc закрыть", 11, dim: true));
        var dialog = new ContentDialog { XamlRoot = root, RequestedTheme = theme, Content = body };

        Action? chosen = null;
        void Pick(object? item)
        {
            if (item is not FrameworkElement { Tag: Action run }) return;
            chosen = run;
            dialog.Hide();
        }
        void Fill()
        {
            list.Items.Clear();
            var text = query.Text.Trim();
            foreach (var (title, glyph, run) in commands)
            {
                if (!title.Contains(text, StringComparison.CurrentCultureIgnoreCase)) continue;
                var row = Ui.Row(12, Art.Icon(glyph), Ui.Text(title));
                row.Tag = run;
                list.Items.Add(row);
            }
            nothing.Visibility = list.Items.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            if (list.Items.Count > 0) list.SelectedIndex = 0;
        }

        query.TextChanged += (_, _) => Fill();
        list.ItemClick += (_, e) => Pick(e.ClickedItem);
        query.PreviewKeyDown += (_, e) =>
        {
            var step = e.Key == VirtualKey.Down ? 1 : e.Key == VirtualKey.Up ? -1 : 0;
            if (step != 0 && list.Items.Count > 0)
            {
                list.SelectedIndex = Math.Clamp(list.SelectedIndex + step, 0, list.Items.Count - 1);
                list.ScrollIntoView(list.SelectedItem);
                e.Handled = true;
            }
            else if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                Pick(list.SelectedItem);
            }
        };
        dialog.Opened += (_, _) => query.Focus(FocusState.Programmatic);
        Fill();

        _open = true;
        try
        {
            await dialog.ShowAsync();
        }
        catch (Exception)
        {
            return; // Уже открыто другое окно: WinUI разрешает только одно.
        }
        finally
        {
            _open = false;
        }
        // Команда — после закрытия: она сама может открыть окно.
        chosen?.Invoke();
    }
}
