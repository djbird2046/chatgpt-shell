use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use objc2_web_kit::WKWebView;
use tauri::{
    menu::{Menu, MenuEvent, MenuItem, Submenu},
    webview::{NewWindowFeatures, NewWindowResponse},
    App, AppHandle, Manager, TitleBarStyle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::external::LinkRouter;

const HOME: &str = "https://chatgpt.com/";
const MAIN: &str = "main";
const GO_HOME: &str = "go-home";
const GO_BACK: &str = "go-back";
const GO_FORWARD: &str = "go-forward";
static NEXT_POPUP: AtomicU64 = AtomicU64::new(1);

pub fn install(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    let menu = Menu::default(handle)?;
    let home = MenuItem::with_id(handle, GO_HOME, "主页", true, Some("Cmd+Shift+H"))?;
    let back = MenuItem::with_id(handle, GO_BACK, "上一页", true, Some("Cmd+BracketLeft"))?;
    let forward = MenuItem::with_id(handle, GO_FORWARD, "下一页", true, Some("Cmd+BracketRight"))?;
    let page_menu = Submenu::with_items(handle, "页面", true, &[&home, &back, &forward])?;
    menu.insert(&page_menu, 4)?;
    app.set_menu(menu)?;

    let main_config = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == MAIN)
        .expect("missing main window configuration");
    let popup_app = handle.clone();
    let router = Arc::new(LinkRouter::default());
    let popup_router = router.clone();
    let window = WebviewWindowBuilder::from_config(app, main_config)?
        .on_new_window(move |url, features| create_popup(&popup_app, &popup_router, url, features))
        .build()?;
    crate::titlebar::install(&window, router, false)?;
    Ok(())
}

fn create_popup(
    app: &AppHandle,
    opener: &LinkRouter,
    url: Url,
    features: NewWindowFeatures,
) -> NewWindowResponse<tauri::Wry> {
    if opener.open_externally(&url) {
        return NewWindowResponse::Deny;
    }
    let router = Arc::new(opener.for_popup(&url));
    let popup_router = router.clone();
    let label = format!("popup-{}", NEXT_POPUP.fetch_add(1, Ordering::Relaxed));
    let popup_app = app.clone();
    // Inherit the opener's WebKit configuration. WebKit performs the requested navigation.
    let popup = WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::External(Url::parse("about:blank").unwrap()),
    )
    .title(app.package_info().name.as_str())
    .inner_size(1000.0, 740.0)
    .window_features(features)
    .title_bar_style(TitleBarStyle::Overlay)
    .hidden_title(true)
    .on_new_window(move |url, features| create_popup(&popup_app, &popup_router, url, features))
    .build();

    match popup {
        Ok(window) => {
            if let Err(error) = crate::titlebar::install(&window, router, true) {
                eprintln!("Failed to install popup window controls: {error}");
            }
            NewWindowResponse::Create { window }
        }
        Err(error) => {
            eprintln!("Failed to create popup window: {error}");
            NewWindowResponse::Allow
        }
    }
}

pub fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    if !matches!(id, GO_HOME | GO_BACK | GO_FORWARD) {
        return;
    }
    let active = app
        .webview_windows()
        .into_values()
        .find(|window| window.is_focused().unwrap_or(false))
        .or_else(|| app.get_webview_window(MAIN));
    let Some(window) = active else { return };

    if id == GO_HOME {
        go_home(&window);
        return;
    }

    let back = id == GO_BACK;
    let _ = window.with_webview(move |webview| {
        // Tauri supplies the live WKWebView on the main thread.
        let page = unsafe { &*webview.inner().cast::<WKWebView>() };
        unsafe {
            if back {
                page.goBack();
            } else {
                page.goForward();
            }
        }
    });
}

pub fn shows_home_button(url: &Url) -> bool {
    if url.scheme() == "about" {
        return false;
    }
    !is_chatgpt_site(url) || is_sign_in_path(url)
}

pub fn is_sign_in_path(url: &Url) -> bool {
    let section = url.path_segments().and_then(|mut segments| segments.next());
    matches!(section, Some("auth" | "login" | "signup"))
}

pub fn is_chatgpt_site(url: &Url) -> bool {
    url.scheme() == "https" && url.host_str() == Some("chatgpt.com") && url.port().is_none()
}

pub fn is_external_link(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.has_host() && !is_chatgpt_site(url)
}

pub fn go_home(window: &WebviewWindow) {
    let primary = window.app_handle().get_webview_window(MAIN);
    let main = primary.as_ref().unwrap_or(window);
    let result = main.navigate(Url::parse(HOME).unwrap());
    if let Err(error) = result {
        eprintln!("Failed to go to the ChatGPT homepage: {error}");
        return;
    }

    if main.label() != window.label() {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
        let _ = window.close();
    }
}
