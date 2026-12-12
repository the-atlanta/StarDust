using Stardust.App.Views;
using Stardust.Client;
using Stardust.Core.V1;

namespace Stardust.App;

/// <summary>Ход запуска живёт в окне, а не в экране: переходы по разделам
/// его не теряют, а «Главная» только показывает текущее состояние.</summary>
internal sealed class LaunchSession(CoreClient api)
{
    private readonly Estimate _estimate = new();

    /// <summary>Идёт подготовка или установка.</summary>
    public bool Busy { get; private set; }
    public bool Running { get; private set; }
    public OperationSnapshot? Progress { get; private set; }
    public long? SecondsLeft { get; private set; }
    public string Note { get; private set; } = "";
    public string OperationId { get; private set; } = "";
    public event Action? Changed;

    /// <summary>Сверяемся с ядром: игра могла закрыться или быть запущена раньше.</summary>
    public async Task RefreshAsync()
    {
        if (Busy) return;
        var state = await api.Minecraft.GetGameStateAsync(new Empty());
        Running = state.State == "running";
        if (Running) OperationId = state.OperationId;
        Changed?.Invoke();
    }

    public async Task StartAsync()
    {
        if (Busy || Running) return;
        (Busy, Progress, Note) = (true, null, "");
        Changed?.Invoke();
        try
        {
            OperationId = (await api.Minecraft.LaunchAsync(api.Instance.ToLaunchRequest())).OperationId;
            var last = await CoreClient.WatchAsync(
                api.Minecraft.SubscribeOperation(new SubscribeOperationRequest { OperationId = OperationId }),
                snapshot =>
                {
                    Progress = snapshot;
                    _estimate.Add(snapshot.HasEtaSecs ? snapshot.EtaSecs : null);
                    SecondsLeft = _estimate.Seconds();
                    Changed?.Invoke();
                });
            if (last?.State == "failed") Note = ErrorText.Of(last.Error);
            else if (last?.State == "cancelled") Note = "Запуск отменён.";
            else
            {
                Running = true;
                Notify.Toast("Игра запущена");
            }
        }
        catch (Exception error)
        {
            Note = ErrorText.Of(error);
        }
        finally
        {
            Busy = false;
            Changed?.Invoke();
        }
    }

    /// <summary>Отменяет запуск или останавливает игру.</summary>
    public async Task StopAsync()
    {
        try
        {
            await api.Minecraft.CancelLaunchAsync(new CancelLaunchRequest { OperationId = OperationId });
            Running = false;
        }
        catch (Exception error)
        {
            Note = ErrorText.Of(error);
        }
        Changed?.Invoke();
    }
}
