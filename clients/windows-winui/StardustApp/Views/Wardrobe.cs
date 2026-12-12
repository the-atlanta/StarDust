using Google.Protobuf;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;
using Windows.Storage.Pickers;

namespace Stardust.App.Views;

/// <summary>Гардероб как на маке: позы, плащ, свой PNG, импорт с аккаунта Mojang.</summary>
internal static class Wardrobe
{
    private const int MaxSkinBytes = 256 * 1024;
    private static readonly string[] Poses = ["stand", "arms_crossed", "victory"];

    public static async Task ShowAsync(MainWindow shell, XamlRoot root)
    {
        var api = shell.Api;
        byte[]? candidate = null;
        var closed = new CancellationTokenSource();
        var render = new CancellationTokenSource();

        var model = new Image { Width = 220, Height = 290 };
        var pose = new ComboBox { ItemsSource = new[] { "Стоя", "Руки скрещены", "Победа" }, SelectedIndex = 0, Width = 220 };
        var cape = new ToggleSwitch { IsOn = true, OnContent = "Плащ", OffContent = "Плащ" };
        var arms = new ComboBox { ItemsSource = new[] { "Широкие руки", "Тонкие руки" }, SelectedIndex = 0, Width = 220 };
        var note = Ui.Text("", 12, dim: true);
        var missing = Ui.Text("", 12, dim: true);
        missing.Width = 220;
        missing.HorizontalAlignment = HorizontalAlignment.Center;

        async Task Draw()
        {
            render.Cancel();
            render = CancellationTokenSource.CreateLinkedTokenSource(closed.Token);
            var token = render.Token;
            var player = new RenderPlayerRequest
            {
                Width = 440, Height = 580, YawDegrees = 25,
                Pose = Poses[pose.SelectedIndex], HideCape = !cape.IsOn,
            };
            if (candidate is not null)
            {
                player.SkinPng = ByteString.CopyFrom(candidate);
                player.Model = arms.SelectedIndex == 1 ? SkinModel.Slim : SkinModel.Classic;
            }
            try
            {
                using var call = api.Account.RenderTurntable(new RenderTurntableRequest { Frames = 1, Player = player });
                while (await call.ResponseStream.MoveNext(token))
                    model.Source = await Ui.Png(call.ResponseStream.Current.Png.ToByteArray());
            }
            catch (Exception) when (token.IsCancellationRequested) { }
            catch (Exception error)
            {
                // Без модели не держим пустое место и мёртвые переключатели позы.
                model.Visibility = pose.Visibility = cape.Visibility = Visibility.Collapsed;
                missing.Text = "Предпросмотр: " + ErrorText.Of(error);
            }
        }

        async Task Change(string done, Func<Task> work)
        {
            note.Text = "";
            try
            {
                await work();
                Notify.Toast(done);
                candidate = null;
                await Draw();
            }
            catch (Exception error) { note.Text = ErrorText.Of(error); }
        }

        var wear = Ui.Button("Надеть этот скин", () => Change("Скин загружен", async () =>
            await api.Account.UploadSkinAsync(new UploadSkinRequest
            {
                Png = ByteString.CopyFrom(candidate!),
                Model = arms.SelectedIndex == 1 ? SkinModel.Slim : SkinModel.Classic,
            })), accent: true);
        wear.Visibility = arms.Visibility = Visibility.Collapsed;

        var choose = Ui.Button("Выбрать PNG…", async () =>
        {
            var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.Downloads };
            picker.FileTypeFilter.Add(".png");
            WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(shell));
            if (await picker.PickSingleFileAsync() is not { } file) return;
            var bytes = await File.ReadAllBytesAsync(file.Path);
            if (!IsSkin(bytes))
            {
                note.Text = "Скин — это PNG 64×64 или 64×32, не больше 256 КБ.";
                return;
            }
            candidate = bytes;
            wear.Visibility = arms.Visibility = Visibility.Visible;
            await Draw();
        });

        var source = new TextBox { PlaceholderText = "Ник или UUID", Width = 220 };
        var sync = new ToggleSwitch { OnContent = "Синхронизировать", OffContent = "Синхронизировать" };
        var import = Ui.Button("Импортировать скин и плащ", () => Change("Скин импортирован", async () =>
            await api.Account.ImportSkinAsync(new ImportSkinRequest { Source = source.Text.Trim(), KeepSynced = sync.IsOn })));
        import.IsEnabled = false;
        source.TextChanged += (_, _) => import.IsEnabled = source.Text.Trim().Length > 0;

        pose.SelectionChanged += async (_, _) => await Draw();
        cape.Toggled += async (_, _) => await Draw();
        arms.SelectionChanged += async (_, _) => await Draw();

        var right = Ui.Col(8, Ui.Text("Свой PNG", 14, bold: true), choose, arms, wear,
            Ui.Text("С аккаунта Mojang", 14, bold: true), source, sync, import,
            Ui.Text("Сервер сменит скин при следующем заходе. Загрузка убирает импортированный плащ.", 12, dim: true), note);
        right.Width = 240;
        var dialog = new ContentDialog
        {
            XamlRoot = root,
            Title = "Гардероб",
            Content = new ScrollViewer { Content = Ui.Row(20, Ui.Col(8, model, missing, pose, cape), right) },
            CloseButtonText = "Готово",
        };
        dialog.Resources["ContentDialogMaxWidth"] = 640.0;
        _ = Draw();
        await dialog.ShowAsync();
        closed.Cancel();
    }

    private static bool IsSkin(byte[] png)
    {
        if (png.Length is < 24 or > MaxSkinBytes || png[0] != 0x89 || png[1] != 'P') return false;
        int Read(int at) => (png[at] << 24) | (png[at + 1] << 16) | (png[at + 2] << 8) | png[at + 3];
        return Read(16) == 64 && Read(20) is 64 or 32;
    }
}
