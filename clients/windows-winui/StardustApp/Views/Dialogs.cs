using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Stardust.Core.V1;

namespace Stardust.App.Views;

/// <summary>Всплывающие окна: подробности достижения и советы.</summary>
internal static class Dialogs
{
    public static async Task Achievement(XamlRoot root, AchievementItem item, string category, string tier)
    {
        var body = Ui.Col(10, Ui.Text(item.Description, dim: true));
        var facts = new List<string>();
        if (tier.Length > 0) facts.Add(item.HasPoints ? $"{tier} · {item.Points} очк." : tier);
        facts.Add(category);
        if (item.HasUnlockedAt && DateTimeOffset.TryParse(item.UnlockedAt, out var at)) facts.Add($"Открыто {at:d MMMM yyyy}");
        body.Children.Add(Ui.Text(string.Join("\n", facts), 12));
        if (item.Locked && item.HasProgressTotal && item.ProgressTotal > 0)
        {
            body.Children.Add(new ProgressBar { Maximum = item.ProgressTotal, Value = item.ProgressCurrent });
            body.Children.Add(Ui.Text($"{item.ProgressCurrent} / {item.ProgressTotal}", 12, dim: true));
        }
        var rewards = new List<string>();
        if (item.RewardXp > 0) rewards.Add($"+{item.RewardXp} XP");
        rewards.AddRange(item.RewardItems.Select(r => $"{r.Id.Replace("minecraft:", "").Replace('_', ' ')} ×{r.Count}"));
        if (rewards.Count == 0 && item.RewardText.Length > 0) rewards.Add(item.RewardText);
        if (rewards.Count > 0)
        {
            body.Children.Add(Ui.Text("Награды", 14, bold: true));
            body.Children.Add(Ui.Text(string.Join("\n", rewards)));
        }
        await new ContentDialog
        {
            XamlRoot = root,
            Title = item.Title,
            Content = body,
            CloseButtonText = "Закрыть",
        }.ShowAsync();
    }

    public static async Task Tips(XamlRoot root)
    {
        (string Title, string Text)[] tips =
        [
            ("Запуск в один клик", "Большая кнопка на «Главной» ставит или запускает сборку. Клавиши: Ctrl+Enter."),
            ("Моды живут в «Сборке»", "Необязательные моды включаются там или прямо на «Главной»."),
            ("Поиск по логам с Regex", "Нажмите Regex в просмотре логов, чтобы искать регулярными выражениями."),
            ("Команды под рукой", "Ctrl+K открывает поиск команд, Ctrl+1…6 переключают разделы."),
        ];
        var pages = new FlipView { Width = 420, Height = 160 };
        foreach (var (title, text) in tips)
        {
            var page = Ui.Col(10, Ui.Text(title, 18, bold: true), Ui.Text(text, dim: true));
            page.Padding = new Thickness(48, 24, 48, 0);
            pages.Items.Add(page);
        }
        var dots = new PipsPager { NumberOfPages = tips.Length, HorizontalAlignment = HorizontalAlignment.Center };
        pages.SelectionChanged += (_, _) => dots.SelectedPageIndex = pages.SelectedIndex;
        dots.SelectedIndexChanged += (_, _) => pages.SelectedIndex = dots.SelectedPageIndex;
        await new ContentDialog
        {
            XamlRoot = root,
            Title = "Советы",
            Content = Ui.Col(8, pages, dots),
            CloseButtonText = "Готово",
        }.ShowAsync();
    }
}
