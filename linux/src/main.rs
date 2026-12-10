//! BookShelf for Linux: GTK 4 and libadwaita on the shared Rust core.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use bookshelf_core::*;
use bookshelf_desktop::i18n::{plural, tr};
use bookshelf_desktop::{Desktop, EntryView, error_text, label_text, ref_title, views};
use gtk::{gdk, gio, glib};

const APP_ID: &str = "de.raphaelhenkel.BookShelf";

const CSS: &str = r#"
.cover { border-radius: 6px; box-shadow: 0 2px 6px alpha(black, 0.25); }
.cover-placeholder { border-radius: 6px; background: linear-gradient(160deg, #ffa83d, #f56612); color: white; padding: 10px; }
.cover-placeholder label { font-weight: bold; }
.book-card { padding: 4px; border-radius: 10px; }
.shelf-title { font-size: 1.35em; font-weight: 800; }
.big-title { font-size: 1.7em; font-weight: 800; }
.caption-dim { opacity: 0.65; font-size: 0.9em; }
.badge { background: @accent_bg_color; color: @accent_fg_color; border-radius: 4px; padding: 0 5px; font-size: 0.75em; font-weight: bold; }
"#;

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build);
    app.run()
}

/// Runs `work` on a worker thread and hands its result to `done` on the main thread.
fn spawn<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    glib::spawn_future_local(async move {
        if let Ok(value) = gio::spawn_blocking(work).await {
            done(value);
        }
    });
}

struct App {
    desktop: Arc<Desktop>,
    stack: adw::ViewStack,
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    home: gtk::Box,
    library: gtk::Box,
    library_filter: Cell<u32>,
    catalogs: adw::NavigationView,
    search_entry: gtk::SearchEntry,
    search_results: gtk::Box,
    search_generation: Cell<u64>,
}

type AppRef = Rc<App>;

fn build(application: &adw::Application) {
    if let Some(window) = application.active_window() {
        window.present();
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let data = glib::user_data_dir().join("bookshelf");
    let cache = glib::user_cache_dir().join("bookshelf");
    let host = glib::host_name().to_string();
    let desktop = match Desktop::new(data, cache, &host) {
        Ok(desktop) => Arc::new(desktop),
        Err(error) => {
            eprintln!("BookShelf: {}", error_text(&error));
            std::process::exit(1);
        }
    };

    let stack = adw::ViewStack::new();
    let header = adw::HeaderBar::new();
    let switcher = adw::ViewSwitcher::builder()
        .stack(&stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    header.set_title_widget(Some(&switcher));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&stack));
    toolbar.set_content(Some(&toasts));
    let bottom = adw::ViewSwitcherBar::builder().stack(&stack).build();
    toolbar.add_bottom_bar(&bottom);

    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title(tr("app_name", &[]))
        .default_width(1120)
        .default_height(780)
        .content(&toolbar)
        .build();

    // Narrow windows move the tabs to the bottom.
    let breakpoint = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 620sp").expect("condition"),
    );
    breakpoint.add_setter(&switcher, "visible", Some(&false.to_value()));
    breakpoint.add_setter(&bottom, "reveal", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

    let page_box = || gtk::Box::new(gtk::Orientation::Vertical, 24);
    let home = page_box();
    let library = page_box();
    let search_results = page_box();
    let catalogs = adw::NavigationView::new();
    let search_entry = gtk::SearchEntry::builder()
        .placeholder_text(tr("search_hint", &[]))
        .hexpand(true)
        .build();

    let app = Rc::new(App {
        desktop,
        stack: stack.clone(),
        window: window.clone(),
        toasts,
        home: home.clone(),
        library: library.clone(),
        library_filter: Cell::new(0),
        catalogs: catalogs.clone(),
        search_entry: search_entry.clone(),
        search_results: search_results.clone(),
        search_generation: Cell::new(0),
    });

    stack.add_titled_with_icon(
        &scrolled(&home),
        Some("home"),
        &tr("tab_reading_now", &[]),
        "view-reveal-symbolic",
    );
    stack.add_titled_with_icon(
        &library_page(&app),
        Some("library"),
        &tr("tab_library", &[]),
        "view-grid-symbolic",
    );
    stack.add_titled_with_icon(
        &catalogs,
        Some("catalogs"),
        &tr("tab_catalogs", &[]),
        "view-list-bullet-symbolic",
    );
    stack.add_titled_with_icon(
        &search_page(&app),
        Some("search"),
        &tr("tab_search", &[]),
        "system-search-symbolic",
    );

    let refresh = gtk::Button::from_icon_name("view-refresh-symbolic");
    refresh.set_tooltip_text(Some(&tr("refresh", &[])));
    let a = app.clone();
    refresh.connect_clicked(move |_| reload(&a));
    header.pack_start(&refresh);

    let settings = gtk::Button::from_icon_name("emblem-system-symbolic");
    settings.set_tooltip_text(Some(&tr("settings", &[])));
    let a = app.clone();
    settings.connect_clicked(move |_| show_settings(&a));
    header.pack_end(&settings);

    reload(&app);
    window.present();
}

fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let clamp = adw::Clamp::builder()
        .maximum_size(1400)
        .child(child)
        .build();
    child.as_ref().set_margin_top(18);
    child.as_ref().set_margin_bottom(24);
    child.as_ref().set_margin_start(18);
    child.as_ref().set_margin_end(18);
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&clamp)
        .build()
}

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn toast(app: &AppRef, text: &str) {
    app.toasts.add_toast(adw::Toast::new(text));
}

fn reload(app: &AppRef) {
    load_home(app);
    load_library(app);
    load_catalog_root(app);
    run_search(app);
}

fn spinner() -> gtk::Widget {
    let spinner = adw::Spinner::builder()
        .width_request(32)
        .height_request(32)
        .halign(gtk::Align::Center)
        .build();
    spinner.set_margin_top(48);
    spinner.upcast()
}

fn status(title: &str, description: &str, icon: &str) -> adw::StatusPage {
    adw::StatusPage::builder()
        .title(title)
        .description(description)
        .icon_name(icon)
        .vexpand(true)
        .build()
}

// MARK: Covers and cards

fn cover(app: &AppRef, book: &Book, width: i32) -> gtk::Widget {
    let height = width * 3 / 2;
    let overlay = gtk::Overlay::new();
    overlay.set_size_request(width, height);
    overlay.set_halign(gtk::Align::Center);
    overlay.set_valign(gtk::Align::End);

    let placeholder = gtk::Box::new(gtk::Orientation::Vertical, 4);
    placeholder.add_css_class("cover-placeholder");
    placeholder.set_size_request(width, height);
    let title = gtk::Label::builder()
        .label(&book.title)
        .wrap(true)
        .max_width_chars(12)
        .lines(5)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .justify(gtk::Justification::Center)
        .vexpand(true)
        .build();
    placeholder.append(&title);
    overlay.set_child(Some(&placeholder));

    if book.cover_url.is_some() {
        let desktop = app.desktop.clone();
        let target = book.clone();
        let overlay_ref = overlay.clone();
        spawn(
            move || desktop.cover_path(&target),
            move |path| {
                let Some(path) = path else { return };
                let Ok(texture) = gdk::Texture::from_filename(&path) else {
                    return;
                };
                let picture = gtk::Picture::for_paintable(&texture);
                picture.set_content_fit(gtk::ContentFit::Cover);
                picture.set_size_request(width, height);
                picture.add_css_class("cover");
                picture.set_overflow(gtk::Overflow::Hidden);
                overlay_ref.set_child(Some(&picture));
            },
        );
    }
    // Clamp to the cover size so large images don't grow the card.
    let vertical = adw::Clamp::builder()
        .orientation(gtk::Orientation::Vertical)
        .maximum_size(height)
        .tightening_threshold(height)
        .child(&overlay)
        .build();
    adw::Clamp::builder()
        .maximum_size(width)
        .tightening_threshold(width)
        .child(&vertical)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::End)
        .build()
        .upcast()
}

fn card(app: &AppRef, book: &Book, caption: Option<String>, badge: Option<String>) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.set_width_request(140);
    column.append(&cover(app, book, 132));
    let title = gtk::Label::builder()
        .label(&book.title)
        .xalign(0.0)
        .max_width_chars(16)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    column.append(&title);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if let Some(badge) = badge {
        let label = gtk::Label::new(Some(&badge));
        label.add_css_class("badge");
        line.append(&label);
    }
    let caption = caption
        .or_else(|| book.authors.first().cloned())
        .unwrap_or_default();
    let sub = gtk::Label::builder()
        .label(&caption)
        .xalign(0.0)
        .max_width_chars(16)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    sub.add_css_class("caption-dim");
    line.append(&sub);
    column.append(&line);

    let button = gtk::Button::builder()
        .child(&column)
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .build();
    button.add_css_class("flat");
    button.add_css_class("book-card");
    let a = app.clone();
    let b = book.clone();
    button.connect_clicked(move |_| show_book(&a, b.clone()));
    button.upcast()
}

fn entry_card(app: &AppRef, view: &EntryView) -> gtk::Widget {
    let badge = if view.finished {
        Some(tr("badge_read", &[]))
    } else if !view.started && view.entry.last_opened.is_none() {
        Some(tr("badge_new", &[]))
    } else {
        None
    };
    let caption = view.started.then(|| {
        tr(
            "percent_read",
            &[&((view.progress * 100.0).round() as i64).to_string()],
        )
    });
    card(app, &view.entry.book, caption, badge)
}

fn shelf(title: &str, cards: Vec<gtk::Widget>, more: Option<gtk::Button>) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let label = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .build();
    label.add_css_class("shelf-title");
    head.append(&label);
    if let Some(more) = more {
        head.append(&more);
    }
    column.append(&head);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    for card in cards {
        row.append(&card);
    }
    let scroller = gtk::ScrolledWindow::builder()
        .vscrollbar_policy(gtk::PolicyType::Never)
        .child(&row)
        .min_content_height(270)
        .build();
    column.append(&scroller);
    column.upcast()
}

fn grid(cards: Vec<gtk::Widget>) -> gtk::FlowBox {
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(2)
        .max_children_per_line(12)
        .column_spacing(12)
        .row_spacing(18)
        .valign(gtk::Align::Start)
        .build();
    for card in cards {
        flow.append(&card);
    }
    flow
}

fn section_title(text: &str) -> gtk::Label {
    let label = gtk::Label::builder().label(text).xalign(0.0).build();
    label.add_css_class("shelf-title");
    label
}

// MARK: Reading Now

fn welcome(app: &AppRef) -> gtk::Widget {
    let page = status(
        &tr("welcome_title", &[]),
        &tr("welcome_message", &[]),
        "accessories-dictionary-symbolic",
    );
    let button = gtk::Button::builder()
        .label(tr("add_server", &[]))
        .halign(gtk::Align::Center)
        .build();
    button.add_css_class("pill");
    button.add_css_class("suggested-action");
    let a = app.clone();
    button.connect_clicked(move |_| edit_server(&a, None, None));
    page.set_child(Some(&button));
    page.upcast()
}

fn load_home(app: &AppRef) {
    clear(&app.home);
    if app.desktop.servers().is_empty() {
        app.home.append(&welcome(app));
        return;
    }
    let reading = views(app.desktop.reading_now());
    if !reading.is_empty() {
        let cards = reading.iter().map(|v| entry_card(app, v)).collect();
        app.home
            .append(&shelf(&tr("label_continue_reading", &[]), cards, None));
    }
    let loading = spinner();
    app.home.append(&loading);
    let desktop = app.desktop.clone();
    let a = app.clone();
    spawn(
        move || desktop.home(),
        move |servers| {
            a.home.remove(&loading);
            for server in servers {
                let name = server_display_name(&server.server);
                if let Some(error) = &server.error {
                    let row = adw::ActionRow::builder()
                        .title(&name)
                        .subtitle(error_text(error))
                        .build();
                    row.add_prefix(&gtk::Image::from_icon_name("network-offline-symbolic"));
                    let list = gtk::ListBox::new();
                    list.add_css_class("boxed-list");
                    list.append(&row);
                    a.home.append(&list);
                    continue;
                }
                for s in server.shelves {
                    if s.books.is_empty() {
                        continue;
                    }
                    let title = tr("shelf_on_server", &[&label_text(s.label, None), &name]);
                    let cards = s.books.iter().map(|b| card(&a, b, None, None)).collect();
                    let more = s.more.map(|reference| {
                        let button = gtk::Button::with_label(&tr("more", &[]));
                        button.add_css_class("flat");
                        let a2 = a.clone();
                        let server_id = server.server.id.clone();
                        button.connect_clicked(move |_| {
                            open_catalog(&a2, &server_id, Some(reference.clone()))
                        });
                        button
                    });
                    a.home.append(&shelf(&title, cards, more));
                }
            }
        },
    );
}

// MARK: Library

fn library_page(app: &AppRef) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    bar.set_margin_top(12);
    bar.set_margin_start(18);
    bar.set_margin_end(18);
    let filters = [
        tr("filter_all", &[]),
        tr("filter_started", &[]),
        tr("filter_finished", &[]),
        tr("filter_downloaded", &[]),
    ];
    let names: Vec<&str> = filters.iter().map(String::as_str).collect();
    let dropdown = gtk::DropDown::from_strings(&names);
    dropdown.set_halign(gtk::Align::End);
    dropdown.set_hexpand(true);
    let a = app.clone();
    dropdown.connect_selected_notify(move |d| {
        a.library_filter.set(d.selected());
        load_library(&a);
    });
    bar.append(&dropdown);
    column.append(&bar);
    column.append(&scrolled(&app.library));
    column.upcast()
}

fn load_library(app: &AppRef) {
    clear(&app.library);
    let downloaded = app.desktop.library().downloaded_ids();
    let mut entries = views(app.desktop.library().entries());
    entries.retain(|v| match app.library_filter.get() {
        1 => v.started && !v.finished,
        2 => v.finished,
        3 => downloaded.contains(&v.entry.book.id),
        _ => true,
    });
    entries.sort_by_key(|v| std::cmp::Reverse(v.entry.last_opened.unwrap_or(v.entry.added_at)));
    if entries.is_empty() {
        app.library.append(&status(
            &tr("no_books_yet", &[]),
            &tr("library_empty", &[]),
            "view-grid-symbolic",
        ));
        return;
    }
    app.library
        .append(&section_title(&plural("book_count", entries.len() as i64)));
    app.library
        .append(&grid(entries.iter().map(|v| entry_card(app, v)).collect()));
}

// MARK: Catalogs

fn load_catalog_root(app: &AppRef) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let servers = app.desktop.servers();
    if servers.is_empty() {
        column.append(&status(
            &tr("no_server", &[]),
            &tr("no_server_message", &[]),
            "network-server-symbolic",
        ));
    } else {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .build();
        list.add_css_class("boxed-list");
        for server in servers {
            let row = adw::ActionRow::builder()
                .title(server_display_name(&server))
                .subtitle(&server.base_url)
                .activatable(true)
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("network-server-symbolic"));
            row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
            let a = app.clone();
            row.connect_activated(move |_| open_catalog(&a, &server.id, None));
            list.append(&row);
        }
        column.append(&list);
    }
    let page = adw::NavigationPage::builder()
        .title(tr("tab_catalogs", &[]))
        .tag("root")
        .child(&scrolled(&column))
        .build();
    app.catalogs.replace(&[page]);
}

fn open_catalog(app: &AppRef, server_id: &str, reference: Option<CatalogRef>) {
    let title = reference
        .as_ref()
        .map(ref_title)
        .or_else(|| {
            app.desktop
                .servers()
                .into_iter()
                .find(|s| s.id == server_id)
                .map(|s| server_display_name(&s))
        })
        .unwrap_or_default();
    let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let page = adw::NavigationPage::builder()
        .title(&title)
        .child(&scrolled(&column))
        .build();
    app.catalogs.push(&page);
    // Switch to the Catalogs tab when opened from elsewhere.
    app.stack.set_visible_child_name("catalogs");
    load_catalog_page(app, server_id.to_string(), reference, column, None);
}

fn load_catalog_page(
    app: &AppRef,
    server_id: String,
    reference: Option<CatalogRef>,
    column: gtk::Box,
    books_grid: Option<gtk::FlowBox>,
) {
    let loading = spinner();
    column.append(&loading);
    let desktop = app.desktop.clone();
    let a = app.clone();
    let sid = server_id.clone();
    let retry_ref = reference.clone();
    spawn(
        move || desktop.catalog(&sid, reference),
        move |result| {
            column.remove(&loading);
            let page = match result {
                Ok(page) => page,
                Err(error) => {
                    let failed = status(
                        &tr("loading_failed", &[]),
                        &error_text(&error),
                        "dialog-warning-symbolic",
                    );
                    let retry = gtk::Button::builder()
                        .label(tr("try_again", &[]))
                        .halign(gtk::Align::Center)
                        .build();
                    retry.add_css_class("pill");
                    let (a2, c2, f2) = (a.clone(), column.clone(), failed.clone());
                    retry.connect_clicked(move |_| {
                        c2.remove(&f2);
                        load_catalog_page(
                            &a2,
                            server_id.clone(),
                            retry_ref.clone(),
                            c2.clone(),
                            None,
                        );
                    });
                    failed.set_child(Some(&retry));
                    column.append(&failed);
                    return;
                }
            };
            if !page.folders.is_empty() {
                let list = gtk::ListBox::builder()
                    .selection_mode(gtk::SelectionMode::None)
                    .build();
                list.add_css_class("boxed-list");
                for folder in &page.folders {
                    let subtitle = folder
                        .subtitle_label
                        .map(|l| label_text(l, None))
                        .or(folder.subtitle.clone())
                        .or(folder.book_count.map(|n| plural("book_count", n as i64)))
                        .unwrap_or_default();
                    let row = adw::ActionRow::builder()
                        .title(ref_title(&folder.reference))
                        .subtitle(subtitle)
                        .activatable(true)
                        .build();
                    row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
                    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                    let a2 = a.clone();
                    let reference = folder.reference.clone();
                    row.connect_activated(move |_| {
                        open_catalog(&a2, &reference.server_id, Some(reference.clone()))
                    });
                    list.append(&row);
                }
                column.append(&list);
            }
            let flow = books_grid.clone().unwrap_or_else(|| {
                let flow = grid(vec![]);
                column.append(&flow);
                flow
            });
            for book in &page.books {
                flow.append(&card(&a, book, None, None));
            }
            if page.folders.is_empty() && page.books.is_empty() && books_grid.is_none() {
                column.append(&status(
                    &tr("nothing_here", &[]),
                    "",
                    "folder-open-symbolic",
                ));
            }
            if let Some(next) = page.next {
                let more = gtk::Button::builder()
                    .label(tr("load_more", &[]))
                    .halign(gtk::Align::Center)
                    .build();
                more.add_css_class("pill");
                let (a2, c2) = (a.clone(), column.clone());
                more.connect_clicked(move |button| {
                    c2.remove(button);
                    load_catalog_page(
                        &a2,
                        next.server_id.clone(),
                        Some(next.clone()),
                        c2.clone(),
                        Some(flow.clone()),
                    );
                });
                column.append(&more);
            }
        },
    );
}

// MARK: Search

fn search_page(app: &AppRef) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let clamp = adw::Clamp::builder()
        .maximum_size(640)
        .child(&app.search_entry)
        .build();
    clamp.set_margin_top(12);
    clamp.set_margin_start(18);
    clamp.set_margin_end(18);
    column.append(&clamp);
    column.append(&scrolled(&app.search_results));
    let a = app.clone();
    app.search_entry.connect_activate(move |_| run_search(&a));
    let a = app.clone();
    app.search_entry
        .connect_search_changed(move |_| run_search(&a));
    run_search(app);
    column.upcast()
}

fn run_search(app: &AppRef) {
    let generation = app.search_generation.get() + 1;
    app.search_generation.set(generation);
    clear(&app.search_results);
    let query = app.search_entry.text().trim().to_string();
    if query.is_empty() {
        app.search_results.append(&status(
            &tr("tab_search", &[]),
            &tr("search_empty", &[]),
            "system-search-symbolic",
        ));
        return;
    }
    let local = views(app.desktop.search_library(&query));
    if !local.is_empty() {
        app.search_results
            .append(&section_title(&tr("in_your_library", &[])));
        app.search_results
            .append(&grid(local.iter().map(|v| entry_card(app, v)).collect()));
    }
    let loading = spinner();
    app.search_results.append(&loading);
    let desktop = app.desktop.clone();
    let a = app.clone();
    let had_local = !local.is_empty();
    // Debounce typing a little.
    glib::timeout_add_local_once(Duration::from_millis(350), move || {
        if a.search_generation.get() != generation {
            return;
        }
        spawn(
            move || desktop.search(&query),
            move |results| {
                if a.search_generation.get() != generation {
                    return;
                }
                a.search_results.remove(&loading);
                let mut any = had_local;
                for server in results {
                    let name = server_display_name(&server.server);
                    if let Some(error) = server.error {
                        let label = gtk::Label::builder()
                            .label(format!("{name}: {}", error_text(&error)))
                            .xalign(0.0)
                            .wrap(true)
                            .build();
                        label.add_css_class("caption-dim");
                        a.search_results.append(&label);
                        continue;
                    }
                    if server.books.is_empty() {
                        continue;
                    }
                    any = true;
                    a.search_results.append(&section_title(&name));
                    a.search_results.append(&grid(
                        server
                            .books
                            .iter()
                            .map(|b| card(&a, b, None, None))
                            .collect(),
                    ));
                }
                if !any {
                    a.search_results.append(&status(
                        &tr("no_results", &[]),
                        "",
                        "system-search-symbolic",
                    ));
                }
            },
        );
    });
}

// MARK: Book details

fn show_book(app: &AppRef, book: Book) {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 18);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&scrolled(&body)));
    let dialog = adw::Dialog::builder()
        .content_width(620)
        .content_height(760)
        .child(&toolbar)
        .build();
    let current = Rc::new(RefCell::new(book.clone()));
    fill_book(app, &body, &current);
    dialog.present(Some(&app.window));

    // Fresh details and the server's reading position.
    let desktop = app.desktop.clone();
    let (a, b, c) = (app.clone(), body.clone(), current.clone());
    spawn(
        move || desktop.refresh(book),
        move |fresh| {
            *c.borrow_mut() = fresh;
            fill_book(&a, &b, &c);
        },
    );
}

fn fill_book(app: &AppRef, body: &gtk::Box, current: &Rc<RefCell<Book>>) {
    clear(body);
    let book = current.borrow().clone();
    let desktop = &app.desktop;
    let entry = desktop
        .library()
        .entry(book.id.clone())
        .map(EntryView::from);
    let local = desktop.library().local_file(book.clone()).is_some();
    let downloading = desktop.download_progress().get(&book.id).copied();

    let top = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    top.append(&cover(app, &book, 180));
    let info = gtk::Box::new(gtk::Orientation::Vertical, 8);
    info.set_valign(gtk::Align::Center);
    info.set_hexpand(true);
    let title = gtk::Label::builder()
        .label(&book.title)
        .xalign(0.0)
        .wrap(true)
        .build();
    title.add_css_class("big-title");
    info.append(&title);
    if !book.authors.is_empty() {
        info.append(
            &gtk::Label::builder()
                .label(book.authors.join(", "))
                .xalign(0.0)
                .wrap(true)
                .build(),
        );
    }
    if let Some(series) = &book.series {
        let text = match &book.series_index {
            Some(index) => tr("series_line", &[series, index]),
            None => series.clone(),
        };
        let label = gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .wrap(true)
            .build();
        label.add_css_class("caption-dim");
        info.append(&label);
    }
    if let Some(view) = &entry {
        let text = if view.finished {
            tr("filter_finished", &[])
        } else {
            tr(
                "percent_read",
                &[&((view.progress * 100.0).round() as i64).to_string()],
            )
        };
        let label = gtk::Label::builder().label(text).xalign(0.0).build();
        label.add_css_class("caption-dim");
        info.append(&label);
        if view.started && !view.finished {
            let bar = gtk::ProgressBar::builder().fraction(view.progress).build();
            info.append(&bar);
        }
    }
    top.append(&info);
    body.append(&top);

    // Actions
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let refill = {
        let (a, b, c) = (app.clone(), body.clone(), current.clone());
        Rc::new(move || {
            fill_book(&a, &b, &c);
            load_library(&a);
            load_home(&a);
        })
    };
    if let Some(fraction) = downloading {
        let bar = gtk::ProgressBar::builder()
            .hexpand(true)
            .valign(gtk::Align::Center)
            .show_text(true)
            .build();
        update_bar(&bar, fraction);
        actions.append(&bar);
        let cancel = gtk::Button::with_label(&tr("cancel_download", &[]));
        let (d, id) = (desktop.clone(), book.id.clone());
        cancel.connect_clicked(move |_| d.cancel_download(&id));
        actions.append(&cancel);
        let (d, id, r) = (desktop.clone(), book.id.clone(), refill.clone());
        glib::timeout_add_local(Duration::from_millis(300), move || {
            match d.download_progress().get(&id) {
                Some(f) => {
                    update_bar(&bar, *f);
                    glib::ControlFlow::Continue
                }
                None => {
                    r();
                    glib::ControlFlow::Break
                }
            }
        });
    } else if local {
        let open = gtk::Button::with_label(&tr(
            if entry.as_ref().is_some_and(|e| e.finished) {
                "read_again"
            } else {
                "open_file"
            },
            &[],
        ));
        open.add_css_class("suggested-action");
        open.add_css_class("pill");
        let (a, b, r) = (app.clone(), book.clone(), refill.clone());
        open.connect_clicked(move |_| {
            let (d, b2, a2, r2) = (a.desktop.clone(), b.clone(), a.clone(), r.clone());
            spawn(
                move || d.open(&b2),
                move |result| {
                    match result {
                        Ok(()) => toast(&a2, &tr("opened_externally", &[])),
                        Err(error) => toast(&a2, &error_text(&error)),
                    }
                    r2();
                },
            );
        });
        actions.append(&open);
    } else if book_is_readable(&book) || book_preferred_link(&book).is_some() {
        let download = gtk::Button::with_label(&tr("download", &[]));
        download.add_css_class("suggested-action");
        download.add_css_class("pill");
        let (a, b, r) = (app.clone(), book.clone(), refill.clone());
        download.connect_clicked(move |_| {
            let (d, b2, a2, r2) = (a.desktop.clone(), b.clone(), a.clone(), r.clone());
            spawn(
                move || d.download(&b2),
                move |result| {
                    if let Err(error) = result {
                        if !matches!(&error, CoreError::Io { detail } if detail == "cancelled") {
                            toast(&a2, &error_text(&error));
                        }
                    }
                    r2();
                },
            );
            // Let the download register before showing its progress.
            let r3 = r.clone();
            glib::timeout_add_local_once(Duration::from_millis(150), move || r3());
        });
        actions.append(&download);
    } else {
        let label = gtk::Label::new(Some(&tr("error_no_file", &[])));
        label.add_css_class("caption-dim");
        actions.append(&label);
    }

    let finished = entry
        .as_ref()
        .map(|e| e.finished)
        .unwrap_or(book.server_finished.unwrap_or(false));
    let mark =
        gtk::Button::with_label(&tr(if finished { "mark_unread" } else { "mark_read" }, &[]));
    mark.add_css_class("pill");
    let (a, b, r) = (app.clone(), book.clone(), refill.clone());
    mark.connect_clicked(move |_| {
        let (d, b2, a2, r2) = (a.desktop.clone(), b.clone(), a.clone(), r.clone());
        spawn(
            move || d.set_finished(b2, !finished),
            move |result| {
                if let Err(error) = result {
                    toast(&a2, &error_text(&error));
                }
                r2();
            },
        );
    });
    actions.append(&mark);

    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let popover = gtk::Popover::builder().child(&menu).build();
    let add_item = |label: &str, action: Box<dyn Fn()>| {
        let button = gtk::Button::with_label(label);
        button.add_css_class("flat");
        let p = popover.clone();
        button.connect_clicked(move |_| {
            p.popdown();
            action();
        });
        menu.append(&button);
    };
    if local {
        let (d, id, r) = (desktop.clone(), book.id.clone(), refill.clone());
        add_item(
            &tr("remove_download", &[]),
            Box::new(move || {
                let _ = d.library().remove_download(id.clone());
                r();
            }),
        );
    }
    if entry.is_some() {
        let (d, id, r) = (desktop.clone(), book.id.clone(), refill.clone());
        add_item(
            &tr("remove_from_library", &[]),
            Box::new(move || {
                let _ = d.library().remove(id.clone());
                r();
            }),
        );
    } else {
        let (d, b, r) = (desktop.clone(), book.clone(), refill.clone());
        add_item(
            &tr("add_to_library", &[]),
            Box::new(move || {
                let _ = d.library().add(b.clone());
                r();
            }),
        );
    }
    let more = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .popover(&popover)
        .valign(gtk::Align::Center)
        .build();
    more.add_css_class("circular");
    actions.append(&more);
    body.append(&actions);

    if let Some(summary) = book.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        body.append(&section_title(&tr("description", &[])));
        let text = gtk::Label::builder()
            .label(summary)
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .build();
        body.append(&text);
    }

    let details = adw::PreferencesGroup::new();
    let row = |title: &str, value: String| {
        if !value.is_empty() {
            let r = adw::ActionRow::builder()
                .title(title)
                .subtitle(value)
                .subtitle_selectable(true)
                .build();
            r.add_css_class("property");
            details.add(&r);
        }
    };
    row(&tr("format", &[]), format_display_name(book_format(&book)));
    row(
        &tr("publisher", &[]),
        book.publisher.clone().unwrap_or_default(),
    );
    row(
        &tr("published", &[]),
        book.published.clone().unwrap_or_default(),
    );
    row(&tr("tags", &[]), book.tags.join(", "));
    let server = app
        .desktop
        .servers()
        .into_iter()
        .find(|s| s.id == book.server_id)
        .map(|s| server_display_name(&s));
    row(&tr("server", &[]), server.unwrap_or_default());
    body.append(&details);
}

fn update_bar(bar: &gtk::ProgressBar, fraction: f64) {
    if fraction < 0.0 {
        bar.pulse();
        bar.set_text(None);
    } else {
        bar.set_fraction(fraction);
        bar.set_text(Some(&tr(
            "downloading",
            &[&((fraction * 100.0).round() as i64).to_string()],
        )));
    }
}

// MARK: Settings

fn show_settings(app: &AppRef) {
    let dialog = adw::PreferencesDialog::new();
    dialog.set_title(&tr("settings", &[]));
    let page = adw::PreferencesPage::new();

    let servers = adw::PreferencesGroup::builder()
        .title(tr("servers", &[]))
        .description(tr("servers_footer", &[]))
        .build();
    let add = gtk::Button::from_icon_name("list-add-symbolic");
    add.add_css_class("flat");
    add.set_tooltip_text(Some(&tr("add_server", &[])));
    let (a, d) = (app.clone(), dialog.clone());
    add.connect_clicked(move |_| edit_server(&a, None, Some(d.clone())));
    servers.set_header_suffix(Some(&add));
    for server in app.desktop.servers() {
        let kind = match server.kind {
            ServerKind::Komga => tr("kind_komga", &[]),
            ServerKind::CalibreWeb => tr("kind_calibre", &[]),
            ServerKind::Opds => tr("kind_opds", &[]),
        };
        let row = adw::ActionRow::builder()
            .title(server_display_name(&server))
            .subtitle(format!("{kind} · {}", server.base_url))
            .activatable(true)
            .build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (a, d) = (app.clone(), dialog.clone());
        row.connect_activated(move |_| edit_server(&a, Some(server.clone()), Some(d.clone())));
        servers.add(&row);
    }
    page.add(&servers);

    let storage = adw::PreferencesGroup::builder()
        .title(tr("storage", &[]))
        .description(tr("storage_footer", &[]))
        .build();
    let size = adw::ActionRow::builder()
        .title(tr("downloaded_books", &[]))
        .subtitle(glib::format_size(app.desktop.library().downloads_size()).to_string())
        .build();
    storage.add(&size);
    let delete = adw::ButtonRow::builder()
        .title(tr("delete_all_local", &[]))
        .build();
    delete.add_css_class("destructive-action");
    let (a, s) = (app.clone(), size.clone());
    delete.connect_activated(move |row| {
        let alert = adw::AlertDialog::new(
            Some(&tr("delete_all_local_question", &[])),
            Some(&tr("delete_all_local_message", &[])),
        );
        alert.add_response("cancel", &tr("cancel", &[]));
        alert.add_response("delete", &tr("delete_all", &[]));
        alert.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        alert.set_default_response(Some("cancel"));
        let (a2, s2) = (a.clone(), s.clone());
        alert.connect_response(None, move |_, response| {
            if response != "delete" {
                return;
            }
            match a2.desktop.delete_all_local_files() {
                Ok(bytes) => toast(&a2, &tr("deleted_bytes", &[&glib::format_size(bytes)])),
                Err(error) => toast(&a2, &error_text(&error)),
            }
            s2.set_subtitle(&glib::format_size(a2.desktop.library().downloads_size()));
            reload(&a2);
        });
        alert.present(Some(row));
    });
    storage.add(&delete);
    page.add(&storage);

    let about = adw::PreferencesGroup::builder()
        .title(tr("about", &[]))
        .build();
    about.add(
        &adw::ActionRow::builder()
            .title(tr("version", &[]))
            .subtitle(env!("CARGO_PKG_VERSION"))
            .build(),
    );
    about.add(
        &adw::ActionRow::builder()
            .title(tr("core_version", &[]))
            .subtitle(core_version())
            .build(),
    );
    page.add(&about);

    dialog.add(&page);
    dialog.present(Some(&app.window));
}

fn edit_server(
    app: &AppRef,
    existing: Option<ServerConfig>,
    settings: Option<adw::PreferencesDialog>,
) {
    let group = adw::PreferencesGroup::new();
    let kinds = gtk::StringList::new(&[
        &tr("kind_komga", &[]),
        &tr("kind_calibre", &[]),
        &tr("kind_opds", &[]),
    ]);
    let kind = adw::ComboRow::builder()
        .title(tr("kind", &[]))
        .model(&kinds)
        .build();
    let name = adw::EntryRow::builder()
        .title(tr("name_optional", &[]))
        .build();
    let address = adw::EntryRow::builder()
        .title(tr("address", &[]))
        .input_purpose(gtk::InputPurpose::Url)
        .build();
    let username = adw::EntryRow::builder().title(tr("username", &[])).build();
    let api_key = adw::SwitchRow::builder()
        .title(tr("use_api_key", &[]))
        .build();
    let secret = adw::PasswordEntryRow::builder()
        .title(tr("password", &[]))
        .build();
    for row in [
        kind.upcast_ref::<gtk::Widget>(),
        name.upcast_ref(),
        address.upcast_ref(),
        username.upcast_ref(),
        api_key.upcast_ref(),
        secret.upcast_ref(),
    ] {
        group.add(row);
    }
    let hint = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .margin_top(6)
        .build();
    hint.add_css_class("caption-dim");

    let kosync = adw::PreferencesGroup::builder()
        .title(tr("kosync", &[]))
        .description(tr("kosync_hint", &[]))
        .build();
    let kosync_url = adw::EntryRow::builder().title(tr("address", &[])).build();
    let kosync_user = adw::EntryRow::builder().title(tr("username", &[])).build();
    let kosync_pass = adw::PasswordEntryRow::builder()
        .title(tr("password", &[]))
        .build();
    kosync.add(&kosync_url);
    kosync.add(&kosync_user);
    kosync.add(&kosync_pass);

    if let Some(server) = &existing {
        kind.set_selected(match server.kind {
            ServerKind::Komga => 0,
            ServerKind::CalibreWeb => 1,
            ServerKind::Opds => 2,
        });
        name.set_text(&server.name);
        address.set_text(&server.base_url);
        username.set_text(&server.username);
        api_key.set_active(server.uses_api_key);
        secret.set_text(&app.desktop.secret(&server.id).unwrap_or_default());
        kosync_url.set_text(server.kosync_url.as_deref().unwrap_or(""));
        kosync_user.set_text(server.kosync_user.as_deref().unwrap_or(""));
        kosync_pass.set_text(&app.desktop.kosync_secret(&server.id).unwrap_or_default());
    }
    let update = {
        let (kind, api_key, secret, username, hint) = (
            kind.clone(),
            api_key.clone(),
            secret.clone(),
            username.clone(),
            hint.clone(),
        );
        move || {
            let komga = kind.selected() == 0;
            api_key.set_visible(komga);
            let key = komga && api_key.is_active();
            username.set_visible(!key);
            secret.set_title(&tr(if key { "api_key" } else { "password" }, &[]));
            hint.set_label(&tr(
                ["hint_komga", "hint_calibre", "hint_opds"][kind.selected().min(2) as usize],
                &[],
            ));
        }
    };
    update();
    let u = update.clone();
    kind.connect_selected_notify(move |_| u());
    let u = update.clone();
    api_key.connect_active_notify(move |_| u());

    let column = gtk::Box::new(gtk::Orientation::Vertical, 18);
    column.append(&group);
    column.append(&hint);
    column.append(&kosync);

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_end_title_buttons(false)
        .show_start_title_buttons(false)
        .build();
    let cancel = gtk::Button::with_label(&tr("cancel", &[]));
    let save = gtk::Button::with_label(&tr("save", &[]));
    save.add_css_class("suggested-action");
    header.pack_start(&cancel);
    header.pack_end(&save);
    toolbar.add_top_bar(&header);
    let banner = adw::Banner::new("");
    toolbar.add_top_bar(&banner);
    toolbar.set_content(Some(&scrolled(&column)));

    let title = tr(
        if existing.is_some() {
            "edit_server"
        } else {
            "add_server"
        },
        &[],
    );
    let dialog = adw::Dialog::builder()
        .title(&title)
        .content_width(520)
        .content_height(640)
        .child(&toolbar)
        .build();
    let d = dialog.clone();
    cancel.connect_clicked(move |_| {
        d.close();
    });

    if let Some(server) = existing.clone() {
        let remove = adw::ButtonRow::builder().title(tr("remove", &[])).build();
        remove.add_css_class("destructive-action");
        let group = adw::PreferencesGroup::new();
        group.add(&remove);
        column.append(&group);
        let (a, d, s) = (app.clone(), dialog.clone(), settings.clone());
        remove.connect_activated(move |row| {
            let alert = adw::AlertDialog::new(
                Some(&tr("remove_server_question", &[])),
                Some(&tr("remove_server_message", &[])),
            );
            alert.add_response("cancel", &tr("cancel", &[]));
            alert.add_response("remove", &tr("remove", &[]));
            alert.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
            let (a2, d2, s2, id) = (a.clone(), d.clone(), s.clone(), server.id.clone());
            alert.connect_response(None, move |_, response| {
                if response == "remove" {
                    if let Err(error) = a2.desktop.remove_server(&id) {
                        toast(&a2, &error_text(&error));
                    }
                    d2.close();
                    if let Some(s) = &s2 {
                        s.close();
                    }
                    reload(&a2);
                }
            });
            alert.present(Some(row));
        });
    }

    let parent: gtk::Widget = match &settings {
        Some(s) => s.clone().upcast(),
        None => app.window.clone().upcast(),
    };
    dialog.present(Some(&parent));

    let a = app.clone();
    let d = dialog.clone();
    save.connect_clicked(move |button| {
        let Some(url) = normalize_server_url(address.text().to_string()) else {
            banner.set_title(&tr("invalid_address", &[]));
            banner.set_revealed(true);
            return;
        };
        let kind_value = match kind.selected() {
            0 => ServerKind::Komga,
            1 => ServerKind::CalibreWeb,
            _ => ServerKind::Opds,
        };
        let uses_key = kind_value == ServerKind::Komga && api_key.is_active();
        let text =
            |row: &adw::EntryRow| Some(row.text().trim().to_string()).filter(|t| !t.is_empty());
        let config = ServerConfig {
            id: existing
                .as_ref()
                .map(|s| s.id.clone())
                .unwrap_or_else(new_server_id),
            kind: kind_value,
            name: name.text().trim().to_string(),
            base_url: url,
            username: if uses_key {
                String::new()
            } else {
                username.text().trim().to_string()
            },
            uses_api_key: uses_key,
            kosync_url: text(&kosync_url).and_then(normalize_server_url),
            kosync_user: text(&kosync_user),
        };
        let secret_value = secret.text().to_string();
        let kosync_value = Some(kosync_pass.text().to_string()).filter(|t| !t.is_empty());
        button.set_sensitive(false);
        banner.set_revealed(false);
        let (desktop, a2, d2, b2, banner2, s2) = (
            a.desktop.clone(),
            a.clone(),
            d.clone(),
            button.clone(),
            banner.clone(),
            settings.clone(),
        );
        spawn(
            move || desktop.save_server(config, secret_value, kosync_value),
            move |result| {
                b2.set_sensitive(true);
                match result {
                    Ok(()) => {
                        d2.close();
                        if let Some(s) = &s2 {
                            s.close();
                        }
                        reload(&a2);
                    }
                    Err(error) => {
                        banner2.set_title(&tr("connection_failed", &[&error_text(&error)]));
                        banner2.set_revealed(true);
                    }
                }
            },
        );
    });
}
