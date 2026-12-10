using System.Text.Json.Nodes;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Foundation;
using Windows.UI;

namespace BookShelf;

/// <summary>Lays children out left to right and wraps them into rows.</summary>
public sealed class WrapPanel : Panel
{
    public double Spacing { get; set; } = 12;
    public double RowSpacing { get; set; } = 18;

    protected override Size MeasureOverride(Size available)
    {
        double x = 0, y = 0, row = 0, width = 0;
        foreach (var child in Children)
        {
            child.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > available.Width)
            {
                y += row + RowSpacing;
                x = 0;
                row = 0;
            }
            x += size.Width + Spacing;
            row = Math.Max(row, size.Height);
            width = Math.Max(width, x);
        }
        return new Size(double.IsInfinity(available.Width) ? width : available.Width, y + row);
    }

    protected override Size ArrangeOverride(Size final)
    {
        double x = 0, y = 0, row = 0;
        foreach (var child in Children)
        {
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > final.Width)
            {
                y += row + RowSpacing;
                x = 0;
                row = 0;
            }
            child.Arrange(new Rect(x, y, size.Width, size.Height));
            x += size.Width + Spacing;
            row = Math.Max(row, size.Height);
        }
        return final;
    }
}

public static class Ui
{
    public static TextBlock Text(string text, double size = 14, bool bold = false, double opacity = 1, bool wrap = false) => new()
    {
        Text = text,
        FontSize = size,
        FontWeight = bold ? FontWeights.SemiBold : FontWeights.Normal,
        Opacity = opacity,
        TextWrapping = wrap ? TextWrapping.WrapWholeWords : TextWrapping.NoWrap,
        TextTrimming = wrap ? TextTrimming.None : TextTrimming.CharacterEllipsis,
    };

    public static TextBlock Title(string text) => Text(text, 22, bold: true);

    public static StackPanel Column(double spacing = 8, params UIElement[] children)
    {
        var panel = new StackPanel { Spacing = spacing };
        foreach (var child in children) panel.Children.Add(child);
        return panel;
    }

    public static StackPanel Row(double spacing = 8, params UIElement[] children)
    {
        var panel = new StackPanel { Orientation = Orientation.Horizontal, Spacing = spacing };
        foreach (var child in children) panel.Children.Add(child);
        return panel;
    }

    public static Button Accent(string label, Action action)
    {
        var button = new Button { Content = label, Style = (Style)Application.Current.Resources["AccentButtonStyle"], CornerRadius = new CornerRadius(16), Padding = new Thickness(18, 6, 18, 6) };
        button.Click += (_, _) => action();
        return button;
    }

    public static Button Plain(string label, Action action)
    {
        var button = new Button { Content = label, CornerRadius = new CornerRadius(16), Padding = new Thickness(18, 6, 18, 6) };
        button.Click += (_, _) => action();
        return button;
    }

    public static UIElement Spinner() => new ProgressRing { IsActive = true, Width = 32, Height = 32, Margin = new Thickness(0, 48, 0, 0), HorizontalAlignment = HorizontalAlignment.Center };

    public static UIElement Empty(string title, string message, string glyph = "")
    {
        return new StackPanel
        {
            Spacing = 10,
            Margin = new Thickness(0, 80, 0, 0),
            HorizontalAlignment = HorizontalAlignment.Center,
            MaxWidth = 460,
            Children =
            {
                new FontIcon { Glyph = glyph, FontSize = 64, Opacity = 0.4 },
                new TextBlock { Text = title, FontSize = 24, FontWeight = FontWeights.Bold, HorizontalAlignment = HorizontalAlignment.Center, TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center },
                new TextBlock { Text = message, Opacity = 0.7, HorizontalAlignment = HorizontalAlignment.Center, TextWrapping = TextWrapping.Wrap, TextAlignment = TextAlignment.Center },
            },
        };
    }

    public static ScrollViewer Scroll(UIElement content) => new()
    {
        Content = new Border { Child = content, Padding = new Thickness(28, 18, 28, 28), MaxWidth = 1400 },
        HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
    };

    private static readonly Color[] Gradient = [Color.FromArgb(255, 0xFF, 0xA8, 0x3D), Color.FromArgb(255, 0xF5, 0x66, 0x12)];

    /// <summary>A book cover that loads in the background; shows the title until then.</summary>
    public static FrameworkElement Cover(JsonNode book, double width)
    {
        var height = Math.Round(width * 1.5);
        var placeholder = new Border
        {
            Width = width,
            Height = height,
            CornerRadius = new CornerRadius(6),
            Padding = new Thickness(10),
            Background = new LinearGradientBrush
            {
                StartPoint = new Point(0, 0),
                EndPoint = new Point(1, 1),
                GradientStops = { new GradientStop { Color = Gradient[0], Offset = 0 }, new GradientStop { Color = Gradient[1], Offset = 1 } },
            },
            Child = new TextBlock
            {
                Text = book.S("title"),
                Foreground = new SolidColorBrush(Colors.White),
                FontWeight = FontWeights.Bold,
                TextWrapping = TextWrapping.Wrap,
                TextAlignment = TextAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                MaxLines = 5,
                TextTrimming = TextTrimming.CharacterEllipsis,
            },
        };
        var holder = new Grid { Width = width, Height = height, VerticalAlignment = VerticalAlignment.Bottom };
        holder.Children.Add(placeholder);
        if (book.OS("coverUrl") != null) LoadCover(holder, book.Copy(), width, height);
        return holder;
    }

    private static async void LoadCover(Grid holder, JsonNode book, double width, double height)
    {
        try
        {
            var path = (await Native.Call("cover", new { book }))?.GetValue<string>();
            if (path == null) return;
            var image = new Image
            {
                Source = new BitmapImage(new Uri(path)) { DecodePixelWidth = (int)(width * 2) },
                Stretch = Stretch.UniformToFill,
            };
            holder.Children.Add(new Border { Width = width, Height = height, CornerRadius = new CornerRadius(6), Child = image });
        }
        catch
        {
            // Keep the placeholder.
        }
    }

    public static UIElement Shelf(string title, IEnumerable<UIElement> cards, Action? more = null)
    {
        var header = new Grid();
        header.Children.Add(Title(title));
        if (more != null)
        {
            var link = new HyperlinkButton { Content = L.T("more"), HorizontalAlignment = HorizontalAlignment.Right };
            link.Click += (_, _) => more();
            header.Children.Add(link);
        }
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 14 };
        foreach (var card in cards) row.Children.Add(card);
        var scroller = new ScrollViewer
        {
            Content = row,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Auto,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            HorizontalScrollMode = ScrollMode.Enabled,
            VerticalScrollMode = ScrollMode.Disabled,
            Padding = new Thickness(0, 0, 0, 12),
        };
        return Column(10, header, scroller);
    }

    public static WrapPanel Grid(IEnumerable<UIElement> cards)
    {
        var panel = new WrapPanel();
        foreach (var card in cards) panel.Children.Add(card);
        return panel;
    }

    public static UIElement Badge(string text) => new Border
    {
        Background = (Brush)Application.Current.Resources["AccentFillColorDefaultBrush"],
        CornerRadius = new CornerRadius(4),
        Padding = new Thickness(5, 0, 5, 1),
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock { Text = text, FontSize = 11, FontWeight = FontWeights.Bold, Foreground = (Brush)Application.Current.Resources["TextOnAccentFillColorPrimaryBrush"] },
    };
}
