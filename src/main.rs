mod modules;

use gtk4::{
    Application, ApplicationWindow, Builder, BuilderRustScope, Button, FlowBox, FlowBoxChild, Image, Label, SearchEntry,
    Revealer, Separator, Stack, StackSwitcher, glib, prelude::*,
};
use modules::{Category, Module};

const WINDOW_UI: &str = include_str!("window.ui");
const SECTION_UI: &str = include_str!("section.ui");
const MODULE_UI: &str = include_str!("module.ui");
const FRAME_UI: &str = include_str!("frame.ui");

struct Section {
    separator: Separator,
    root: gtk4::Box,
    flow: FlowBox,
    modules: Vec<Module>,
}

fn main() -> glib::ExitCode {
    let app = Application::builder().application_id("org.lunox.Luconf").build();
    app.connect_activate(build_window);
    app.run()
}

fn object<T: IsA<glib::Object>>(builder: &Builder, id: &str) -> T {
    builder.object(id).unwrap_or_else(|| panic!("the .ui file has no {id}"))
}

fn build_window(app: &Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }
    let (modules, errors) = modules::discover(&modules::module_dirs());
    for error in errors {
        eprintln!("luconf: {error}");
    }

    let builder = Builder::from_string(WINDOW_UI);
    let window: ApplicationWindow = object(&builder, "window");
    let search: SearchEntry = object(&builder, "search");
    let search_revealer: Revealer = object(&builder, "search-revealer");
    let pages: Stack = object(&builder, "pages");
    let list: gtk4::Box = object(&builder, "sections");

    let sections: Vec<Section> = Category::ALL
        .into_iter()
        .filter_map(|category| {
            let members: Vec<Module> = modules.iter().filter(|module| module.category == category).cloned().collect();
            (!members.is_empty()).then(|| section(category, members, &list, &pages))
        })
        .collect();
    filter(&sections, "");
    search.connect_search_changed(move |entry| filter(&sections, &entry.text()));
    let home_title = window.title();
    {
        let window = window.clone();
        pages.connect_visible_child_name_notify(move |pages| {
            let home = pages.visible_child_name().is_some_and(|name| name == "home");
            search_revealer.set_reveal_child(home);
            if home {
                window.set_title(home_title.as_ref().map(|title| title.as_str()));
            }
        });
    }

    window.set_application(Some(app));
    window.present();
}

fn section(category: Category, modules: Vec<Module>, list: &gtk4::Box, pages: &Stack) -> Section {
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
        flow.connect_child_activated(move |_, child| {
            if let Some(module) = usize::try_from(child.index()).ok().and_then(|index| modules.get(index)) {
                open(module, &pages);
            }
        });
    }
    list.append(&separator);
    list.append(&root);
    Section { separator, root, flow, modules }
}

fn open(module: &Module, pages: &Stack) {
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
    let frame_builder = Builder::from_string(FRAME_UI);
    let frame: gtk4::Box = object(&frame_builder, "frame");
    let tabs: StackSwitcher = object(&frame_builder, "tabs");
    tabs.set_stack(Some(&root));
    tabs.set_visible(root.pages().n_items() > 1);
    {
        let pages = pages.clone();
        object::<Button>(&frame_builder, "back").connect_clicked(move |_| pages.set_visible_child_name("home"));
    }
    match module.id.as_str() {
        "backgrounds" => lunox_conf_backgrounds::setup(&builder),
        "date-time" => lunox_conf_date_time::setup(&builder),
        "display" => lunox_conf_display::setup(&builder),
        "effects" => lunox_conf_effects::setup(&builder),
        "themes" => lunox_conf_themes::setup(&builder),
        _ => {}
    }
    root.set_vexpand(true);
    frame.append(&root);
    if let Some(old) = pages.child_by_name("module") {
        pages.remove(&old);
    }
    pages.add_named(&frame, Some("module"));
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
