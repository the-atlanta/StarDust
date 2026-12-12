using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace Stardust.App;

/// <summary>`--shots &lt;папка&gt;`: лаунчер сам снимает свои экраны (только своё окно).</summary>
internal static class Shots
{
    private static bool _done;

    public static string? Requested
    {
        get
        {
            var args = Environment.GetCommandLineArgs();
            var index = Array.IndexOf(args, "--shots");
            return !_done && index >= 0 && index + 1 < args.Length ? args[index + 1] : null;
        }
    }

    public static async Task RunAsync(MainWindow shell, string folder)
    {
        _done = true;
        Directory.CreateDirectory(folder);
        // STARDUST_SHOTS_SIZE=640x500 — проверка маленьких и больших окон.
        if (Environment.GetEnvironmentVariable("STARDUST_SHOTS_SIZE")?.Split('x') is [var w, var h])
            shell.AppWindow.Resize(new Windows.Graphics.SizeInt32(int.Parse(w), int.Parse(h)));
        await Task.Delay(1500);
        shell.Surface.Background = Ui.Res("SolidBackgroundFillColorBaseBrush");
        await Save(shell, folder, "00-start");
        shell.ShowMain();
        var number = 1;
        foreach (var key in shell.PageKeys)
        {
            shell.Navigate(key);
            await Task.Delay(3500);
            await Save(shell, folder, $"{number++:00}-{key}");
        }
        shell.Navigate("home");
        shell.Surface.Background = null;
    }

    private static async Task Save(MainWindow shell, string folder, string name)
    {
        var bitmap = new RenderTargetBitmap();
        await bitmap.RenderAsync(shell.Surface);
        var pixels = (await bitmap.GetPixelsAsync()).ToArray();
        using var stream = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
        encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            (uint)bitmap.PixelWidth, (uint)bitmap.PixelHeight, 96, 96, pixels);
        await encoder.FlushAsync();
        var bytes = new byte[stream.Size];
        stream.Seek(0);
        await stream.ReadAsync(bytes.AsBuffer(), (uint)stream.Size, InputStreamOptions.None);
        await File.WriteAllBytesAsync(Path.Combine(folder, name + ".png"), bytes);
    }
}
