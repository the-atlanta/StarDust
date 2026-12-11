using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Data;

namespace Stardust.App.Converters;

/// <summary>bool → Visibility для x:Bind. <see cref="Invert"/> меняет условие.</summary>
public sealed class BoolToVisibilityConverter : IValueConverter
{
    public bool Invert { get; set; }

    public object Convert(object value, Type targetType, object parameter, string language)
    {
        var flag = value is bool boolean && boolean;
        if (Invert)
        {
            flag = !flag;
        }

        return flag ? Visibility.Visible : Visibility.Collapsed;
    }

    public object ConvertBack(object value, Type targetType, object parameter, string language) =>
        throw new NotSupportedException();
}
