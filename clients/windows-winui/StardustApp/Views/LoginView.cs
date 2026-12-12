using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Вход: пароль, регистрация или подтверждение в Telegram.</summary>
internal sealed class LoginView : StackPanel
{
    private readonly MainWindow _shell;
    private readonly TextBox _name = new() { PlaceholderText = "Ник", Width = 320 };
    private readonly PasswordBox _password = new() { PlaceholderText = "Пароль", Width = 320 };
    private readonly TextBox _code = new() { PlaceholderText = "Код из Telegram", Width = 210 };
    private readonly TextBlock _status = Ui.Text("", dim: true);
    private readonly StackPanel _form;
    private readonly StackPanel _waiting;
    private string? _operation;

    public LoginView(MainWindow shell)
    {
        _shell = shell;
        Spacing = 10;
        HorizontalAlignment = HorizontalAlignment.Center;
        VerticalAlignment = VerticalAlignment.Center;

        var password = Ui.Button("Войти", () => Run(api => api.LoginAsync(Credentials()).ResponseAsync), accent: true);
        var register = Ui.Button("Создать аккаунт", () => Run(api => api.RegisterAsync(Credentials()).ResponseAsync));
        var telegram = Ui.Button("Войти через Telegram",
            () => Run(api => api.StartPasswordlessAsync(new PasswordlessRequest { Username = _name.Text.Trim() }).ResponseAsync));
        foreach (var button in new[] { password, register, telegram }) button.Width = 320;
        var modes = new SelectorBar { HorizontalAlignment = HorizontalAlignment.Center };
        modes.Items.Add(new SelectorBarItem { Text = "Вход" });
        modes.Items.Add(new SelectorBarItem { Text = "Создать аккаунт" });
        modes.SelectedItem = modes.Items[0];
        register.Visibility = Visibility.Collapsed;
        modes.SelectionChanged += (s, _) =>
        {
            var signUp = s.Items.IndexOf(s.SelectedItem) == 1;
            register.Visibility = signUp ? Visibility.Visible : Visibility.Collapsed;
            password.Visibility = telegram.Visibility = signUp ? Visibility.Collapsed : Visibility.Visible;
        };
        register.Style = (Style)Application.Current.Resources["AccentButtonStyle"];
        _form = Ui.Col(10, modes, _name, _password, password, register, telegram);

        var confirm = Ui.Button("Подтвердить код", async () =>
            await _shell.Api.Auth.SubmitCodeAsync(new SubmitCodeRequest { OperationId = _operation, Code = _code.Text.Trim() }));
        var cancel = Ui.Button("Отмена", async () =>
            await _shell.Api.Auth.CancelOperationAsync(new CancelOperationRequest { OperationId = _operation }));
        _waiting = Ui.Col(10, new ProgressBar { IsIndeterminate = true, Width = 320 }, Ui.Row(8, _code, confirm), cancel);
        _waiting.Visibility = Visibility.Collapsed;

        var logo = Art.Logo(64);
        var title = Ui.Text("Stardust", 22, bold: true);
        logo.HorizontalAlignment = title.HorizontalAlignment = HorizontalAlignment.Center;
        _status.HorizontalAlignment = HorizontalAlignment.Center;
        Children.Add(logo);
        Children.Add(title);
        Children.Add(_form);
        Children.Add(_waiting);
        Children.Add(_status);
    }

    private CredentialsRequest Credentials() => new() { Username = _name.Text.Trim(), Password = _password.Password };

    private async Task Run(Func<AuthService.AuthServiceClient, Task<OperationStarted>> start)
    {
        if (_name.Text.Trim().Length == 0)
        {
            _status.Text = "Введите ник.";
            return;
        }
        var api = _shell.Api.Auth;
        _status.Text = "";
        try
        {
            _operation = (await start(api)).OperationId;
            var last = await CoreClient.WatchAsync(
                api.SubscribeOperation(new SubscribeOperationRequest { OperationId = _operation }),
                snapshot =>
                {
                    if (snapshot.Phase is "auth.awaiting_telegram" or "auth.polling")
                    {
                        _form.Visibility = Visibility.Collapsed;
                        _waiting.Visibility = Visibility.Visible;
                        _status.Text = snapshot.HasHint ? snapshot.Hint : "Подтвердите вход в Telegram.";
                    }
                });
            if (last?.State == "succeeded")
            {
                _shell.ShowMain();
                return;
            }
            _status.Text = last?.State == "cancelled" ? "Вход отменён." : ErrorText.Of(last?.Error);
        }
        catch (Exception error)
        {
            _status.Text = ErrorText.Of(error);
        }
        _form.Visibility = Visibility.Visible;
        _waiting.Visibility = Visibility.Collapsed;
        _password.Password = "";
    }
}
