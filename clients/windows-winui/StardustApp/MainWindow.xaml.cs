using Microsoft.Extensions.DependencyInjection;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.App.ViewModels;
using Stardust.App.Views;

namespace Stardust.App;

public sealed partial class MainWindow : Window
{
    public ShellViewModel ViewModel { get; } = App.Services.GetRequiredService<ShellViewModel>();

    public MainWindow()
    {
        InitializeComponent();
        NavView.DataContext = ViewModel;
        NavView.SelectedItem = NavView.MenuItems[0];
    }

    private void NavView_Loaded(object sender, RoutedEventArgs e)
    {
        if (ContentFrame.Content is null)
        {
            ContentFrame.Navigate(typeof(HomePage));
        }

        _ = ViewModel.ConnectCommand.ExecuteAsync(null);
    }

    private void NavView_SelectionChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem item)
        {
            return;
        }

        var pageType = item.Tag switch
        {
            "build" => typeof(BuildPage),
            "server" => typeof(ServerPage),
            "news" => typeof(NewsPage),
            "logs" => typeof(LogsPage),
            "settings" => typeof(SettingsPage),
            _ => typeof(HomePage),
        };

        if (ContentFrame.CurrentSourcePageType != pageType)
        {
            ContentFrame.Navigate(pageType);
        }
    }
}
