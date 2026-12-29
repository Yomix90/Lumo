#![windows_subsystem = "windows"]
mod windows;
fn main() {
    if let Err(e) = windows::run() {
        let _ = rfd::MessageDialog::new()
            .set_title("Lumo")
            .set_description(format!(
                "Impossible de démarrer Lumo. Vérifiez Microsoft Edge WebView2. {e}"
            ))
            .show();
    }
}
