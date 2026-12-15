mod atomic;
mod image_folder;
mod native_images;
mod color_profiles;
#[cfg(windows)] mod cmyk_wic;
mod commands;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::package::PendingWrites::default())
        .manage(commands::raw::RawJobs::default())
        .manage(commands::editor_control::EditorControl::default())
        .invoke_handler(tauri::generate_handler![
            commands::package::read_package_manifest, commands::package::read_package_image,
            commands::package::write_package_begin, commands::package::write_package_manifest,
            commands::package::write_package_image, commands::package::write_package_commit, commands::package::write_package_abort,
            commands::color_profiles::import_cmyk_file, commands::color_profiles::list_color_profiles, commands::color_profiles::proof_color_profile, commands::color_profiles::export_cmyk,
            commands::fonts::list_fonts, commands::native_images::decode_native_image,
            commands::editor_control::control_helper_path, commands::editor_control::control_enable,
            commands::editor_control::control_claim, commands::editor_control::control_reply,
            commands::files::allow_movie, commands::files::existing_files, commands::files::expand_import_paths, commands::files::read_file, commands::files::write_file,
            commands::raw::raw_inspect, commands::raw::raw_develop, commands::raw::raw_cancel,
            commands::clipboard::read_clipboard_image, commands::clipboard::write_clipboard_image,
            commands::recent::recent_packages, commands::recent::add_recent_package,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Compositor");
}

#[cfg(all(test, windows))]
mod native_acceptance157;
