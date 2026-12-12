using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Сборка как на маке: шапка, вкладки, поиск, список необязательного.</summary>
internal sealed class BuildView : PageView
{
    private readonly AutoSuggestBox _search = new() { PlaceholderText = "Поиск", Width = 220 };
    private readonly TextBlock _sync = Ui.Text("", 12, dim: true);
    private readonly StackPanel _list = new() { Spacing = 4 };
    private IReadOnlyList<ModChoiceInfo> _mods = [];
    private IReadOnlyList<PackFileInfo> _packs = [];
    private int _tab;
    private readonly Dictionary<string, PacksPanel> _panels = [];

    public BuildView(MainWindow shell) : base(shell, "Сборка")
    {
        Action(_search);
        Action(Ui.Button("Синхронизировать", SyncAsync));
        _search.TextChanged += (_, _) => Fill();
    }

    private async Task SyncAsync()
    {
        var key = Api.Instance;
        var started = await Api.Modpack.SyncNowAsync(new SyncNowRequest
        {
            ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader, Channel = key.Channel,
        });
        var last = await CoreClient.WatchAsync(
            Api.Modpack.SubscribeOperation(new SubscribeOperationRequest { OperationId = started.OperationId }),
            s => _sync.Text = $"Синхронизация · {s.Progress:P0}");
        if (last?.State == "failed") _sync.Text = ErrorText.Of(last.Error);
        else
        {
            _sync.Text = "";
            Notify.Toast("Сборка синхронизирована");
            await ReloadAsync();
        }
    }

    protected override async Task LoadAsync()
    {
        var manifest = await Api.ManifestAsync();
        _mods = await Api.OptionalModsAsync();
        _packs = (await Api.Modpack.ListPackFilesAsync(Api.Instance.ToInstanceRequest())).Files;

        _panels.Clear();
        // Эти два блока переживают перезагрузку: вынуть из прежнего тела страницы,
        // иначе WinUI не даст добавить их во второе.
        (_sync.Parent as Panel)?.Children.Remove(_sync);
        (_list.Parent as Panel)?.Children.Remove(_list);
        Add(Ui.Text($"Stardust {manifest.BuildKey} · Minecraft {manifest.McVersion} · {manifest.Loader}", dim: true));
        var tabs = Segments(_tab, i => { _tab = i; Fill(); }, "Моды", "Шейдеры", "Ресурс-паки");
        tabs.HorizontalAlignment = HorizontalAlignment.Left;
        Add(Ui.Split(tabs, Ui.Text($"Необязательных включено: {_mods.Count(m => m.Enabled)} из {_mods.Count}", 12, dim: true)));
        Add(_sync);
        Add(_list);
        Fill();
    }

    private void Fill()
    {
        _list.Children.Clear();
        var query = _search.Text.Trim();
        bool Match(string name) => query.Length == 0 || name.Contains(query, StringComparison.OrdinalIgnoreCase);
        if (_tab == 0)
        {
            foreach (var mod in _mods.Where(m => Match(Name(m)))) _list.Children.Add(ModRow(mod));
        }
        else
        {
            var kind = _tab == 1 ? "shaderpacks" : "resourcepacks";
            if (!_panels.TryGetValue(kind, out var panel))
                _panels[kind] = panel = new PacksPanel(Api, kind, _packs.Where(f => f.Kind == kind).ToList(), ReloadAsync);
            panel.Filter(query);
            _list.Children.Add(panel);
        }
        if (_list.Children.Count == 0) _list.Children.Add(Empty("", "Здесь нечего выбирать"));
    }

    private static string Name(ModChoiceInfo mod) => CoreClient.ModName(mod);

    private Border ModRow(ModChoiceInfo mod)
    {
        var detail = string.Join(" · ", new[]
        {
            mod.Version,
            mod.Description,
            mod.HasSizeBytes ? Ui.Size(mod.SizeBytes) : "",
        }.Where(part => part.Length > 0));
        var info = Ui.Col(2, Ui.Text(Name(mod), bold: true), Ui.Text(detail, 12, dim: true));
        var toggle = new ToggleSwitch { IsOn = mod.Enabled, OnContent = "", OffContent = "", MinWidth = 0 };
        var applied = mod.Enabled;
        toggle.Toggled += async (_, _) =>
        {
            if (toggle.IsOn == applied) return;
            var key = Api.Instance;
            try
            {
                await Api.Modpack.SetModEnabledAsync(new SetModEnabledRequest
                {
                    ServerId = key.ServerId, BuildKey = key.BuildKey, Loader = key.Loader,
                    ModId = mod.ModId, Enabled = toggle.IsOn,
                });
                applied = mod.Enabled = toggle.IsOn;
            }
            catch (Exception error)
            {
                toggle.IsOn = applied;
                await Ui.Alert(toggle, ErrorText.Of(error));
            }
        };
        // Значок слева, как в карточке сборки на главной.
        var icon = HomeView.ModIcon(mod, Name(mod));
        icon.VerticalAlignment = VerticalAlignment.Center;
        var row = new Grid { ColumnSpacing = 12 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(info, 1);
        row.Children.Add(icon);
        row.Children.Add(info);
        var card = Ui.Card(Ui.Split(row, toggle));
        card.Padding = new Thickness(14, 6, 6, 6);
        return card;
    }
}
