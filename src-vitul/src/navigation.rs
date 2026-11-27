use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use objc2::{msg_send, rc::Retained, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSMenu};
use objc2_foundation::{NSBundle, NSObjectProtocol, NSString};
use objc2_web_kit::WKWebView;
use tauri::{
    menu::{IconMenuItem, Menu, MenuEvent, NativeIcon, PredefinedMenuItem, Submenu},
    webview::{NewWindowFeatures, NewWindowResponse},
    App, AppHandle, Manager, TitleBarStyle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

use crate::external::LinkRouter;

const HOME: &str = "https://chatgpt.com/";
const MAIN: &str = "main";
const GO_HOME: &str = "go-home";
const GO_BACK: &str = "go-back";
const GO_FORWARD: &str = "go-forward";
const RELOAD: &str = "reload-page";
static NEXT_POPUP: AtomicU64 = AtomicU64::new(1);

pub(super) struct PageMenuLabels {
    page: &'static str,
    home: &'static str,
    back: &'static str,
    forward: &'static str,
    reload: &'static str,
    pub more: &'static str,
}

pub(super) fn page_menu_labels() -> PageMenuLabels {
    let language = NSBundle::mainBundle()
        .preferredLocalizations()
        .firstObject()
        .map(|language| language.to_string());
    match language.as_deref() {
        Some("zh-Hans") => PageMenuLabels {
            page: "页面",
            home: "主页",
            back: "上一页",
            forward: "下一页",
            reload: "刷新",
            more: "更多页面操作",
        },
        Some("zh-Hant") => PageMenuLabels {
            page: "頁面",
            home: "首頁",
            back: "上一頁",
            forward: "下一頁",
            reload: "重新整理",
            more: "更多頁面操作",
        },
        _ => PageMenuLabels {
            page: "Page",
            home: "Home",
            back: "Back",
            forward: "Forward",
            reload: "Reload",
            more: "More page actions",
        },
    }
}

fn page_menu(app: &AppHandle) -> tauri::Result<Submenu<tauri::Wry>> {
    let labels = page_menu_labels();
    let item = |id, title, icon, shortcut| {
        IconMenuItem::with_id_and_native_icon(app, id, title, true, Some(icon), Some(shortcut))
    };
    Submenu::with_items(
        app,
        labels.page,
        true,
        &[
            &item(GO_HOME, labels.home, NativeIcon::Home, "Cmd+Shift+H")?,
            &PredefinedMenuItem::separator(app)?,
            &item(GO_BACK, labels.back, NativeIcon::GoLeft, "Cmd+BracketLeft")?,
            &item(
                GO_FORWARD,
                labels.forward,
                NativeIcon::GoRight,
                "Cmd+BracketRight",
            )?,
            &PredefinedMenuItem::separator(app)?,
            &item(
                RELOAD,
                labels.reload,
                NativeIcon::RefreshFreestanding,
                "Cmd+R",
            )?,
        ],
    )
}

pub(super) fn native_page_menu(mtm: MainThreadMarker) -> Option<Retained<NSMenu>> {
    let title = NSString::from_str(page_menu_labels().page);
    NSApplication::sharedApplication(mtm)
        .mainMenu()?
        .itemWithTitle(&title)?
        .submenu()
}

pub fn install(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle();
    let menu = Menu::default(handle)?;
    menu.insert(&page_menu(handle)?, 4)?;
    app.set_menu(menu)?;
    handle.run_on_main_thread(|| {
        let Some(menu) = MainThreadMarker::new().and_then(native_page_menu) else {
            return;
        };
        for item in menu.itemArray().iter() {
            if item.image().is_some() && item.respondsToSelector(sel!(setPreferredImageVisibility:))
            {
                // macOS 27 defaults to hiding menu icons. The SDK defines Visible as 1.
                let _: () = unsafe { msg_send![&*item, setPreferredImageVisibility: 1isize] };
            }
        }
    })?;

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
    if !matches!(id, GO_HOME | GO_BACK | GO_FORWARD | RELOAD) {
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

    let _ = window.with_webview(move |webview| {
        // Tauri supplies the live WKWebView on the main thread.
        let page = unsafe { &*webview.inner().cast::<WKWebView>() };
        unsafe {
            match event.id().as_ref() {
                GO_BACK => page.goBack(),
                GO_FORWARD => page.goForward(),
                RELOAD => page.reload(),
                _ => None,
            }
        };
    });
}

pub fn shows_more_button(url: &Url) -> bool {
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
