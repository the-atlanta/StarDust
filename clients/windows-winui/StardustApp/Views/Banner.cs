using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.UI;
using Windows.UI.ViewManagement;

namespace Stardust.App.Views;

/// <summary>Шапка главной: ночной пейзаж, цвета подмешаны из системного акцента.</summary>
internal static class Banner
{
    public static Color Accent => new UISettings().GetColorValue(UIColorType.Accent);

    private static Color Mix(uint dark, Color accent, double t)
    {
        byte Channel(int shift, byte a) => (byte)Math.Round(((dark >> shift) & 0xff) * (1 - t) + a * t);
        return Color.FromArgb(255, Channel(16, accent.R), Channel(8, accent.G), Channel(0, accent.B));
    }

    public static Grid Make(FrameworkElement content)
    {
        var accent = Accent;
        var sky = new LinearGradientBrush { StartPoint = new(0, 0), EndPoint = new(0, 1) };
        sky.GradientStops.Add(new GradientStop { Color = Mix(0x101218, accent, 0.20), Offset = 0 });
        sky.GradientStops.Add(new GradientStop { Color = Mix(0x101218, accent, 0.45), Offset = 0.7 });
        sky.GradientStops.Add(new GradientStop { Color = Mix(0x101218, accent, 0.62), Offset = 1 });

        var scene = new Canvas { Width = 980, Height = 236 };
        (double X, double Y, double R)[] stars =
            [(560, 34, 1.4), (640, 70, 1), (720, 28, 1.6), (820, 60, 1.2), (900, 22, 1), (470, 80, 1), (760, 104, 1), (930, 96, 1.4)];
        foreach (var (x, y, r) in stars)
        {
            var star = new Ellipse { Width = r * 2, Height = r * 2, Fill = new SolidColorBrush(Colors.White), Opacity = 0.7 };
            Canvas.SetLeft(star, x - r);
            Canvas.SetTop(star, y - r);
            scene.Children.Add(star);
        }
        scene.Children.Add(Shape("M792,56 l4,11 11,4 -11,4 -4,11 -4,-11 -11,-4 11,-4 z", Color.FromArgb(255, 0xf6, 0xd5, 0x8a)));
        scene.Children.Add(Shape("M0,196 h60 v-16 h40 v-24 h50 v16 h70 v-32 h40 v20 h60 v-12 h80 v28 h50 v-40 h60 v24 h70 v-16 h60 v32 h50 v-20 h80 v12 h60 v-28 h50 v20 h50 v68 H0 z",
            Mix(0x101218, accent, 0.28)));
        scene.Children.Add(Shape("M0,214 h90 v-12 h70 v8 h110 v-18 h60 v14 h120 v-10 h90 v16 h80 v-8 h120 v12 h90 v-14 h150 v44 H0 z",
            Mix(0x0a0b10, accent, 0.15)));

        // От края до края, без рамки и скруглений; фон всегда тёмный.
        var layers = new Grid { Height = 220, Background = sky, RequestedTheme = ElementTheme.Dark };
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
