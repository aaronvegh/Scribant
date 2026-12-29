/// The commands of the plugin `scribant-shell`, as the page names them (decisions 0126 and 0128).
/// Read by `shell.rs`, whose gate checks each, and by `build.rs`, which writes a permission for
/// each. The `detail_` ones are the detail column's page's, the `sheet_` ones the Settings
/// sheet's (decision 0137); `pick_photos` and `take_photo` either column's page's, whose
/// composers attach (decision 0142); the rest are the main window's, among them
/// `register_push` (decision 0144), `hold_swipe` (decision 0146), `set_undo`, whose detail
/// column's twin is `detail_set_undo` (decision 0149), and `share_file`, whose twin is
/// `detail_share_file` (decision 0150).
pub(crate) const COMMANDS: [&str; 24] = [
    "set_tabs",
    "set_stack",
    "cover",
    "set_tint",
    "watch",
    "menu",
    "detail_watch",
    "detail_cover",
    "detail_drawn",
    "detail_menu",
    "main_menu",
    "go_to",
    "scan",
    "sheet_watch",
    "sheet_stack",
    "sheet_cover",
    "pick_photos",
    "take_photo",
    "register_push",
    "hold_swipe",
    "set_undo",
    "detail_set_undo",
    "share_file",
    "detail_share_file",
];
