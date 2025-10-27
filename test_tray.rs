use ksni::blocking::TrayMethods;

#[derive(Debug)]
struct TestTray;

impl ksni::Tray for TestTray {
    fn id(&self) -> String {
        format!("test-tray-{}", std::process::id())
    }
    
    fn title(&self) -> String {
        "Test Tray".to_string()
    }
    
    fn icon_name(&self) -> String {
        "dialog-information".to_string()
    }
}

fn main() {
    println!("Starting test tray...");
    let tray = TestTray;
    match tray.spawn() {
        Ok(_handle) => {
            println!("Tray registered successfully!");
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        Err(e) => {
            println!("Failed to register tray: {}", e);
        }
    }
}