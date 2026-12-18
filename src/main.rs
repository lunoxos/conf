mod modules;

use gtk4::{
    Application, ApplicationWindow, Builder, BuilderRustScope, Button, FlowBox, FlowBoxChild, Image, Label, Overlay,
    Revealer, SearchEntry, Separator, Stack, StackSwitcher, gio, glib, prelude::*,
};
use modules::{Category, Module};
use std::{cell::RefCell, rc::Rc};

const WINDOW_UI: &str = include_str!("window.ui");
const SECTION_UI: &str = include_str!("section.ui");
const MODULE_UI: &str = include_str!("module.ui");

struct Section {
    separator: Separator,
    root: gtk4::Box,
    flow: FlowBox,
    modules: Vec<Module>,
}

#[derive(Clone)]
struct Header {
    search: Revealer,
    back: Revealer,
    home_title: Revealer,
    page_title: Revealer,
    page_title_label: Label,
    tab_bar: Revealer,
    tabs: StackSwitcher,
}

struct Ui {
    window: ApplicationWindow,
    pages: Stack,
    header: Header,
    modules: Vec<Module>,
}

fn main() -> glib::ExitCode {
    let app = Application::builder()
        .application_id("org.lunox.Luconf")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    let ui: Rc<RefCell<Option<Ui>>> = Rc::default();
    app.connect_command_line(move |app, line| {
        let page = line.arguments().get(1).map(|argument| argument.to_string_lossy().into_owned());
        show(app, &ui, page.as_deref());
        glib::ExitCode::SUCCESS
    });
    app.run()
}

fn discover() -> Vec<Module> {
    let (modules, errors) = modules::discover(&modules::module_dirs());
    for error in errors {
        eprintln!("luconf: {error}");
    }
    modules
}

fn show(app: &Application, ui: &Rc<RefCell<Option<Ui>>>, page: Option<&str>) {
    let module = match page {
        Some(id) => {
            let modules = ui.borrow().as_ref().map(|ui| ui.modules.clone()).unwrap_or_else(discover);
            match modules.into_iter().find(|module| module.id == id && module.ui.is_some()) {
                Some(module) => Some(module),
                None => return,
            }
        }
        None => None,
    };
    if ui.borrow().is_none() {
        *ui.borrow_mut() = Some(build_window(app, discover()));
    }
    let ui = ui.borrow();
    let Some(ui) = ui.as_ref() else {
        return;
    };
    if let Some(module) = &module {
        open(module, &ui.pages, &ui.header);
    }
    ui.window.present();
}

fn object<T: IsA<glib::Object>>(builder: &Builder, id: &str) -> T {
    builder.object(id).unwrap_or_else(|| panic!("the .ui file has no {id}"))
}

fn build_window(app: &Application, modules: Vec<Module>) -> Ui {
    let builder = Builder::from_string(WINDOW_UI);
    let window: ApplicationWindow = object(&builder, "window");
    let search: SearchEntry = object(&builder, "search");
    let pages: Stack = object(&builder, "pages");
    let list: gtk4::Box = object(&builder, "sections");
    let header = Header {
        search: object(&builder, "search-revealer"),
        back: object(&builder, "back-revealer"),
        home_title: object(&builder, "home-title"),
        page_title: object(&builder, "page-title"),
        page_title_label: object(&builder, "page-title-label"),
        tab_bar: object(&builder, "tab-bar"),
        tabs: object(&builder, "tabs"),
    };
    let title: Overlay = object(&builder, "title");
    title.set_measure_overlay(&header.page_title, true);
    title.set_measure_overlay(&header.tab_bar, true);
    {
        let pages = pages.clone();
        object::<Button>(&builder, "back").connect_clicked(move |_| pages.set_visible_child_name("home"));
    }

    let sections: Vec<Section> = Category::ALL
        .into_iter()
        .filter_map(|category| {
            let members: Vec<Module> = modules.iter().filter(|module| module.category == category).cloned().collect();
            (!members.is_empty()).then(|| section(category, members, &list, &pages, &header))
        })
        .collect();
    filter(&sections, "");
    search.connect_search_changed(move |entry| filter(&sections, &entry.text()));
    let home_title = window.title();
    object::<Label>(&builder, "home-title-label").set_label(home_title.as_deref().unwrap_or_default());
    {
        let window = window.clone();
        let header = header.clone();
        pages.connect_visible_child_name_notify(move |pages| {
            let home = pages.visible_child_name().is_some_and(|name| name == "home");
            header.search.set_reveal_child(home);
            header.back.set_reveal_child(!home);
            if home {
                header.home_title.set_reveal_child(true);
                header.page_title.set_reveal_child(false);
                header.tab_bar.set_reveal_child(false);
                window.set_title(home_title.as_ref().map(|title| title.as_str()));
            }
        });
    }

    window.set_application(Some(app));
    Ui { window, pages, header, modules }
}

fn section(category: Category, modules: Vec<Module>, list: &gtk4::Box, pages: &Stack, header: &Header) -> Section {
    let builder = Builder::from_string(SECTION_UI);
    let separator: Separator = object(&builder, "separator");
    let root: gtk4::Box = object(&builder, "section");
    let flow: FlowBox = object(&builder, "modules");
    object::<Label>(&builder, "title").set_label(category.title());
    for module in &modules {
        let builder = Builder::from_string(MODULE_UI);
        object::<Image>(&builder, "icon").set_icon_name(Some(module.icon.as_str()));
        object::<Label>(&builder, "name").set_label(&module.name);
        flow.append(&object::<FlowBoxChild>(&builder, "module"));
    }
    {
        let modules = modules.clone();
        let pages = pages.clone();
        let header = header.clone();
        flow.connect_child_activated(move |_, child| {
            if let Some(module) = usize::try_from(child.index()).ok().and_then(|index| modules.get(index)) {
                open(module, &pages, &header);
            }
        });
    }
    list.append(&separator);
    list.append(&root);
    Section { separator, root, flow, modules }
}

fn open(module: &Module, pages: &Stack, header: &Header) {
    let Some(ui) = &module.ui else {
        return;
    };
    let builder = Builder::new();
    builder.set_scope(Some(&BuilderRustScope::new()));
    if let Err(error) = builder.add_from_file(ui) {
        eprintln!("luconf: {}: {error}", ui.display());
        return;
    }
    let Some(root) = builder.object::<Stack>("root") else {
        eprintln!("luconf: {}: no GtkStack with id root", ui.display());
        return;
    };
    match module.id.as_str() {
        "audio" => lunox_conf_audio::setup(&builder),
        "backgrounds" => lunox_conf_backgrounds::setup(&builder),
        "date-time" => lunox_conf_date_time::setup(&builder),
        "display" => lunox_conf_display::setup(&builder),
        "effects" => lunox_conf_effects::setup(&builder),
        "themes" => lunox_conf_themes::setup(&builder),
        _ => {}
    }
    if let Some(old) = pages.child_by_name("module") {
        pages.remove(&old);
    }
    pages.add_named(&root, Some("module"));
    let tabbed = root.pages().n_items() > 1;
    header.tabs.set_stack(Some(&root));
    header.page_title_label.set_label(&module.name);
    header.home_title.set_reveal_child(false);
    header.page_title.set_reveal_child(!tabbed);
    header.tab_bar.set_reveal_child(tabbed);
    if let Some(window) = pages.root().and_downcast::<gtk4::Window>() {
        window.set_title(Some(module.name.as_str()));
    }
    pages.set_visible_child_name("module");
}

fn filter(sections: &[Section], query: &str) {
    let mut shown_before = false;
    for section in sections {
        let mut any = false;
        for (index, module) in section.modules.iter().enumerate() {
            let hit = module.matches(query);
            if let Some(child) = section.flow.child_at_index(index as i32) {
                child.set_visible(hit);
            }
            any |= hit;
        }
        section.root.set_visible(any);
        section.separator.set_visible(any && shown_before);
        shown_before |= any;
    }
}
