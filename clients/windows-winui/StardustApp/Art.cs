using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Stardust.Client;
using Stardust.Core.V1;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Stardust.App;

/// <summary>Картинки: логотип, головы скинов, значки.</summary>
internal static class Art
{
    public static Image Logo(double size) => new()
    {
        Width = size,
        Height = size,
        Source = new SvgImageSource(new Uri(Path.Combine(AppContext.BaseDirectory, "Assets", "stardust-logo.svg"))),
    };

    public static FontIcon Icon(string glyph, double size = 16) => new() { Glyph = glyph, FontSize = size };

    /// <summary>Голова игрока; пока не пришла (или нет) — скруглённая заглушка.</summary>
    public static Border Head(CoreClient api, string username, double size)
    {
        var frame = new Border
        {
            Width = size,
            Height = size,
            CornerRadius = WinStyle.Radius(4),
            Background = Ui.Res("SubtleFillColorSecondaryBrush"),
        };
        _ = Fill(frame, api, username, (uint)size * 2);
        return frame;
    }

    private static async Task Fill(Border frame, CoreClient api, string username, uint pixels)
    {
        try
        {
            var skin = await api.Assets.GetPlayerSkinAsync(new GetPlayerSkinRequest { Username = username, HeadOnly = true });
            if (skin.SkinPng.Length == 0) return;
            frame.Child = new Image { Source = await Pixelated(skin.SkinPng.ToByteArray(), pixels) };
        }
        catch (Exception)
        {
            // Головы нет — остаётся заглушка.
        }
    }

    /// <summary>Увеличение без размытия: у WinUI Image нет nearest-neighbor.</summary>
    private static async Task<WriteableBitmap> Pixelated(byte[] png, uint size)
    {
        using var stream = new InMemoryRandomAccessStream();
        await stream.WriteAsync(png.AsBuffer());
        stream.Seek(0);
        var decoder = await BitmapDecoder.CreateAsync(stream);
        var transform = new BitmapTransform { ScaledWidth = size, ScaledHeight = size, InterpolationMode = BitmapInterpolationMode.NearestNeighbor };
        var data = await decoder.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            transform, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
        var bitmap = new WriteableBitmap((int)size, (int)size);
        data.DetachPixelData().CopyTo(bitmap.PixelBuffer);
        return bitmap;
    }

    public static Brush Hex(string value, string fallbackKey)
    {
        if (value.Length != 7 || value[0] != '#' || !uint.TryParse(value[1..], System.Globalization.NumberStyles.HexNumber, null, out var rgb))
            return Ui.Res(fallbackKey);
        return new SolidColorBrush(ColorHelper.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb));
    }

    public static Border Chip(string text) => new()
    {
        Child = Ui.Text(text, 12),
        Padding = new Thickness(8, 2, 8, 3),
        CornerRadius = WinStyle.Radius(10),
        Background = Ui.Res("SubtleFillColorSecondaryBrush"),
        VerticalAlignment = VerticalAlignment.Center,
    };
}
