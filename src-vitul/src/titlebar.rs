use std::ffi::c_void;
use std::sync::Arc;

use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel, ClassType, DefinedClass, DowncastTarget, MainThreadOnly,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSCellImagePosition, NSColor, NSControl, NSEvent, NSFont,
    NSFontWeightMedium, NSImage, NSImageSymbolConfiguration, NSLayoutAttribute, NSResponder,
    NSTitlebarAccessoryViewController, NSTitlebarSeparatorStyle, NSView, NSWindow, NSWindowButton,
    NSWindowStyleMask,
};
use objc2_foundation::{
    ns_string, NSEdgeInsets, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use objc2_web_kit::{WKNavigationDelegate, WKWebView};
use tauri::{TitleBarStyle, Url, WebviewWindow, WindowEvent};

use crate::external::LinkRouter;

const HOME_BUTTON_WIDTH: f64 = 28.0;
const HOME_BUTTON_RIGHT_MARGIN: f64 = 10.0;
const WINDOW_RESIZE_MARGIN: f64 = 5.0;

pub fn install(window: &WebviewWindow, router: Arc<LinkRouter>, popup: bool) -> tauri::Result<()> {
    let home_window = window.clone();
    window.with_webview(move |webview| {
        // Tauri supplies live AppKit and WebKit handles on the main thread.
        let (native, page) = unsafe {
            (
                &*webview.ns_window().cast::<NSWindow>(),
                &*webview.inner().cast::<WKWebView>(),
            )
        };
        if native.respondsToSelector(sel!(setTitlebarSeparatorStyle:)) {
            native.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        }

        let overlay = page.respondsToSelector(sel!(setObscuredContentInsets:));
        if overlay {
            crate::shade::install(native, titlebar_height(native));
            add_drag_region(native);
            set_inset(native, page);
        } else {
            // Older WebKit versions need a separate title-bar area to keep controls reachable.
            let _ = home_window.set_title_bar_style(TitleBarStyle::Transparent);
        }
        let browser_navigation = crate::external::install(page, router, popup);
        add_home_button(native, page, home_window, overlay, browser_navigation);
        crate::loading::install(native, page, titlebar_height(native), overlay);
        crate::shade::install_scripts(page);
    })?;

    let resized_window = window.clone();
    window.on_window_event(move |event| {
        if matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        ) {
            update_inset(&resized_window);
        }
    });

    Ok(())
}

fn update_inset(window: &WebviewWindow) {
    let _ = window.with_webview(|webview| {
        // The handles are valid for the duration of this main-thread callback.
        let (native, page) = unsafe {
            (
                &*webview.ns_window().cast::<NSWindow>(),
                &*webview.inner().cast::<WKWebView>(),
            )
        };
        if page.respondsToSelector(sel!(setObscuredContentInsets:)) {
            set_inset(native, page);
        }
    });
}

pub(super) fn set_inset(window: &NSWindow, page: &WKWebView) {
    let top = if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
        if should_show_home_button(page) || unsafe { page.isLoading() } {
            32.0
        } else {
            0.0
        }
    } else {
        titlebar_height(window)
    };

    // WebKit 26+ keeps fixed page controls below the title-bar area while painting behind it.
    let insets = NSEdgeInsets {
        top,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    };
    let _: () = unsafe { msg_send![page, setObscuredContentInsets: insets] };
    crate::shade::set_visible(window, top > 0.0);
}

fn titlebar_height(window: &NSWindow) -> f64 {
    let layout = window.contentLayoutRect();
    (window.frame().size.height - layout.origin.y - layout.size.height).max(0.0)
}

pub(super) fn find_titlebar_view<T: DowncastTarget>(window: &NSWindow) -> Option<Retained<T>> {
    let overlay_view = window.contentView().and_then(|content| {
        content
            .subviews()
            .iter()
            .find_map(|view| view.downcast::<T>().ok())
    });
    overlay_view.or_else(|| {
        window
            .titlebarAccessoryViewControllers()
            .iter()
            .find_map(|accessory| accessory.view().downcast::<T>().ok())
    })
}

pub(super) fn set_home_button_color(window: &NSWindow, color: &NSColor) {
    if let Some(button) = find_titlebar_view::<HomeButton>(window) {
        button.setContentTintColor(Some(color));
    }
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct TitlebarDragView;

    impl TitlebarDragView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|_| {
                let Some((window, content)) = self.window().zip(unsafe { self.superview() }) else {
                    return false;
                };
                if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
                    return false;
                }
                // Keep the native buttons clickable while allowing drags between them.
                ![
                    NSWindowButton::CloseButton,
                    NSWindowButton::MiniaturizeButton,
                    NSWindowButton::ZoomButton,
                ]
                .into_iter()
                .filter_map(|kind| window.standardWindowButton(kind))
                .any(|button| {
                    let location = button.convertPoint_fromView(point, Some(&content));
                    !button.isHiddenOrHasHiddenAncestor()
                        && button.mouse_inRect(location, button.bounds())
                })
            })
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            // Start the drag on the same press that activates the window.
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        }
    }
);

fn add_drag_region(window: &NSWindow) {
    let Some(content) = window.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let height = titlebar_height(window);
    // Keep the outer resize edges clear. The home button is added above this view.
    let frame = NSRect::new(
        NSPoint::new(
            bounds.origin.x + WINDOW_RESIZE_MARGIN,
            bounds.origin.y + bounds.size.height - height,
        ),
        NSSize::new(
            (bounds.size.width - 2.0 * WINDOW_RESIZE_MARGIN).max(0.0),
            (height - WINDOW_RESIZE_MARGIN).max(0.0),
        ),
    );
    let drag_view = TitlebarDragView::alloc(window.mtm()).set_ivars(());
    let drag_view: Retained<TitlebarDragView> =
        unsafe { msg_send![super(drag_view), initWithFrame: frame] };
    drag_view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
    );
    content.addSubview(&drag_view);
}

fn should_show_home_button(page: &WKWebView) -> bool {
    page_url(page).is_some_and(|url| crate::navigation::shows_home_button(&url))
}

pub(super) fn page_url(page: &WKWebView) -> Option<Url> {
    unsafe { page.URL() }
        .and_then(|url| url.absoluteString())
        .and_then(|url| url.to_string().parse::<Url>().ok())
}

struct HomeButtonState {
    page: Retained<WKWebView>,
    window: WebviewWindow,
    // WebKit keeps its navigation delegate weakly; retain it for the lifetime of this window.
    _browser_navigation: Option<Retained<ProtocolObject<dyn WKNavigationDelegate>>>,
}

define_class!(
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HomeButtonState]
    struct HomeButton;

    impl HomeButton {
        #[unsafe(method(returnToHome:))]
        fn return_to_home(&self, _sender: &AnyObject) {
            crate::navigation::go_home(&self.ivars().window);
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn page_changed(
            &self,
            _key: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&AnyObject>,
            _context: *mut c_void,
        ) {
            let page = &self.ivars().page;
            self.setHidden(!should_show_home_button(page));
            if let Some(window) = self.window() {
                if window.styleMask().contains(NSWindowStyleMask::FullScreen)
                    && page.respondsToSelector(sel!(setObscuredContentInsets:))
                {
                    set_inset(&window, page);
                }
            }
        }
    }
);

impl Drop for HomeButton {
    fn drop(&mut self) {
        unsafe {
            self.ivars()
                .page
                .removeObserver_forKeyPath(self, ns_string!("URL"))
        };
    }
}

fn add_home_button(
    native: &NSWindow,
    page: &WKWebView,
    window: WebviewWindow,
    overlay: bool,
    browser_navigation: Option<Retained<ProtocolObject<dyn WKNavigationDelegate>>>,
) {
    let Some(content) = native.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let height = HOME_BUTTON_WIDTH;
    let top_margin = ((titlebar_height(native) - height) / 2.0).max(2.0);
    let frame = NSRect::new(
        if overlay {
            NSPoint::new(
                bounds.origin.x + bounds.size.width - HOME_BUTTON_WIDTH - HOME_BUTTON_RIGHT_MARGIN,
                bounds.origin.y + bounds.size.height - height - top_margin,
            )
        } else {
            NSPoint::ZERO
        },
        NSSize::new(HOME_BUTTON_WIDTH, height),
    );
    let page = unsafe { Retained::retain(page as *const WKWebView as *mut WKWebView).unwrap() };
    let button = HomeButton::alloc(native.mtm()).set_ivars(HomeButtonState {
        page,
        window,
        _browser_navigation: browser_navigation,
    });
    let button: Retained<HomeButton> = unsafe { msg_send![super(button), initWithFrame: frame] };
    let label = ns_string!("回到主页");
    let symbol = NSImage::class()
        .metaclass()
        .responds_to(sel!(imageWithSystemSymbolName:accessibilityDescription:))
        .then(|| {
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("house"),
                Some(label),
            )
        })
        .flatten();
    if let Some(symbol) = symbol {
        // A 14-point house symbol has the same visible width as the 16-point webpage icons.
        let configuration =
            NSImageSymbolConfiguration::configurationWithPointSize_weight(14.0, unsafe {
                NSFontWeightMedium
            });
        let symbol = symbol
            .imageWithSymbolConfiguration(&configuration)
            .unwrap_or(symbol);
        button.setTitle(ns_string!(""));
        button.setImage(Some(&symbol));
        button.setImagePosition(NSCellImagePosition::ImageOnly);
    } else {
        button.setTitle(ns_string!("⌂"));
        button.setFont(Some(&NSFont::systemFontOfSize(17.0)));
    }
    button.setBordered(false);
    button.setToolTip(Some(label));
    let ink = 13.0 / 255.0;
    button.setContentTintColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        ink, ink, ink, 1.0,
    )));
    unsafe {
        let _: () = msg_send![&button, setAccessibilityLabel: label];
        button.setTarget(Some(&button));
        button.setAction(Some(sel!(returnToHome:)));
        button.ivars().page.addObserver_forKeyPath_options_context(
            &button,
            ns_string!("URL"),
            NSKeyValueObservingOptions::Initial,
            std::ptr::null_mut(),
        );
    }

    if overlay {
        button.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&button);
    } else {
        let accessory = NSTitlebarAccessoryViewController::new(native.mtm());
        accessory.setLayoutAttribute(NSLayoutAttribute::Right);
        accessory.setView(&button);
        native.addTitlebarAccessoryViewController(&accessory);
    }
}
