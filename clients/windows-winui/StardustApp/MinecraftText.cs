using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App;

/// <summary>Текст шрифтом самой игры: картинку рисует ядро, как на маке.
/// Пока её нет (или у ядра нет шрифта) — обычный моноширинный.</summary>
internal sealed class MinecraftText : Grid
{
    private readonly CoreClient _api;
    private readonly int _size;
    private int _generation;

    /// <param name="size">Единиц экрана на пиксель шрифта (2–4).</param>
    public MinecraftText(CoreClient api, int size = 2)
    {
        _api = api;
        _size = size;
        HorizontalAlignment = HorizontalAlignment.Left;
        MinHeight = size * 9;
    }

    public async void Show(IReadOnlyList<(string Text, string Color, string EndColor)> runs)
    {
        var generation = ++_generation;
        var request = new RenderTextRequest { Scale = (uint)Math.Clamp(_size, 2, 8) };
        request.Runs.AddRange(runs.Where(r => r.Text.Length > 0)
            .Select(r => new TextRun { Text = r.Text, Color = r.Color, EndColor = r.EndColor }));
        if (Children.Count == 0) Children.Add(Plain(runs));
        try
        {
            var reply = await _api.Account.RenderTextAsync(request);
            var bitmap = await Ui.Png(reply.Png.ToByteArray());
            if (generation != _generation) return;
            Children.Clear();
            Children.Add(new Image
            {
                Source = bitmap,
                Width = bitmap.PixelWidth * _size / (double)request.Scale,
                Height = bitmap.PixelHeight * _size / (double)request.Scale,
                Stretch = Stretch.Fill,
            });
        }
        catch (Exception)
        {
            if (generation != _generation) return;
            Children.Clear();
            Children.Add(Plain(runs));
        }
    }

    private TextBlock Plain(IReadOnlyList<(string Text, string Color, string EndColor)> runs)
    {
        var block = new TextBlock
        {
            Text = string.Concat(runs.Select(r => r.Text)),
            FontFamily = new FontFamily("Cascadia Mono"),
            FontSize = _size * 7,
            Foreground = new SolidColorBrush(Microsoft.UI.Colors.White),
        };
        return block;
    }
}
