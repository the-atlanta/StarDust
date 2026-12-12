using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Рейтинг: четыре таблицы, место, голова, значение.</summary>
internal sealed class RatingView : PageView
{
    private readonly StackPanel _list = new() { Spacing = 4 };
    private Leaderboards _boards = new();
    private int _board;

    public RatingView(MainWindow shell) : base(shell, "Рейтинг") { }

    protected override async Task LoadAsync()
    {
        _boards = await Api.Stats.GetLeaderboardsAsync(new Empty());
        var tabs = Segments(_board, i => { _board = i; Fill(); }, "Время в игре", "Смерти", "Добыто блоков", "Дистанция");
        tabs.HorizontalAlignment = HorizontalAlignment.Left;
        Add(tabs);
        if (_boards.Stale) Add(Ui.Text("Сайт не отвечает, показан сохранённый рейтинг.", 12, dim: true));
        Add(_list);
        Fill();
    }

    private void Fill()
    {
        _list.Children.Clear();
        var rows = _board switch { 1 => _boards.Deaths, 2 => _boards.BlocksMined, 3 => _boards.Distance, _ => _boards.Playtime };
        foreach (var entry in rows.Take(50))
        {
            var rank = Ui.Text($"{entry.Rank}", 16, bold: true, dim: entry.Rank > 3);
            if (entry.Rank <= 3) rank.Foreground = Ui.Res("AccentTextFillColorPrimaryBrush");
            rank.Width = 28;
            rank.VerticalAlignment = VerticalAlignment.Center;
            var name = Ui.Text(entry.Username);
            name.VerticalAlignment = VerticalAlignment.Center;
            var card = Ui.Card(Ui.Split(Ui.Row(12, rank, Art.Head(Api, entry.Username, 28), name),
                Ui.Text(Format(entry.Value), dim: true)));
            card.Padding = new Thickness(12, 8, 16, 8);
            _list.Children.Add(card);
        }
        if (_list.Children.Count == 0) _list.Children.Add(Empty("", "Пока мало данных"));
    }

    private string Format(ulong value) => _board switch
    {
        0 => $"{value / 3600} ч",
        3 => $"{value / 100000.0:N1} км",
        _ => value.ToString("N0"),
    };
}
