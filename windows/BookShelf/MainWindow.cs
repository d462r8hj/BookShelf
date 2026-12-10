using System.Globalization;
using System.Text.Json.Nodes;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace BookShelf;

public sealed class MainWindow : Window
{
    private readonly Grid root = new();
    private readonly NavigationView nav;
    private readonly ContentControl content = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };
    private readonly InfoBar info = new() { IsOpen = false, Margin = new Thickness(24), VerticalAlignment = VerticalAlignment.Bottom, HorizontalAlignment = HorizontalAlignment.Center, MaxWidth = 640 };
    private readonly Dictionary<string, Func<UIElement>> pages = new();
    private readonly Stack<(string Title, Func<UIElement> Build)> catalogStack = new();
    private int libraryFilter;
    private string searchQuery = "";
    private int searchGeneration;
    private string current = "home";

    public MainWindow()
    {
        var data = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "BookShelf");
        var language = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName;
        Native.Init(Path.Combine(data, "data"), Path.Combine(data, "cache"), Environment.MachineName, language);
        L.Load();

        Title = L.T("app_name");
        SystemBackdrop = new MicaBackdrop { Kind = MicaKind.Base };
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "app.ico"));
        AppWindow.Resize(new SizeInt32(1280, 900));

        nav = new NavigationView
        {
            PaneDisplayMode = NavigationViewPaneDisplayMode.Top,
            IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
            IsSettingsVisible = true,
            Content = content,
        };
        AddItem("home", L.T("tab_reading_now"), "");
        AddItem("library", L.T("tab_library"), "");
        AddItem("catalogs", L.T("tab_catalogs"), "");
        AddItem("search", L.T("tab_search"), "");
        nav.SelectionChanged += (_, args) =>
        {
            var tag = args.IsSettingsSelected ? "settings" : (args.SelectedItem as NavigationViewItem)?.Tag as string ?? "home";
            Show(tag);
        };
        var refresh = new NavigationViewItem { Content = L.T("refresh"), Icon = new FontIcon { Glyph = "" }, SelectsOnInvoked = false };
        refresh.Tapped += (_, _) => Show(current);
        nav.FooterMenuItems.Add(refresh);

        pages["home"] = HomePage;
        pages["library"] = LibraryPage;
        pages["catalogs"] = CatalogsPage;
        pages["search"] = SearchPage;
        pages["settings"] = SettingsPage;

        root.Children.Add(nav);
        root.Children.Add(info);
        Content = root;
        nav.SelectedItem = nav.MenuItems[0];
        // For tests: open another tab at start.
        if (Environment.GetEnvironmentVariable("BOOKSHELF_PAGE") is string page) nav.Loaded += (_, _) => Select(page);
    }

    private void AddItem(string tag, string title, string glyph) =>
        nav.MenuItems.Add(new NavigationViewItem { Content = title, Tag = tag, Icon = new FontIcon { Glyph = glyph } });

    private void Show(string tag)
    {
        current = tag;
        content.Content = pages[tag]();
    }

    private void Select(string tag)
    {
        if (tag == "settings")
        {
            nav.SelectedItem = nav.SettingsItem;
            return;
        }
        nav.SelectedItem = nav.MenuItems.OfType<NavigationViewItem>().First(i => (string)i.Tag == tag);
    }

    private void Toast(string message, InfoBarSeverity severity = InfoBarSeverity.Informational)
    {
        info.Message = message;
        info.Severity = severity;
        info.IsOpen = true;
        var timer = DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromSeconds(4);
        timer.IsRepeating = false;
        timer.Tick += (_, _) => info.IsOpen = false;
        timer.Start();
    }

    private static string ErrorText(Exception error) => error is CoreException c ? c.Message : error.Message;

    private static string LabelText(JsonNode? label, string title = "") => label?.GetValue<string>() switch
    {
        "ContinueReading" => L.T("label_continue_reading"),
        "OnDeck" => L.T("label_on_deck"),
        "RecentlyAdded" => L.T("label_recently_added"),
        "Discover" => L.T("label_discover"),
        "Series" => L.T("label_series"),
        "Books" => L.T("label_books"),
        "AllBooksIn" => L.T("label_all_books_in", title),
        "Collections" => L.T("label_collections"),
        "ReadingLists" => L.T("label_reading_lists"),
        _ => title,
    };

    private static string RefTitle(JsonNode reference) =>
        reference["label"] is JsonNode label ? LabelText(label, reference.S("title")) : reference.S("title");

    private static string ServerName(JsonNode server)
    {
        var name = server.S("name");
        return string.IsNullOrWhiteSpace(name) ? new Uri(server.S("baseUrl")).Host : name;
    }

    // MARK: Cards

    private UIElement BookCard(JsonNode book, string? caption = null, string? badge = null)
    {
        var column = Ui.Column(6, Ui.Cover(book, 132));
        column.Width = 140;
        column.Children.Add(Ui.Text(book.S("title"), 13, bold: true));
        var line = Ui.Row(6);
        if (badge != null) line.Children.Add(Ui.Badge(badge));
        line.Children.Add(Ui.Text(caption ?? book.A("authors").FirstOrDefault()?.GetValue<string>() ?? "", 12, opacity: 0.65));
        column.Children.Add(line);
        var button = new Button { Content = column, Background = new SolidColorBrush(Microsoft.UI.Colors.Transparent), BorderThickness = new Thickness(0), Padding = new Thickness(4), VerticalAlignment = VerticalAlignment.Top };
        var copy = book.Copy();
        button.Click += (_, _) => ShowBook(copy);
        return button;
    }

    private UIElement EntryCard(JsonNode entry)
    {
        var finished = entry.B("finished");
        var started = entry.B("started");
        string? badge = finished ? L.T("badge_read") : (!started && entry["lastOpened"] == null ? L.T("badge_new") : null);
        string? caption = started ? L.T("percent_read", (int)Math.Round(entry.D("progress") * 100)) : null;
        return BookCard(entry["book"]!, caption, badge);
    }

    // MARK: Reading Now

    private UIElement HomePage()
    {
        var column = Ui.Column(28);
        var servers = Native.CallSync("servers").Items().ToList();
        if (servers.Count == 0)
        {
            var welcome = (StackPanel)Ui.Empty(L.T("welcome_title"), L.T("welcome_message"), "");
            var add = Ui.Accent(L.T("add_server"), () => { Select("settings"); EditServer(null); });
            add.HorizontalAlignment = HorizontalAlignment.Center;
            welcome.Children.Add(add);
            column.Children.Add(welcome);
            return Ui.Scroll(column);
        }
        var reading = Native.CallSync("readingNow").Items().ToList();
        if (reading.Count > 0)
        {
            column.Children.Add(Ui.Shelf(L.T("label_continue_reading"), reading.Select(EntryCard)));
        }
        var spinner = Ui.Spinner();
        column.Children.Add(spinner);
        LoadHome(column, spinner);
        return Ui.Scroll(column);
    }

    private async void LoadHome(StackPanel column, UIElement spinner)
    {
        try
        {
            var servers = await Native.Call("home");
            column.Children.Remove(spinner);
            foreach (var entry in servers.Items())
            {
                var server = entry["server"]!;
                var name = ServerName(server);
                if (entry["error"] is JsonNode)
                {
                    column.Children.Add(new InfoBar { IsOpen = true, IsClosable = false, Severity = InfoBarSeverity.Warning, Title = name, Message = L.T("offline") });
                    continue;
                }
                foreach (var shelf in entry.A("shelves"))
                {
                    var books = shelf.A("books").ToList();
                    if (books.Count == 0) continue;
                    var title = L.T("shelf_on_server", LabelText(shelf["label"]), name);
                    Action? more = null;
                    if (shelf["more"] is JsonNode reference)
                    {
                        var r = reference.Copy();
                        var serverId = server.S("id");
                        more = () => OpenCatalog(serverId, r);
                    }
                    column.Children.Add(Ui.Shelf(title, books.Select(b => BookCard(b)), more));
                }
            }
        }
        catch (Exception error)
        {
            column.Children.Remove(spinner);
            Toast(ErrorText(error), InfoBarSeverity.Error);
        }
    }

    // MARK: Library

    private UIElement LibraryPage()
    {
        var filter = new ComboBox { ItemsSource = new[] { L.T("filter_all"), L.T("filter_started"), L.T("filter_finished"), L.T("filter_downloaded") }, SelectedIndex = libraryFilter, HorizontalAlignment = HorizontalAlignment.Right };
        filter.SelectionChanged += (_, _) =>
        {
            libraryFilter = filter.SelectedIndex;
            Show("library");
        };
        var downloaded = Native.CallSync("downloadedIds").Items().Select(n => n.GetValue<string>()).ToHashSet();
        var entries = Native.CallSync("entries").Items()
            .Where(e => libraryFilter switch
            {
                1 => e.B("started") && !e.B("finished"),
                2 => e.B("finished"),
                3 => downloaded.Contains(e["book"].S("id")),
                _ => true,
            })
            .OrderByDescending(e => e["lastOpened"] is JsonNode ? e.D("lastOpened") : e.D("addedAt"))
            .ToList();
        var column = Ui.Column(18, filter);
        if (entries.Count == 0)
        {
            column.Children.Add(Ui.Empty(L.T("no_books_yet"), L.T("library_empty")));
        }
        else
        {
            column.Children.Add(Ui.Title(L.Plural("book_count", entries.Count)));
            column.Children.Add(Ui.Grid(entries.Select(EntryCard)));
        }
        return Ui.Scroll(column);
    }

    // MARK: Catalogs

    private UIElement CatalogsPage()
    {
        if (catalogStack.Count > 0) return CatalogFrame();
        var column = Ui.Column(8);
        var servers = Native.CallSync("servers").Items().ToList();
        if (servers.Count == 0)
        {
            column.Children.Add(Ui.Empty(L.T("no_server"), L.T("no_server_message")));
        }
        foreach (var server in servers)
        {
            var id = server.S("id");
            column.Children.Add(ListRow(ServerName(server), server.S("baseUrl"), "", () => OpenCatalog(id, null)));
        }
        return Ui.Scroll(column);
    }

    private static Button ListRow(string title, string subtitle, string glyph, Action action)
    {
        var grid = new Grid { ColumnSpacing = 14 };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var icon = new FontIcon { Glyph = glyph, FontSize = 18 };
        var texts = Ui.Column(2, Ui.Text(title, 14));
        if (!string.IsNullOrEmpty(subtitle)) texts.Children.Add(Ui.Text(subtitle, 12, opacity: 0.6));
        var chevron = new FontIcon { Glyph = "", FontSize = 12, Opacity = 0.6 };
        Grid.SetColumn(texts, 1);
        Grid.SetColumn(chevron, 2);
        grid.Children.Add(icon);
        grid.Children.Add(texts);
        grid.Children.Add(chevron);
        var button = new Button { Content = grid, HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch, Padding = new Thickness(16, 12, 16, 12) };
        button.Click += (_, _) => action();
        return button;
    }

    private void OpenCatalog(string serverId, JsonNode? reference)
    {
        var title = reference != null ? RefTitle(reference) : ServerName(Native.CallSync("servers").Items().First(s => s.S("id") == serverId));
        catalogStack.Push((title, () => CatalogContent(serverId, reference)));
        if (current != "catalogs") Select("catalogs"); else Show("catalogs");
    }

    private UIElement CatalogFrame()
    {
        var (title, build) = catalogStack.Peek();
        var back = new Button { Content = new FontIcon { Glyph = "", FontSize = 14 } };
        back.Click += (_, _) =>
        {
            catalogStack.Pop();
            Show("catalogs");
        };
        var header = Ui.Row(12, back, Ui.Title(title));
        var grid = new Grid();
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        header.Margin = new Thickness(28, 12, 28, 0);
        grid.Children.Add(header);
        var body = build();
        Grid.SetRow((FrameworkElement)body, 1);
        grid.Children.Add(body);
        return grid;
    }

    private UIElement CatalogContent(string serverId, JsonNode? reference)
    {
        var column = Ui.Column(18);
        LoadCatalog(column, serverId, reference, null);
        return Ui.Scroll(column);
    }

    private async void LoadCatalog(StackPanel column, string serverId, JsonNode? reference, WrapPanel? grid)
    {
        var spinner = Ui.Spinner();
        column.Children.Add(spinner);
        try
        {
            var page = await Native.Call("catalog", new { serverId, @ref = reference });
            column.Children.Remove(spinner);
            foreach (var folder in page.A("folders"))
            {
                var r = folder["reference"]!.Copy();
                var subtitle = folder["subtitleLabel"] is JsonNode sl ? LabelText(sl) : folder.OS("subtitle") ?? (folder["bookCount"] is JsonNode n ? L.Plural("book_count", n.GetValue<long>()) : "");
                column.Children.Add(ListRow(RefTitle(r), subtitle, "", () => OpenCatalog(r.S("serverId"), r)));
            }
            if (grid == null)
            {
                grid = Ui.Grid([]);
                column.Children.Add(grid);
            }
            foreach (var book in page.A("books")) grid.Children.Add(BookCard(book));
            if (!page.A("folders").Any() && grid.Children.Count == 0)
            {
                column.Children.Add(Ui.Empty(L.T("nothing_here"), ""));
            }
            if (page?["next"] is JsonNode next)
            {
                var n = next.Copy();
                Button? more = null;
                more = Ui.Plain(L.T("load_more"), () =>
                {
                    column.Children.Remove(more);
                    LoadCatalog(column, n.S("serverId"), n, grid);
                });
                more.HorizontalAlignment = HorizontalAlignment.Center;
                column.Children.Add(more);
            }
        }
        catch (Exception error)
        {
            column.Children.Remove(spinner);
            var failed = (StackPanel)Ui.Empty(L.T("loading_failed"), ErrorText(error), "");
            var retry = Ui.Plain(L.T("try_again"), () =>
            {
                column.Children.Clear();
                LoadCatalog(column, serverId, reference, null);
            });
            retry.HorizontalAlignment = HorizontalAlignment.Center;
            failed.Children.Add(retry);
            column.Children.Add(failed);
        }
    }

    // MARK: Search

    private UIElement SearchPage()
    {
        var box = new AutoSuggestBox { PlaceholderText = L.T("search_hint"), QueryIcon = new SymbolIcon(Symbol.Find), Text = searchQuery, MaxWidth = 640 };
        var results = Ui.Column(18);
        box.TextChanged += (_, _) =>
        {
            searchQuery = box.Text;
            RunSearch(results);
        };
        RunSearch(results);
        var column = Ui.Column(18, box, results);
        return Ui.Scroll(column);
    }

    private async void RunSearch(StackPanel results)
    {
        var generation = ++searchGeneration;
        results.Children.Clear();
        var query = searchQuery.Trim();
        if (query.Length == 0)
        {
            results.Children.Add(Ui.Empty(L.T("tab_search"), L.T("search_empty"), ""));
            return;
        }
        var local = Native.CallSync("searchLibrary", new { query }).Items().ToList();
        if (local.Count > 0)
        {
            results.Children.Add(Ui.Title(L.T("in_your_library")));
            results.Children.Add(Ui.Grid(local.Select(EntryCard)));
        }
        var spinner = Ui.Spinner();
        results.Children.Add(spinner);
        await Task.Delay(350);
        if (generation != searchGeneration) return;
        try
        {
            var servers = await Native.Call("search", new { query });
            if (generation != searchGeneration) return;
            results.Children.Remove(spinner);
            var any = local.Count > 0;
            foreach (var entry in servers.Items())
            {
                var books = entry.A("books").ToList();
                if (books.Count == 0) continue;
                any = true;
                results.Children.Add(Ui.Title(ServerName(entry["server"]!)));
                results.Children.Add(Ui.Grid(books.Select(b => BookCard(b))));
            }
            if (!any) results.Children.Add(Ui.Empty(L.T("no_results"), "", ""));
        }
        catch (Exception error)
        {
            results.Children.Remove(spinner);
            Toast(ErrorText(error), InfoBarSeverity.Error);
        }
    }

    // MARK: Book details

    private ContentDialog? bookDialog;

    private async void ShowBook(JsonNode book)
    {
        var body = Ui.Column(16);
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Content = new ScrollViewer { Content = body, MaxHeight = 720, Padding = new Thickness(0, 0, 12, 0) },
            CloseButtonText = L.T("close"),
            DefaultButton = ContentDialogButton.Close,
        };
        dialog.Resources["ContentDialogMaxWidth"] = 760.0;
        bookDialog = dialog;
        var timer = DispatcherQueue.CreateTimer();
        timer.Interval = TimeSpan.FromMilliseconds(400);
        var state = new BookState { Book = book };
        timer.Tick += (_, _) => FillBook(body, state, fromTimer: true);
        timer.Start();
        FillBook(body, state);
        RefreshBook(body, state);
        await dialog.ShowAsync();
        timer.Stop();
        bookDialog = null;
        Show(current);
    }

    private sealed class BookState
    {
        public required JsonNode Book;
        public bool WasDownloading;
        public int Signature;
    }

    private async void RefreshBook(StackPanel body, BookState state)
    {
        try
        {
            var fresh = await Native.Call("refresh", new { book = state.Book });
            if (fresh != null)
            {
                state.Book = fresh;
                state.Signature = 0;
                FillBook(body, state);
            }
        }
        catch
        {
            // Offline: keep what we have.
        }
    }

    private void FillBook(StackPanel body, BookState state, bool fromTimer = false)
    {
        var book = state.Book;
        var id = book.S("id");
        var progressMap = Native.CallSync("downloadProgress")?.AsObject();
        var downloading = progressMap?[id] is JsonNode p ? p.GetValue<double>() : (double?)null;
        if (fromTimer)
        {
            if (downloading == null && !state.WasDownloading) return;
            if (downloading != null && body.Tag is ProgressBar bar)
            {
                bar.IsIndeterminate = downloading < 0;
                bar.Value = Math.Max(0, downloading.Value * 100);
                return;
            }
        }
        state.WasDownloading = downloading != null;
        var entry = Native.CallSync("entry", new { id });
        var local = Native.CallSync("isLocal", new { book })?.GetValue<bool>() ?? false;
        body.Children.Clear();
        body.Tag = null;

        var info = Ui.Column(6);
        var titleText = Ui.Text(book.S("title"), 26, bold: true, wrap: true);
        info.Children.Add(titleText);
        var authors = string.Join(", ", book.A("authors").Select(a => a.GetValue<string>()));
        if (authors.Length > 0) info.Children.Add(Ui.Text(authors, 15, wrap: true));
        if (book.OS("series") is string series)
        {
            var line = book.OS("seriesIndex") is string index ? L.T("series_line", series, index) : series;
            info.Children.Add(Ui.Text(line, 13, opacity: 0.65, wrap: true));
        }
        if (entry != null)
        {
            var finished = entry.B("finished");
            info.Children.Add(Ui.Text(finished ? L.T("filter_finished") : L.T("percent_read", (int)Math.Round(entry.D("progress") * 100)), 13, opacity: 0.65));
            if (entry.B("started") && !finished)
            {
                info.Children.Add(new ProgressBar { Value = entry.D("progress") * 100, Width = 200, HorizontalAlignment = HorizontalAlignment.Left });
            }
        }
        info.VerticalAlignment = VerticalAlignment.Center;
        var top = new Grid { ColumnSpacing = 24 };
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        top.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        top.Children.Add(Ui.Cover(book, 170));
        Grid.SetColumn(info, 1);
        top.Children.Add(info);
        body.Children.Add(top);

        var actions = Ui.Row(10);
        if (downloading != null)
        {
            var bar = new ProgressBar { Width = 220, IsIndeterminate = downloading < 0, Value = Math.Max(0, downloading.Value * 100), VerticalAlignment = VerticalAlignment.Center };
            body.Tag = bar;
            actions.Children.Add(bar);
            actions.Children.Add(Ui.Plain(L.T("cancel_download"), () => Native.CallSync("cancelDownload", new { id })));
        }
        else if (local)
        {
            var label = entry?.B("finished") == true ? L.T("read_again") : L.T("open_file");
            actions.Children.Add(Ui.Accent(label, async () =>
            {
                try
                {
                    await Native.Call("open", new { book });
                    Toast(L.T("opened_externally"));
                }
                catch (Exception error)
                {
                    Toast(ErrorText(error), InfoBarSeverity.Error);
                }
                FillBook(body, state);
            }));
        }
        else if (book.A("links").Any())
        {
            actions.Children.Add(Ui.Accent(L.T("download"), async () =>
            {
                var task = Native.Call("download", new { book });
                await Task.Delay(150);
                FillBook(body, state);
                try
                {
                    await task;
                }
                catch (CoreException error) when (error.Message.Contains("cancelled"))
                {
                }
                catch (Exception error)
                {
                    Toast(ErrorText(error), InfoBarSeverity.Error);
                }
                FillBook(body, state);
            }));
        }
        else
        {
            actions.Children.Add(Ui.Text(L.T("error_no_file"), 13, opacity: 0.65));
        }

        var isFinished = entry?.B("finished") ?? book.B("serverFinished");
        actions.Children.Add(Ui.Plain(isFinished ? L.T("mark_unread") : L.T("mark_read"), async () =>
        {
            try
            {
                await Native.Call("setFinished", new { book, finished = !isFinished });
            }
            catch (Exception error)
            {
                Toast(ErrorText(error), InfoBarSeverity.Error);
            }
            FillBook(body, state);
        }));

        var menu = new MenuFlyout();
        void AddMenu(string text, Action action)
        {
            var item = new MenuFlyoutItem { Text = text };
            item.Click += (_, _) =>
            {
                action();
                FillBook(body, state);
            };
            menu.Items.Add(item);
        }
        if (local) AddMenu(L.T("remove_download"), () => Native.CallSync("removeDownload", new { id }));
        if (entry != null) AddMenu(L.T("remove_from_library"), () => Native.CallSync("removeFromLibrary", new { id }));
        else AddMenu(L.T("add_to_library"), () => Native.CallSync("addToLibrary", new { book }));
        actions.Children.Add(new Button { Content = new FontIcon { Glyph = "", FontSize = 14 }, Flyout = menu, CornerRadius = new CornerRadius(16) });
        body.Children.Add(actions);

        if (book.OS("summary") is string summary && summary.Trim().Length > 0)
        {
            body.Children.Add(Ui.Title(L.T("description")));
            body.Children.Add(new TextBlock { Text = summary, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true });
        }

        var details = Ui.Column(4);
        void Detail(string title, string? value)
        {
            if (string.IsNullOrWhiteSpace(value)) return;
            details.Children.Add(Ui.Column(0, Ui.Text(title, 12, opacity: 0.6), new TextBlock { Text = value, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true }));
        }
        Detail(L.T("format"), Native.CallSync("formatName", new { book })?.GetValue<string>());
        Detail(L.T("publisher"), book.OS("publisher"));
        Detail(L.T("published"), book.OS("published"));
        Detail(L.T("tags"), string.Join(", ", book.A("tags").Select(t => t.GetValue<string>())));
        var server = Native.CallSync("servers").Items().FirstOrDefault(s => s.S("id") == book.S("serverId"));
        Detail(L.T("server"), server != null ? ServerName(server) : null);
        body.Children.Add(details);
    }

    // MARK: Settings

    private UIElement SettingsPage()
    {
        var column = Ui.Column(12);
        column.Children.Add(Ui.Title(L.T("servers")));
        column.Children.Add(Ui.Text(L.T("servers_footer"), 13, opacity: 0.65, wrap: true));
        foreach (var server in Native.CallSync("servers").Items())
        {
            var kind = server.S("kind") switch { "komga" => L.T("kind_komga"), "calibreWeb" => L.T("kind_calibre"), _ => L.T("kind_opds") };
            var s = server.Copy();
            column.Children.Add(ListRow(ServerName(server), $"{kind} · {server.S("baseUrl")}", "", () => EditServer(s)));
        }
        var add = Ui.Plain(L.T("add_server"), () => EditServer(null));
        column.Children.Add(add);

        column.Children.Add(new Border { Height = 12 });
        column.Children.Add(Ui.Title(L.T("storage")));
        column.Children.Add(Ui.Text(L.T("storage_footer"), 13, opacity: 0.65, wrap: true));
        var size = (long)(Native.CallSync("downloadsSize")?.GetValue<double>() ?? 0);
        column.Children.Add(Ui.Text($"{L.T("downloaded_books")}: {FormatBytes(size)}"));
        var delete = Ui.Plain(L.T("delete_all_local"), DeleteAll);
        delete.Foreground = new SolidColorBrush(Microsoft.UI.Colors.Firebrick);
        column.Children.Add(delete);

        column.Children.Add(new Border { Height = 12 });
        column.Children.Add(Ui.Title(L.T("about")));
        var version = typeof(MainWindow).Assembly.GetName().Version;
        column.Children.Add(Ui.Text($"{L.T("version")}: {version?.ToString(3)}"));
        return Ui.Scroll(column);
    }

    private static string FormatBytes(long bytes)
    {
        string[] units = ["B", "KB", "MB", "GB"];
        double value = bytes;
        var unit = 0;
        while (value >= 1000 && unit < units.Length - 1)
        {
            value /= 1000;
            unit++;
        }
        return unit == 0 ? $"{bytes} B" : $"{value.ToString("0.#", CultureInfo.CurrentCulture)} {units[unit]}";
    }

    private async void DeleteAll()
    {
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = L.T("delete_all_local_question"),
            Content = new TextBlock { Text = L.T("delete_all_local_message"), TextWrapping = TextWrapping.Wrap },
            PrimaryButtonText = L.T("delete_all"),
            CloseButtonText = L.T("cancel"),
            DefaultButton = ContentDialogButton.Close,
        };
        if (await dialog.ShowAsync() != ContentDialogResult.Primary) return;
        try
        {
            var freed = (long)((await Native.Call("deleteAllLocalFiles"))?.GetValue<double>() ?? 0);
            Toast(L.T("deleted_bytes", FormatBytes(freed)), InfoBarSeverity.Success);
        }
        catch (Exception error)
        {
            Toast(ErrorText(error), InfoBarSeverity.Error);
        }
        Show("settings");
    }

    private async void EditServer(JsonNode? existing)
    {
        var kinds = new[] { "komga", "calibreWeb", "opds" };
        var kind = new ComboBox { Header = L.T("kind"), ItemsSource = new[] { L.T("kind_komga"), L.T("kind_calibre"), L.T("kind_opds") }, SelectedIndex = Math.Max(0, Array.IndexOf(kinds, existing.S("kind"))), HorizontalAlignment = HorizontalAlignment.Stretch };
        var name = new TextBox { Header = L.T("name_optional"), Text = existing.S("name") };
        var address = new TextBox { Header = L.T("address"), Text = existing.S("baseUrl"), PlaceholderText = "https://" };
        var username = new TextBox { Header = L.T("username"), Text = existing.S("username") };
        var apiKey = new ToggleSwitch { Header = L.T("use_api_key"), IsOn = existing.B("usesApiKey") };
        var id = existing?.S("id");
        var secret = new PasswordBox { Header = L.T("password"), Password = id != null ? Native.CallSync("secret", new { id })?.GetValue<string>() ?? "" : "" };
        var hint = Ui.Text("", 12, opacity: 0.65, wrap: true);
        var kosyncUrl = new TextBox { Header = L.T("address"), Text = existing.OS("kosyncUrl") ?? "" };
        var kosyncUser = new TextBox { Header = L.T("username"), Text = existing.OS("kosyncUser") ?? "" };
        var kosyncPass = new PasswordBox { Header = L.T("password"), Password = id != null ? Native.CallSync("kosyncSecret", new { id })?.GetValue<string>() ?? "" : "" };
        var kosync = new Expander
        {
            Header = L.T("kosync"),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            Content = Ui.Column(8, Ui.Text(L.T("kosync_hint"), 12, opacity: 0.65, wrap: true), kosyncUrl, kosyncUser, kosyncPass),
        };
        var error = new InfoBar { IsOpen = false, Severity = InfoBarSeverity.Error, IsClosable = false };
        void Update()
        {
            var komga = kind.SelectedIndex == 0;
            apiKey.Visibility = komga ? Visibility.Visible : Visibility.Collapsed;
            var key = komga && apiKey.IsOn;
            username.Visibility = key ? Visibility.Collapsed : Visibility.Visible;
            secret.Header = L.T(key ? "api_key" : "password");
            hint.Text = L.T(new[] { "hint_komga", "hint_calibre", "hint_opds" }[Math.Clamp(kind.SelectedIndex, 0, 2)]);
        }
        kind.SelectionChanged += (_, _) => Update();
        apiKey.Toggled += (_, _) => Update();
        Update();
        var form = Ui.Column(12, error, kind, name, address, hint, username, apiKey, secret, kosync);
        var dialog = new ContentDialog
        {
            XamlRoot = Content.XamlRoot,
            Title = L.T(existing != null ? "edit_server" : "add_server"),
            Content = new ScrollViewer { Content = form, MaxHeight = 620, Padding = new Thickness(0, 0, 12, 0) },
            PrimaryButtonText = L.T("save"),
            CloseButtonText = L.T("cancel"),
            DefaultButton = ContentDialogButton.Primary,
        };
        if (existing != null) dialog.SecondaryButtonText = L.T("remove");
        dialog.PrimaryButtonClick += async (d, args) =>
        {
            var deferral = args.GetDeferral();
            try
            {
                var url = Native.CallSync("normalizeUrl", new { url = address.Text })?.GetValue<string>();
                if (url == null)
                {
                    error.Message = L.T("invalid_address");
                    error.IsOpen = true;
                    args.Cancel = true;
                    return;
                }
                var komga = kind.SelectedIndex == 0;
                var usesKey = komga && apiKey.IsOn;
                string? kosyncAddress = kosyncUrl.Text.Trim().Length > 0 ? Native.CallSync("normalizeUrl", new { url = kosyncUrl.Text })?.GetValue<string>() : null;
                var server = new
                {
                    id = id ?? Native.CallSync("newServerId")!.GetValue<string>(),
                    kind = kinds[Math.Clamp(kind.SelectedIndex, 0, 2)],
                    name = name.Text.Trim(),
                    baseUrl = url,
                    username = usesKey ? "" : username.Text.Trim(),
                    usesApiKey = usesKey,
                    kosyncUrl = kosyncAddress,
                    kosyncUser = kosyncUser.Text.Trim().Length > 0 ? kosyncUser.Text.Trim() : null,
                };
                d.IsPrimaryButtonEnabled = false;
                await Native.Call("saveServer", new { server, secret = secret.Password, kosync = kosyncPass.Password.Length > 0 ? kosyncPass.Password : null });
            }
            catch (Exception e)
            {
                error.Message = L.T("connection_failed", ErrorText(e));
                error.IsOpen = true;
                args.Cancel = true;
            }
            finally
            {
                d.IsPrimaryButtonEnabled = true;
                deferral.Complete();
            }
        };
        var result = await dialog.ShowAsync();
        if (result == ContentDialogResult.Secondary && id != null)
        {
            var confirm = new ContentDialog
            {
                XamlRoot = Content.XamlRoot,
                Title = L.T("remove_server_question"),
                Content = new TextBlock { Text = L.T("remove_server_message"), TextWrapping = TextWrapping.Wrap },
                PrimaryButtonText = L.T("remove"),
                CloseButtonText = L.T("cancel"),
                DefaultButton = ContentDialogButton.Close,
            };
            if (await confirm.ShowAsync() == ContentDialogResult.Primary)
            {
                try
                {
                    await Native.Call("removeServer", new { id });
                }
                catch (Exception e)
                {
                    Toast(ErrorText(e), InfoBarSeverity.Error);
                }
            }
        }
        catalogStack.Clear();
        Show(current);
    }
}
