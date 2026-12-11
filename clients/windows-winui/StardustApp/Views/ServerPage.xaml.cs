using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.App.ViewModels;
using Windows.ApplicationModel.DataTransfer;

namespace Stardust.App.Views;

public sealed partial class ServerPage : Page
{
    public ShellViewModel ViewModel { get; } = App.Services.GetRequiredService<ShellViewModel>();

    public ServerPage()
    {
        InitializeComponent();
    }

    private void CopyAddress_Click(object sender, RoutedEventArgs e)
    {
        var package = new DataPackage();
        package.SetText(ViewModel.ServerHost);
        Clipboard.SetContent(package);
    }

    private async void OpenMap_Click(object sender, RoutedEventArgs e)
    {
        try
        {
            await Windows.System.Launcher.LaunchUriAsync(new Uri($"https://{ViewModel.ServerHost}/map"));
        }
        catch (Exception)
        {
            // Ссылка не открылась - для scaffold это не критично.
        }
    }
}
