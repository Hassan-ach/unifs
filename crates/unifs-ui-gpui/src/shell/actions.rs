use gpui_kit::{Menu, MenuItem};

gpui_kit::actions!(
    unifs_ui,
    [
        Quit,
        About,
        ShowDashboard,
        ShowFiles,
        ShowAccounts,
        ShowSecurity,
        ShowSettings,
        Search,
        NewFolder,
        RenameSelected,
        DeleteSelected
    ]
);

pub(crate) fn menus() -> Vec<Menu> {
    vec![
        Menu::new("File").items([
            MenuItem::action("New folder…", NewFolder),
            MenuItem::action("Rename", RenameSelected),
            MenuItem::action("Delete", DeleteSelected),
            MenuItem::separator(),
            MenuItem::action("Quit", Quit),
        ]),
        Menu::new("Edit").items([MenuItem::action("Search", Search)]),
        Menu::new("View").items([
            MenuItem::action("Dashboard", ShowDashboard),
            MenuItem::action("Files", ShowFiles),
            MenuItem::action("Accounts", ShowAccounts),
            MenuItem::action("Security", ShowSecurity),
            MenuItem::action("Settings", ShowSettings),
        ]),
        Menu::new("Help").items([MenuItem::action("About Unifs", About)]),
    ]
}

pub(crate) fn bindings() -> Vec<gpui_kit::KeyBinding> {
    vec![
        gpui_kit::KeyBinding::new("ctrl-q", Quit, None),
        gpui_kit::KeyBinding::new("ctrl-f", Search, None),
        gpui_kit::KeyBinding::new("f2", RenameSelected, None),
        gpui_kit::KeyBinding::new("delete", DeleteSelected, None),
        gpui_kit::KeyBinding::new("ctrl-shift-n", NewFolder, None),
    ]
}
