fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("offline notice fixture could not open");
}
