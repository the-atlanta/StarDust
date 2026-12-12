using Google.Protobuf;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App;

/// <summary>3D-модель как на маке: 96 кадров от ядра, крутится мышью с инерцией,
/// пока грузится — крутилка, при отказе — причина.</summary>
internal sealed class PlayerModel : Grid
{
    private const int Count = 96;
    private const double TurnRate = 0.8;

    private readonly CoreClient _api;
    private readonly BitmapImage?[] _frames = new BitmapImage?[Count];
    private readonly Image _image = new();
    private readonly ProgressRing _ring = new() { IsActive = true, Width = 32, Height = 32 };
    private readonly TextBlock _failure = Ui.Text("", 12, dim: true);
    private readonly Microsoft.UI.Dispatching.DispatcherQueueTimer _spin;
    private CancellationTokenSource _loading = new();
    private double _yaw = 25;
    private double _velocity;
    private double _lastX;
    private DateTime _lastMove;
    private bool _dragging;

    public PlayerModel(CoreClient api, double width, double height)
    {
        _api = api;
        Width = width;
        Height = height;
        CornerRadius = WinStyle.Radius(8);
        Background = Ui.Res("SubtleFillColorSecondaryBrush");
        _failure.TextAlignment = TextAlignment.Center;
        _failure.VerticalAlignment = VerticalAlignment.Center;
        _failure.Margin = new Thickness(12);
        Children.Add(_image);
        Children.Add(_ring);
        Children.Add(_failure);
        ToolTipService.SetToolTip(this, "Потяните, чтобы повернуть");

        _spin = DispatcherQueue.CreateTimer();
        _spin.Interval = TimeSpan.FromMilliseconds(16);
        _spin.Tick += (_, _) =>
        {
            _yaw += _velocity * 0.016;
            _velocity *= Math.Exp(-3 * 0.016);
            Show();
            if (Math.Abs(_velocity) < 8) _spin.Stop();
        };
        PointerPressed += (_, e) =>
        {
            _spin.Stop();
            _dragging = CapturePointer(e.Pointer);
            (_lastX, _lastMove, _velocity) = (e.GetCurrentPoint(this).Position.X, DateTime.UtcNow, 0);
        };
        PointerMoved += (_, e) =>
        {
            if (!_dragging) return;
            var x = e.GetCurrentPoint(this).Position.X;
            var now = DateTime.UtcNow;
            var turn = -(x - _lastX) * TurnRate;
            _yaw += turn;
            _velocity = Math.Clamp(turn / Math.Max((now - _lastMove).TotalSeconds, 0.001), -720, 720);
            (_lastX, _lastMove) = (x, now);
            Show();
        };
        PointerReleased += (_, e) =>
        {
            _dragging = false;
            ReleasePointerCapture(e.Pointer);
            if (Math.Abs(_velocity) >= 8) _spin.Start();
        };
        Unloaded += (_, _) => { _spin.Stop(); _loading.Cancel(); };
    }

    /// <summary>Перезапрашивает кадры: своя внешность или примеряемый PNG.</summary>
    public async Task LoadAsync(string pose = "stand", bool hideCape = false, byte[]? skin = null, bool slim = false)
    {
        _loading.Cancel();
        _loading = new CancellationTokenSource();
        var token = _loading.Token;
        _failure.Text = "";
        _ring.IsActive = true;
        var player = new RenderPlayerRequest
        {
            Width = 440, Height = 580, Pose = pose, HideCape = hideCape,
            YawDegrees = (float)(((_yaw % 360) + 360) % 360),
        };
        if (skin is not null)
        {
            player.SkinPng = ByteString.CopyFrom(skin);
            player.Model = slim ? SkinModel.Slim : SkinModel.Classic;
        }
        var stale = true;
        try
        {
            using var call = _api.Account.RenderTurntable(new RenderTurntableRequest { Frames = Count, Player = player });
            while (await call.ResponseStream.MoveNext(token))
            {
                var frame = call.ResponseStream.Current;
                if (frame.Index >= Count) continue;
                var bitmap = await Ui.Png(frame.Png.ToByteArray());
                if (token.IsCancellationRequested) return;
                // Старые кадры держим до первого нового, чтобы модель не мигала.
                if (stale) Array.Clear(_frames);
                stale = false;
                _frames[frame.Index] = bitmap;
                _ring.IsActive = false;
                Show();
            }
        }
        catch (Exception) when (token.IsCancellationRequested) { }
        catch (Exception error)
        {
            Array.Clear(_frames);
            _image.Source = null;
            _ring.IsActive = false;
            _failure.Text = "3D-модель не загрузилась. " + ErrorText.Of(error);
        }
    }

    /// <summary>Ближайший к углу из уже пришедших кадров.</summary>
    private void Show()
    {
        var wanted = ((int)Math.Round(_yaw / 360 * Count) % Count + Count) % Count;
        for (var distance = 0; distance <= Count / 2; distance++)
        {
            var frame = _frames[(wanted + distance) % Count] ?? _frames[(wanted - distance + Count) % Count];
            if (frame is null) continue;
            _image.Source = frame;
            return;
        }
    }
}
