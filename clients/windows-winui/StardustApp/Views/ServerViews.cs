using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Статус сервера, измеренный ядром; отсутствующее поле — прочерк.</summary>
internal sealed class ServerView : PageView
{
    public ServerView(MainWindow shell) : base(shell, "Сервер")
    {
        Action(Ui.Button("Открыть карту", () => { shell.Navigate("map"); return Task.CompletedTask; }));
        Action(Ui.Button("Обновить", ReloadAsync));
    }

    protected override async Task LoadAsync()
    {
        var s = (await Api.Diagnostics.GetDiagnosticsSnapshotAsync(new Empty())).ServerStatus;
        if (s is null || s.UnavailableReason.Length > 0)
        {
            Add(Ui.Info(InfoBarSeverity.Informational, "Статус недоступен", s?.UnavailableReason ?? ""));
            return;
        }
        var online = s.HasPlayersOnline ? s.PlayersOnline.ToString() : "—";
        var max = s.HasPlayersMax ? $" / {s.PlayersMax}" : "";
        var metrics = new Grid { ColumnSpacing = 12 };
        (string Label, string Value)[] stats =
        [
            ("Игроки", online + max),
            ("Пинг", s.HasPingMs ? $"{s.PingMs} мс" : "—"),
            ("TPS", s.HasTps ? $"{s.Tps:0.0}" : "—"),
            ("MSPT", s.HasMspt ? $"{s.Mspt:0.0} мс" : "—"),
        ];
        for (var i = 0; i < stats.Length; i++)
        {
            metrics.ColumnDefinitions.Add(new ColumnDefinition());
            var cell = Ui.Col(2, Ui.Text(stats[i].Label, 12, dim: true), Ui.Text(stats[i].Value, 24, bold: true));
            Grid.SetColumn(cell, i);
            metrics.Children.Add(cell);
        }
        Add(Ui.Card(metrics));
        Add(Ui.Text("Сейчас играют", 16, bold: true));
        if (s.PlayerNames.Count == 0) Add(Ui.Text("Никого.", dim: true));
        foreach (var name in s.PlayerNames)
        {
            var text = Ui.Text(name);
            text.VerticalAlignment = VerticalAlignment.Center;
            var row = Ui.Row(12, Art.Head(Api, name, 24), text);
            row.Padding = new Thickness(12, 4, 12, 4);
            Add(row);
        }
    }
}

internal sealed class NewsView : PageView
{
    public NewsView(MainWindow shell) : base(shell, "Новости") { }

    protected override async Task LoadAsync()
    {
        var news = await Api.News.ListNewsAsync(new Empty());
        if (news.Posts.Count == 0) Add(Ui.Text("Новостей пока нет.", dim: true));
        foreach (var post in news.Posts)
        {
            var date = DateTimeOffset.TryParse(post.CreatedAt, out var parsed) ? parsed.ToString("d MMMM") : "";
            var meta = $"{post.Author} · {date}{(post.Pinned ? " · закреплено" : "")}";
            var body = Ui.Text(post.Markdown);
            body.IsTextSelectionEnabled = true;
            Add(Ui.Card(Ui.Col(6, Ui.Text(post.Title, 18, bold: true), Ui.Text(meta, 12, dim: true), body)));
        }
    }
}

/// <summary>Карта: WebView2 поверх локального прокси ядра.</summary>
internal sealed class MapView : PageView
{
    public override bool Cached => false;

    public MapView(MainWindow shell) : base(shell, "Карта") { }

    protected override async Task LoadAsync()
    {
        var map = await Api.Map.GetMapEndpointAsync(new GetMapEndpointRequest());
        if (!map.Enabled)
        {
            Add(Ui.Info(InfoBarSeverity.Informational, "Карта недоступна", map.UnavailableReason == "map.demo_mode"
                ? "В демо-режиме карта не открывается." : Stardust.Client.ErrorText.OfCode(map.UnavailableReason)));
            return;
        }
        var address = new Uri(map.ProxyUrl);
        var web = new WebView2();
        Button Tool(string glyph, string tip, Action action)
        {
            var button = new Button { Content = Art.Icon(glyph), CornerRadius = WinStyle.Radius(8) };
            button.Click += (_, _) => action();
            ToolTipService.SetToolTip(button, tip);
            return button;
        }
        var tools = Ui.Row(8,
            Tool("\uE72C", "Перезагрузить карту", () => web.Source = address),
            Tool("\uE8A7", "Открыть в браузере", () => _ = Windows.System.Launcher.LaunchUriAsync(address)));
        tools.HorizontalAlignment = HorizontalAlignment.Left;
        tools.VerticalAlignment = VerticalAlignment.Bottom;
        tools.Margin = new Thickness(12);
        var whole = new Grid();
        whole.Children.Add(web);
        whole.Children.Add(tools);
        Cover(whole);
        await web.EnsureCoreWebView2Async();
        web.Source = address;
    }
}
