using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Шейдеры и ресурс-паки как в прежнем лаунчере: есть скачанные — список
/// с удалением, нет ни одного — сразу поиск на Modrinth.</summary>
internal sealed class PacksPanel : StackPanel
{
    private readonly CoreClient _api;
    private readonly string _kind;
    private readonly IReadOnlyList<PackFileInfo> _files;
    private readonly Func<Task> _reload;
    private readonly StackPanel _rows = new() { Spacing = 4 };
    private bool _browsing;

    public PacksPanel(CoreClient api, string kind, IReadOnlyList<PackFileInfo> files, Func<Task> reload)
    {
        (_api, _kind, _files, _reload) = (api, kind, files, reload);
        Spacing = 8;
        if (_files.Count == 0) Browse();
        else Installed("");
    }

    private string Noun => _kind == "shaderpacks" ? "шейдерпак" : "ресурспак";

    /// <summary>Фильтр по имени из поиска в шапке; на поиск по Modrinth не влияет.</summary>
    public void Filter(string query)
    {
        if (!_browsing) Installed(query);
    }

    private void Installed(string query)
    {
        Children.Clear();
        _rows.Children.Clear();
        var more = new Button { Content = $"Скачать новый {Noun}" };
        more.Click += (_, _) => Browse();
        Children.Add(more);
        foreach (var file in _files.Where(f => f.FileName.Contains(query, StringComparison.OrdinalIgnoreCase)))
            _rows.Children.Add(InstalledRow(file));
        Children.Add(_rows);
    }

    private Border InstalledRow(PackFileInfo file)
    {
        var size = file.HasSizeBytes ? Ui.Size(file.SizeBytes) : "—";
        var info = Ui.Col(2, Ui.Text(file.FileName, bold: true),
            Ui.Text(file.InManifest ? $"{size} · из сборки" : size, 12, dim: true));
        var remove = new Button { Content = "Удалить", IsEnabled = !file.InManifest };
        remove.Click += async (_, _) =>
        {
            remove.IsEnabled = false;
            var key = _api.Instance;
            try
            {
                await _api.Packs.DeletePackAsync(new DeletePackRequest
                {
                    ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader,
                    Kind = _kind, FileName = file.FileName,
                });
                await _reload();
            }
            catch (Exception error)
            {
                remove.IsEnabled = true;
                await Ui.Alert(this, ErrorText.Of(error));
            }
        };
        return Row(file.IconPng.ToByteArray(), file.FileName, info, remove);
    }

    private void Browse()
    {
        _browsing = true;
        Children.Clear();
        _rows.Children.Clear();
        var query = new AutoSuggestBox
        {
            PlaceholderText = $"Найти {Noun} на Modrinth",
            QueryIcon = new SymbolIcon(Symbol.Find),
        };
        query.QuerySubmitted += async (_, _) => await SearchAsync(query.Text);
        if (_files.Count > 0)
        {
            var back = new Button { Content = "← К скачанным" };
            back.Click += (_, _) => { _browsing = false; Installed(""); };
            Children.Add(back);
        }
        Children.Add(query);
        Children.Add(_rows);
        _ = SearchAsync("");
    }

    private int _search;

    private async Task SearchAsync(string query)
    {
        var mine = ++_search;
        Status(new ProgressRing { IsActive = true });
        try
        {
            var reply = await _api.Packs.SearchPacksAsync(new SearchPacksRequest { Kind = _kind, Query = query });
            if (mine != _search) return; // Ответ на старый запрос.
            _rows.Children.Clear();
            foreach (var hit in reply.Hits) _rows.Children.Add(HitRow(hit));
            if (reply.Hits.Count == 0) Status(Ui.Text("Ничего не нашлось.", 12, dim: true));
        }
        catch (Exception error)
        {
            if (mine == _search) Status(Ui.Text(ErrorText.Of(error), 12, dim: true));
        }
    }

    private void Status(UIElement content)
    {
        _rows.Children.Clear();
        _rows.Children.Add(content);
    }

    private Border HitRow(PackHit hit)
    {
        var about = Ui.Text(hit.Description, 12, dim: true);
        about.TextWrapping = TextWrapping.Wrap;
        var info = Ui.Col(2, Ui.Text(hit.Title, bold: true), about,
            Ui.Text($"{hit.Downloads:N0} скачиваний", 11, dim: true));
        var installed = false;
        var get = new Button { Content = "Скачать" };
        get.Click += async (_, _) =>
        {
            if (installed) return;
            get.IsEnabled = false;
            get.Content = "Качаю…";
            var key = _api.Instance;
            try
            {
                var done = await _api.Packs.InstallPackAsync(new InstallPackRequest
                {
                    ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader,
                    Kind = _kind, ProjectId = hit.ProjectId, IconUrl = hit.IconUrl,
                });
                installed = true;
                Notify.Toast(done.MatchesGame
                    ? $"Скачано: {done.FileName}. Включите в настройках игры."
                    : $"Скачано: {done.FileName}. Под вашу версию игры не нашлось, взята самая новая.");
                await _reload();
            }
            catch (Exception error)
            {
                get.IsEnabled = true;
                get.Content = "Скачать";
                await Ui.Alert(this, ErrorText.Of(error));
            }
        };
        return Row(hit.IconPng.ToByteArray(), hit.Title, info, get);
    }

    /// <summary>Значок (или буква), описание и действие справа.</summary>
    private static Border Row(byte[] icon, string title, FrameworkElement info, Button action)
    {
        var letter = Ui.Text(title.Length > 0 ? title[..1].ToUpperInvariant() : "?", 15, bold: true);
        letter.HorizontalAlignment = HorizontalAlignment.Center;
        letter.VerticalAlignment = VerticalAlignment.Center;
        var tile = new Border { Width = 40, Height = 40, CornerRadius = WinStyle.Radius(8), Child = letter };
        tile.VerticalAlignment = VerticalAlignment.Center;
        if (icon.Length > 0) _ = Picture(tile, icon);
        action.VerticalAlignment = VerticalAlignment.Center;

        var grid = new Grid { ColumnSpacing = 12 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(info, 1);
        Grid.SetColumn(action, 2);
        grid.Children.Add(tile);
        grid.Children.Add(info);
        grid.Children.Add(action);
        var card = Ui.Card(grid);
        card.Padding = new Thickness(14, 6, 10, 6);
        return card;
    }

    private static async Task Picture(Border tile, byte[] png)
    {
        try
        {
            tile.Child = new Image { Source = await Ui.Png(png) };
        }
        catch (Exception)
        {
            // Значок не разобрался — остаётся буква.
        }
    }
}
