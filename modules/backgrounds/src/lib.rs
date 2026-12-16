mod metadata;
mod scan;
mod thumbnail;

use gtk4::{
    Builder, GridView, Label, ListItem, ListView, Picture, ScrolledWindow, SignalListItemFactory, SingleSelection, Stack,
    StackTransitionType, gdk, gio, glib, pango::EllipsizeMode, prelude::*,
};
use metadata::Details;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    rc::Rc,
};

const EXIF_READ_LIMIT: u64 = 256 * 1024;
const IMAGE_UI: &str = include_str!("image.ui");
const WALLPAPER_SCHEMA: &str = "org.lunox.plugins.wallpaper";
const COMPOSITOR_SCHEMA: &str = "org.lunox.compositor";
const ASPECTS: [&str; 7] = ["zoom", "spanned", "stretched", "scaled", "centered", "mosaic", "none"];

#[derive(Clone)]
struct Grid {
    scroller: Option<ScrolledWindow>,
    pictures: gio::ListStore,
    selection: SingleSelection,
}

#[derive(Clone)]
struct Images {
    stack: Stack,
    grids: Rc<[Grid; 2]>,
    shown: Rc<Cell<usize>>,
    album: Rc<Cell<Option<u32>>>,
    wallpaper: Option<gio::Settings>,
}

pub fn setup(builder: &Builder) {
    let (Some(albums), Some(stack), Some(first), Some(second)) = (
        builder.object::<ListView>("albums"),
        builder.object::<Stack>("images"),
        builder.object::<GridView>("grid-0"),
        builder.object::<GridView>("grid-1"),
    ) else {
        eprintln!("luconf: backgrounds.ui needs albums, images, grid-0 and grid-1");
        return;
    };

    let wallpaper = wallpaper_settings();
    if wallpaper.is_none() {
        eprintln!("luconf: the wallpaper plugin's schema {WALLPAPER_SCHEMA} is not installed");
    }

    let factory = image_factory(metadata::load(&property_dirs()));
    let images = Images {
        stack,
        grids: Rc::new([grid(first, &factory, &wallpaper), grid(second, &factory, &wallpaper)]),
        shown: Rc::default(),
        album: Rc::default(),
        wallpaper,
    };

    let album_selection = SingleSelection::new(Some(album_roots()));
    albums.set_factory(Some(&album_factory()));
    albums.set_model(Some(&album_selection));
    settings_tab(builder, images.wallpaper.as_ref(), &album_selection);
    show_album(&album_selection, &images);
    album_selection.connect_selected_item_notify(move |selection| show_album(selection, &images));
}

fn settings_tab(builder: &Builder, wallpaper: Option<&gio::Settings>, albums: &SingleSelection) {
    if let Some(settings) = wallpaper {
        if let Some(switch) = builder.object::<glib::Object>("slideshow") {
            settings.bind("slideshow", &switch, "active").build();
        }
        if let Some(delay) = builder.object::<glib::Object>("delay") {
            settings.bind("slideshow-delay", &delay, "value").build();
        }
        if let Some(random) = builder.object::<glib::Object>("random") {
            settings.bind("slideshow-random", &random, "active").build();
        }
        if let Some(aspect) = builder.object::<glib::Object>("aspect") {
            settings
                .bind("wallpaper-mode", &aspect, "selected")
                .mapping(|variant, _| {
                    let mode = variant.str()?;
                    ASPECTS.iter().position(|known| *known == mode).map(|index| (index as u32).to_value())
                })
                .set_mapping(|value, _| ASPECTS.get(value.get::<u32>().ok()? as usize).map(|mode| (*mode).to_variant()))
                .build();
        }
        let source = albums.downgrade();
        settings.connect_changed(Some("slideshow"), move |settings, _| {
            if let Some(albums) = source.upgrade() {
                follow_album(settings, &albums);
            }
        });
        let settings = settings.clone();
        albums.connect_selected_item_notify(move |albums| follow_album(&settings, albums));
    }
    if let (Some(button), Some(compositor)) = (builder.object::<glib::Object>("background-color"), compositor_settings()) {
        compositor
            .bind("fallback-color", &button, "rgba")
            .mapping(|variant, _| gdk::RGBA::parse(variant.str()?).ok().map(|color| color.to_value()))
            .set_mapping(|value, _| Some(hex_color(&value.get::<gdk::RGBA>().ok()?).to_variant()))
            .build();
    }
}

fn follow_album(settings: &gio::Settings, albums: &SingleSelection) {
    if !settings.boolean("slideshow") {
        return;
    }
    if let Some(folder) = selected_path(albums).and_then(|path| path.to_str().map(str::to_owned))
        && let Err(error) = settings.set_string("slideshow-folder", &folder)
    {
        eprintln!("luconf: cannot set the slideshow folder: {error}");
    }
}

fn compositor_settings() -> Option<gio::Settings> {
    let Some(schema) = gio::SettingsSchemaSource::default().and_then(|source| source.lookup(COMPOSITOR_SCHEMA, true)) else {
        eprintln!("luconf: the compositor's schema {COMPOSITOR_SCHEMA} is not installed");
        return None;
    };
    Some(gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None))
}

fn hex_color(color: &gdk::RGBA) -> String {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(color.red()), channel(color.green()), channel(color.blue()))
}

fn grid(view: GridView, factory: &SignalListItemFactory, wallpaper: &Option<gio::Settings>) -> Grid {
    let pictures = gio::ListStore::new::<gio::File>();
    let selection = SingleSelection::builder()
        .model(&pictures)
        .autoselect(false)
        .can_unselect(true)
        .build();
    view.set_factory(Some(factory));
    view.set_model(Some(&selection));
    {
        let wallpaper = wallpaper.clone();
        let pictures = pictures.clone();
        view.connect_activate(move |_, position| apply(wallpaper.as_ref(), pictures.item(position)));
    }
    {
        let wallpaper = wallpaper.clone();
        let pictures = pictures.clone();
        selection.connect_selected_item_notify(move |selection| {
            let applied = applied(wallpaper.as_ref());
            if selected_path(selection) != applied {
                highlight(selection, &pictures, applied);
            }
        });
    }
    if let Some(settings) = wallpaper {
        let selection = selection.downgrade();
        let pictures = pictures.downgrade();
        settings.connect_changed(Some("wallpaper-file"), move |settings, _| {
            if let (Some(selection), Some(pictures)) = (selection.upgrade(), pictures.upgrade()) {
                highlight(&selection, &pictures, applied(Some(settings)));
            }
        });
    }
    Grid { scroller: view.parent().and_downcast::<ScrolledWindow>(), pictures, selection }
}

fn apply(settings: Option<&gio::Settings>, item: Option<glib::Object>) {
    let (Some(settings), Some(path)) = (settings, item.as_ref().and_then(file_of).and_then(|file| file.path())) else {
        return;
    };
    let Some(path) = path.to_str() else {
        return;
    };
    if let Err(error) = settings.set_string("wallpaper-file", path) {
        eprintln!("luconf: cannot set the wallpaper: {error}");
    }
}

fn applied(settings: Option<&gio::Settings>) -> Option<PathBuf> {
    let file = settings?.string("wallpaper-file");
    (!file.is_empty()).then(|| PathBuf::from(file.as_str()))
}

fn highlight(selection: &SingleSelection, pictures: &gio::ListStore, applied: Option<PathBuf>) {
    let position = applied.and_then(|applied| {
        (0..pictures.n_items()).find(|&position| {
            pictures.item(position).as_ref().and_then(file_of).and_then(|file| file.path()).as_ref() == Some(&applied)
        })
    });
    selection.set_selected(position.unwrap_or(gtk4::INVALID_LIST_POSITION));
}

fn property_dirs() -> Vec<PathBuf> {
    std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|dir| dir.join("gnome-background-properties"))
        .collect()
}

fn wallpaper_settings() -> Option<gio::Settings> {
    let system = gio::SettingsSchemaSource::default();
    let schema = std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .map(|dir| dir.join("lunox").join("plugins").join("wallpaper"))
        .filter_map(|dir| gio::SettingsSchemaSource::from_directory(dir, system.as_ref(), false).ok())
        .find_map(|source| source.lookup(WALLPAPER_SCHEMA, false))
        .or_else(|| system.as_ref()?.lookup(WALLPAPER_SCHEMA, true))?;
    Some(gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None))
}

fn album_roots() -> gio::ListStore {
    let mut roots: Vec<PathBuf> = std::iter::once(glib::user_data_dir())
        .chain(glib::system_data_dirs())
        .flat_map(|dir| scan::subfolders(&dir.join("backgrounds")))
        .collect();
    roots.extend(glib::user_special_dir(glib::UserDirectory::Pictures));
    let store = gio::ListStore::new::<gio::File>();
    for root in roots {
        store.append(&gio::File::for_path(root));
    }
    store
}

fn file_of(item: &glib::Object) -> Option<gio::File> {
    item.downcast_ref::<gio::File>().cloned()
}

fn selected_path(selection: &SingleSelection) -> Option<PathBuf> {
    selection.selected_item().as_ref().and_then(file_of)?.path()
}

fn show_album(selection: &SingleSelection, images: &Images) {
    let position = selection.selected();
    let Some(album) = selected_path(selection) else {
        return;
    };
    let selection = selection.clone();
    let images = images.clone();
    glib::spawn_future_local(async move {
        let folder = album.clone();
        let Ok(found) = gio::spawn_blocking(move || scan::images_in(&folder)).await else {
            return;
        };
        if selected_path(&selection).as_ref() != Some(&album) {
            return;
        }
        let next = 1 - images.shown.get();
        let grid = &images.grids[next];
        let files: Vec<gio::File> = found.into_iter().map(gio::File::for_path).collect();
        grid.pictures.splice(0, grid.pictures.n_items(), &files);
        highlight(&grid.selection, &grid.pictures, applied(images.wallpaper.as_ref()));
        if let Some(scroller) = &grid.scroller {
            scroller.vadjustment().set_value(0.0);
        }
        let transition = match images.album.get() {
            None => StackTransitionType::None,
            Some(previous) if position < previous => StackTransitionType::SlideDown,
            Some(_) => StackTransitionType::SlideUp,
        };
        images.stack.set_visible_child_full(&next.to_string(), transition);
        images.shown.set(next);
        images.album.set(Some(position));
    });
}

fn album_factory() -> SignalListItemFactory {
    let factory = SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        if let Some(item) = item.downcast_ref::<ListItem>() {
            item.set_child(Some(&Label::builder().xalign(0.0).ellipsize(EllipsizeMode::End).build()));
        }
    });
    factory.connect_bind(|_, item| {
        let Some(item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        if let (Some(folder), Some(label)) = (item.item().and_downcast::<gio::File>(), item.child().and_downcast::<Label>()) {
            label.set_label(&folder.basename().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        }
    });
    factory
}

#[derive(Default)]
struct Thumbnailer {
    queue: RefCell<VecDeque<Job>>,
    busy: Cell<bool>,
}

struct Job {
    item: glib::WeakRef<ListItem>,
    info: glib::Object,
    path: PathBuf,
}

impl Job {
    fn picture(&self) -> Option<Picture> {
        let item = self.item.upgrade()?;
        if item.item().as_ref() != Some(&self.info) {
            return None;
        }
        parts(&item).map(|(picture, _, _)| picture)
    }

    fn show(&self, thumbnail: &Path) {
        if let (Some(picture), Some(texture)) = (self.picture(), thumbnail::tile(thumbnail)) {
            picture.set_paintable(Some(&texture));
        }
    }
}

fn parts(item: &ListItem) -> Option<(Picture, Label, Label)> {
    let picture = item.child()?.first_child().and_downcast::<Picture>()?;
    let name = picture.next_sibling().and_downcast::<Label>()?;
    let artist = name.next_sibling().and_downcast::<Label>()?;
    Some((picture, name, artist))
}

fn image_factory(known: HashMap<PathBuf, Details>) -> SignalListItemFactory {
    let thumbnailer = Rc::new(Thumbnailer::default());
    let artists: Rc<RefCell<HashMap<PathBuf, Option<String>>>> = Rc::default();
    let factory = SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        if let Some(item) = item.downcast_ref::<ListItem>() {
            let builder = Builder::from_string(IMAGE_UI);
            item.set_child(builder.object::<gtk4::Box>("image").as_ref());
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<ListItem>() else {
            return;
        };
        let (Some(info), Some((picture, name, artist))) = (item.item(), parts(item)) else {
            return;
        };
        picture.set_paintable(None::<&gdk::Paintable>);
        let Some(path) = file_of(&info).and_then(|file| file.path()) else {
            return;
        };
        let details = known.get(&path).cloned().unwrap_or_default();
        let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        name.set_label(details.name.as_deref().unwrap_or(&stem));
        let read = details.artist.is_none() && !artists.borrow().contains_key(&path);
        artist.set_label(
            details
                .artist
                .or_else(|| artists.borrow().get(&path).cloned().flatten())
                .as_deref()
                .unwrap_or(""),
        );
        let job = Job { item: item.downgrade(), info, path };
        if read {
            let artists = artists.clone();
            let path = job.path.clone();
            let item = job.item.clone();
            let info = job.info.clone();
            glib::spawn_future_local(async move {
                let file = path.clone();
                let Ok(found) = gio::spawn_blocking(move || exif_artist(&file)).await else {
                    return;
                };
                artists.borrow_mut().insert(path, found.clone());
                if let (Some(found), Some(item)) = (found, item.upgrade())
                    && item.item().as_ref() == Some(&info)
                    && let Some((_, _, artist)) = parts(&item)
                {
                    artist.set_label(&found);
                }
            });
        }
        let thumbnailer = thumbnailer.clone();
        glib::spawn_future_local(async move {
            let path = job.path.clone();
            match gio::spawn_blocking(move || thumbnail::cached(&path)).await {
                Ok(Some(thumbnail)) => job.show(&thumbnail),
                _ => {
                    thumbnailer.queue.borrow_mut().push_back(job);
                    run(thumbnailer);
                }
            }
        });
    });
    factory
}

fn exif_artist(image: &Path) -> Option<String> {
    let mut start = Vec::new();
    std::fs::File::open(image).ok()?.take(EXIF_READ_LIMIT).read_to_end(&mut start).ok()?;
    metadata::exif_artist(&start)
}

fn run(thumbnailer: Rc<Thumbnailer>) {
    if thumbnailer.busy.get() {
        return;
    }
    let job = loop {
        let Some(job) = thumbnailer.queue.borrow_mut().pop_front() else {
            return;
        };
        if job.picture().is_some() {
            break job;
        }
    };
    thumbnailer.busy.set(true);
    glib::spawn_future_local(async move {
        let path = job.path.clone();
        if let Ok(Some(thumbnail)) = gio::spawn_blocking(move || thumbnail::make(&path)).await {
            job.show(&thumbnail);
        }
        thumbnailer.busy.set(false);
        run(thumbnailer);
    });
}
