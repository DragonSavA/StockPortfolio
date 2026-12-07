use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

/// Call on a blocking worker, with a stable tag and group for the stored event.
pub fn show(
    app_id: &str,
    group: &str,
    tag: &str,
    title: &str,
    message: &str,
) -> windows::core::Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        #[allow(unsafe_code, reason = "Closing the WinRT apartment requires FFI")]
        fn drop(&mut self) {
            // SAFETY: Initialization succeeded on this thread. All WinRT values are dropped first.
            unsafe { RoUninitialize() };
        }
    }
    #[allow(unsafe_code, reason = "Opening the WinRT apartment requires FFI")]
    let _apartment = unsafe {
        // SAFETY: The guard balances each successful initialization on this worker thread.
        RoInitialize(RO_INIT_MULTITHREADED)?;
        Apartment
    };

    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        escape(title),
        escape(message),
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetTag(&HSTRING::from(tag))?;
    toast.SetGroup(&HSTRING::from(group))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&toast)
}
