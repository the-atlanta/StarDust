using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;

namespace Stardust.App;

/// <summary>Меньше этого окно не сжимается. В WinUI 1.6 своего свойства нет,
/// поэтому отвечаем на WM_GETMINMAXINFO.</summary>
internal static class MinimumSize
{
    private const int GetMinMaxInfo = 0x0024;
    private delegate IntPtr Proc(IntPtr window, int message, IntPtr wide, IntPtr extra, IntPtr id, IntPtr data);
    // Держим делегат, иначе сборщик заберёт его из-под Windows.
    private static Proc? _proc;

    [DllImport("comctl32.dll")] private static extern bool SetWindowSubclass(IntPtr window, Proc proc, IntPtr id, IntPtr data);
    [DllImport("comctl32.dll")] private static extern IntPtr DefSubclassProc(IntPtr window, int message, IntPtr wide, IntPtr extra);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr window);

    [StructLayout(LayoutKind.Sequential)]
    private struct Limits
    {
        public int ReservedX, ReservedY, MaxWidth, MaxHeight, MaxX, MaxY, MinWidth, MinHeight, TrackWidth, TrackHeight;
    }

    /// <param name="width">В единицах при 100% — масштаб экрана учитывается.</param>
    public static void Apply(Window window, int width, int height)
    {
        _proc = (handle, message, wide, extra, _, _) =>
        {
            var result = DefSubclassProc(handle, message, wide, extra);
            if (message != GetMinMaxInfo) return result;
            var scale = GetDpiForWindow(handle) / 96.0;
            var limits = Marshal.PtrToStructure<Limits>(extra);
            limits.MinWidth = (int)(width * scale);
            limits.MinHeight = (int)(height * scale);
            Marshal.StructureToPtr(limits, extra, false);
            return result;
        };
        SetWindowSubclass(WinRT.Interop.WindowNative.GetWindowHandle(window), _proc, 1, 0);
    }
}
