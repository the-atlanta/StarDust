namespace Stardust.App.ViewModels;

/// <summary>Демонстрационная новость.</summary>
public sealed class NewsItem
{
    public required string Title { get; init; }

    public required string Body { get; init; }

    public required string Meta { get; init; }

    /// <summary>Маркер непрочитанного; пустая строка, если новость прочитана.</summary>
    public string Marker { get; init; } = string.Empty;
}
