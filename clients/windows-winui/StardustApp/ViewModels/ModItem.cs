using CommunityToolkit.Mvvm.ComponentModel;

namespace Stardust.App.ViewModels;

/// <summary>Демонстрационный мод в списке сборки.</summary>
public partial class ModItem : ObservableObject
{
    public ModItem(
        string name,
        string summary,
        double sizeMb,
        string? profile,
        bool isEnabled,
        params string[] conflictsWith)
    {
        Name = name;
        Summary = summary;
        SizeMb = sizeMb;
        Profile = profile;
        ConflictsWith = conflictsWith;
        _isEnabled = isEnabled;
    }

    public string Name { get; }

    public string Summary { get; }

    public double SizeMb { get; }

    public string? Profile { get; }

    public IReadOnlyList<string> ConflictsWith { get; }

    [ObservableProperty]
    private bool _isEnabled;

    [ObservableProperty]
    private bool _isLocked;

    public bool CanToggle => !IsLocked;

    public string Detail
    {
        get
        {
            var parts = new List<string> { Summary, $"{SizeMb:0.0} МБ" };
            if (Profile is not null)
            {
                parts.Add(Profile);
            }

            if (ConflictsWith.Count > 0)
            {
                parts.Add("конфликт: " + string.Join(", ", ConflictsWith));
            }

            return string.Join(" · ", parts);
        }
    }

    partial void OnIsLockedChanged(bool value) => OnPropertyChanged(nameof(CanToggle));
}
