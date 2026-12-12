using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.UI;
using Windows.UI.ViewManagement;
using System.IO;

namespace Stardust.App.Views;

/// <summary>Вид баннера на главной; город и холмы меняются вместе с темой.</summary>
internal enum BannerKind { Day, Stars, Hills }

/// <summary>Шапка главной: пейзаж, цвета подмешаны из системного акцента.</summary>
internal static class Banner
{
    public static Color Accent => new UISettings().GetColorValue(UIColorType.Accent);

    private static Color Mix(uint dark, Color accent, double t)
    {
        byte Channel(int shift, byte a) => (byte)Math.Round(((dark >> shift) & 0xff) * (1 - t) + a * t);
        return Color.FromArgb(255, Channel(16, accent.R), Channel(8, accent.G), Channel(0, accent.B));
    }

    private static readonly string Saved = System.IO.Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "StardustApp", "banner");

    /// <summary>Выбор игрока; хранится у этого клиента, ядру он не нужен.</summary>
    public static BannerKind Choice
    {
        get
        {
            try { return Enum.TryParse<BannerKind>(File.ReadAllText(Saved), out var v) && Enum.IsDefined(v) ? v : BannerKind.Day; }
            catch (IOException) { return BannerKind.Day; }
            catch (UnauthorizedAccessException) { return BannerKind.Day; }
        }
        set
        {
            Directory.CreateDirectory(System.IO.Path.GetDirectoryName(Saved)!);
            File.WriteAllText(Saved, value.ToString());
        }
    }

    private const string Back = "M0,196 h60 v-16 h40 v-24 h50 v16 h70 v-32 h40 v20 h60 v-12 h80 v28 h50 v-40 h60 v24 h70 v-16 h60 v32 h50 v-20 h80 v12 h60 v-28 h50 v20 h50 v68 H0 z";
    private const string Front = "M0,214 h90 v-12 h70 v8 h110 v-18 h60 v14 h120 v-10 h90 v16 h80 v-8 h120 v12 h90 v-14 h150 v44 H0 z";
    private const string Gold = "M792,56 l4,11 11,4 -11,4 -4,11 -4,-11 -11,-4 11,-4 z";

    public static Grid Make(FrameworkElement content, bool light)
    {
        var accent = Accent;
        var kind = Choice;
        uint paper = light ? 0xffffffu : 0x101218u;
        // Доли акцента в небе: сверху и снизу.
        var (top, bottom) = (kind, light) switch
        {
            (BannerKind.Day, true) => (0.28, 0.06),
            (BannerKind.Day, false) => (0.20, 0.62),
            (_, true) => (0.10, 0.04),
            _ => (0.10, 0.26),
        };
        var sky = new LinearGradientBrush { StartPoint = new(0, 0), EndPoint = new(0, 1) };
        // Ночные звёзды — со своими цветами, акцент Windows их не красит.
        var night = kind == BannerKind.Stars && !light;
        sky.GradientStops.Add(new GradientStop { Color = night ? Color.FromArgb(255, 0x12, 0x15, 0x2b) : Mix(paper, accent, top), Offset = 0 });
        sky.GradientStops.Add(new GradientStop { Color = night ? Color.FromArgb(255, 0x2b, 0x25, 0x52) : Mix(paper, accent, bottom), Offset = 1 });

        var scene = new Canvas { Width = 980, Height = 236 };
        var gold = light ? Color.FromArgb(255, 0xe9, 0xa8, 0x1c) : Color.FromArgb(255, 0xf6, 0xd5, 0x8a);
        Color Tint(byte alpha) => Color.FromArgb(alpha, accent.R, accent.G, accent.B);
        switch (kind)
        {
            case BannerKind.Day:
                if (light)
                {
                    Oval(scene, 860, 52, 26, 26, Color.FromArgb(255, 0xff, 0xd6, 0x6b));
                    foreach (var (x, y, w, h) in new (double, double, double, double)[]
                        { (620, 62, 52, 15), (652, 52, 30, 17), (760, 104, 44, 12), (500, 34, 34, 10) })
                        Oval(scene, x, y, w, h, Color.FromArgb(217, 255, 255, 255));
                    scene.Children.Add(Shape(Back, Mix(0xffffff, accent, 0.34)));
                    scene.Children.Add(Shape(Front, Mix(0xffffff, accent, 0.48)));
                }
                else
                {
                    Stars(scene);
                    scene.Children.Add(Shape(Gold, gold));
                    scene.Children.Add(Shape(Back, Mix(0x101218, accent, 0.28)));
                    scene.Children.Add(Shape(Front, Mix(0x0a0b10, accent, 0.15)));
                }
                break;
            case BannerKind.Stars:
                Oval(scene, 840, 10, 190, 190, night ? Color.FromArgb(48, 0x6f, 0x9b, 0xe8) : Tint(26));
                Oval(scene, 700, 250, 150, 150, Color.FromArgb(night ? (byte)56 : (byte)36, 0x8f, 0x82, 0xe6));
                if (night) Stars(scene);
                scene.Children.Add(Shape(Gold, gold));
                scene.Children.Add(Shape("M690,44 l3,7 7,3 -7,3 -3,7 -3,-7 -7,-3 7,-3 z", night ? Color.FromArgb(160, 0x8c, 0xc4, 0xff) : Tint(128)));
                scene.Children.Add(Shape("M900,130 l3,9 9,3 -9,3 -3,9 -3,-9 -9,-3 9,-3 z", Color.FromArgb(153, 0x8f, 0x82, 0xe6)));
                break;
            default:
                if (!light) Stars(scene);
                scene.Children.Add(Shape("M0,170 C160,120 300,190 470,158 S760,100 980,150 V236 H0 z", Tint(light ? (byte)26 : (byte)56)));
                scene.Children.Add(Shape("M0,200 C200,165 380,215 580,188 S840,160 980,192 V236 H0 z", Tint(light ? (byte)41 : (byte)80)));
                scene.Children.Add(Shape(Gold, gold));
                break;
        }
        return Compose(sky, scene, content, light ? ElementTheme.Light : ElementTheme.Dark);
    }

    private static void Stars(Canvas scene)
    {
        (double X, double Y, double R)[] stars =
            [(560, 34, 1.4), (640, 70, 1), (720, 28, 1.6), (820, 60, 1.2), (900, 22, 1), (470, 80, 1), (760, 104, 1), (930, 96, 1.4)];
        foreach (var (x, y, r) in stars) Oval(scene, x, y, r, r, Color.FromArgb(178, 255, 255, 255));
    }

    private static void Oval(Canvas scene, double x, double y, double rx, double ry, Color fill)
    {
        var oval = new Ellipse { Width = rx * 2, Height = ry * 2, Fill = new SolidColorBrush(fill) };
        Canvas.SetLeft(oval, x - rx);
        Canvas.SetTop(oval, y - ry);
        scene.Children.Add(oval);
    }

    /// <summary>От края до края, без рамки и скруглений.</summary>
    private static Grid Compose(Brush sky, Canvas scene, FrameworkElement content, ElementTheme theme)
    {
        var layers = new Grid { Height = 220, Background = sky, RequestedTheme = theme };
        layers.Children.Add(new Viewbox { Child = scene, Stretch = Stretch.UniformToFill, VerticalAlignment = VerticalAlignment.Bottom });
        layers.Children.Add(content);
        return layers;
    }

    private static Microsoft.UI.Xaml.Shapes.Path Shape(string data, Color fill) => new()
    {
        Data = (Geometry)XamlBindingHelper.ConvertValue(typeof(Geometry), data),
        Fill = new SolidColorBrush(fill),
    };
}
