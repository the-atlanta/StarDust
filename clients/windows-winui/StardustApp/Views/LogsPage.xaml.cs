using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml.Controls;
using Stardust.App.ViewModels;

namespace Stardust.App.Views;

public sealed partial class LogsPage : Page
{
    public ShellViewModel ViewModel { get; } = App.Services.GetRequiredService<ShellViewModel>();

    public LogsPage()
    {
        InitializeComponent();
    }
}
