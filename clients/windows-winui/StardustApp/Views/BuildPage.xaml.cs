using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml.Controls;
using Stardust.App.ViewModels;

namespace Stardust.App.Views;

public sealed partial class BuildPage : Page
{
    public ShellViewModel ViewModel { get; } = App.Services.GetRequiredService<ShellViewModel>();

    public BuildPage()
    {
        InitializeComponent();
    }
}
