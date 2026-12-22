//! The system's folder dialog of Open Folder and Add Folder to Workspace
//! (`067`). It starts beside the folder picked last, which GPUI's own prompt
//! cannot be told.

use std::path::PathBuf;
use std::rc::Rc;

use coris_workspace::StateStore;
use gpui_kit::{App, Task, Window};

/// Asks for a folder, or for `multiple`; empty when cancelled. The dialog
/// belongs to `window`, if there is one.
pub(crate) fn pick(
    multiple: bool,
    state: Rc<StateStore>,
    window: Option<&Window>,
    cx: &mut App,
) -> Task<Vec<PathBuf>> {
    let chosen = ask(multiple, state.folder_dialog_start(), window, cx);
    cx.spawn(async move |_| {
        let paths = chosen.await;
        if let Some(path) = paths.first() {
            let _ = state.save_folder_dialog(path);
        }
        paths
    })
}

#[cfg(not(test))]
fn ask(
    multiple: bool,
    start: Option<PathBuf>,
    window: Option<&Window>,
    cx: &mut App,
) -> Task<Vec<PathBuf>> {
    let mut dialog = rfd::AsyncFileDialog::new().set_can_create_directories(true);
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    if let Some(window) = window {
        dialog = dialog.set_parent(window);
    }
    // Opened from the task, not here: the dialog calls back into the window
    // while the app is borrowed.
    cx.spawn(async move |_| {
        let picked = if multiple {
            dialog.pick_folders().await
        } else {
            dialog.pick_folder().await.map(|folder| vec![folder])
        };
        picked
            .unwrap_or_default()
            .iter()
            .map(|folder| folder.path().to_path_buf())
            .collect()
    })
}

/// Window tests answer GPUI's prompt.
#[cfg(test)]
fn ask(multiple: bool, _: Option<PathBuf>, _: Option<&Window>, cx: &mut App) -> Task<Vec<PathBuf>> {
    let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: false,
        directories: true,
        multiple,
        prompt: None,
    });
    cx.spawn(async move |_| {
        rx.await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .unwrap_or_default()
    })
}
