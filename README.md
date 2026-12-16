Lunox OS is a fedora distro aimed for simplicity and consistency.

The current repository holds `luconf`, the System Settings app. Uses GTK4.

## Building

```bash
make
sudo make install
```

`make test` runs the tests. `sudo make uninstall` removes everything.

## Modules

Every item on the front page is a module: a folder in `modules/` with a `<id>.desktop` file and, optionally, a `.ui` file.

```
/usr/share/lunox/conf/<id>/       system modules (sudo make install)
~/.local/share/lunox/conf/<id>/   the user's own modules
├── <id>.desktop    required
└── <id>.ui         the page, named by X-Lunox-Ui
```

Folders are searched in `$XDG_DATA_HOME`, then each of `$XDG_DATA_DIRS`, each with `lunox/conf` appended. The first folder with a given id wins. A `<id>.desktop` that only says `Hidden=true` removes that module.

| Key | Meaning |
|---|---|
| `Name` | The label under the icon. Required. |
| `Icon` | Icon name. |
| `X-Lunox-Ui` | The page's GtkBuilder file, relative to the module folder. Without it, clicking the module does nothing. |
| `X-Lunox-Category` | `appearance`, `preferences`, `hardware` or `administration`. Required. |
| `Hidden=true` | Ignore this module. |

Within a category, modules are sorted by name.

## Pages

A module's `.ui` file has a `GtkStack` with id `root`. Each `GtkStackPage` in it is a tab: its `title` is shown in the middle of a second header bar, next to a back button that returns to the front page. Signal handlers in the file are refused.

A module that needs logic is also a crate in its folder (`modules/<id>/Cargo.toml`), a member of this workspace. `luconf` calls its `setup(&Builder)` with the builder of the module's `.ui` file.
