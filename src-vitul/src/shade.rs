use objc2::{define_class, msg_send, rc::Retained, runtime::ProtocolObject, sel, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSColor, NSResponder, NSView, NSWindow};
use objc2_foundation::{
    ns_string, NSArray, NSNumber, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView,
};
use tauri::Url;

use crate::titlebar::{find_titlebar_view, page_url, set_home_button_color};

const SCRIPT: &str = concat!(
    include_str!("page-focus.js"),
    "\n",
    include_str!("titlebar-shade.js")
);

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    struct TitlebarShade;

    impl TitlebarShade {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct ShadeHandler;

    unsafe impl NSObjectProtocol for ShadeHandler {}

    unsafe impl WKScriptMessageHandler for ShadeHandler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let (frame, page, body) =
                unsafe { (message.frameInfo(), message.webView(), message.body()) };
            if !unsafe { frame.isMainFrame() } {
                return;
            }
            let Some(page) = page else { return };
            let Some(current) = page_url(&page) else {
                return;
            };
            let source = unsafe { frame.request() }
                .URL()
                .and_then(|url| url.absoluteString())
                .and_then(|url| url.to_string().parse::<Url>().ok());
            if !matches!(current.scheme(), "http" | "https")
                || !source.is_some_and(|url| url.origin() == current.origin())
            {
                return;
            }

            let Ok(colors) = body.downcast::<NSArray>() else {
                return;
            };
            let mut components = [0.0; 4];
            if colors.count() != components.len() {
                return;
            }
            for (value, component) in colors.iter().zip(&mut components) {
                let Ok(value) = value.downcast::<NSNumber>() else {
                    return;
                };
                *component = value.doubleValue();
            }
            let [red, green, blue, opacity] = components;
            if ![red, green, blue]
                .iter()
                .all(|value| (0.0..=255.0).contains(value))
                || !(0.0..=1.0).contains(&opacity)
            {
                return;
            }
            if let Some(window) = page.window() {
                set_appearance(&window, [red, green, blue], opacity);
            }
        }
    }
);

pub fn install(window: &NSWindow, height: f64) {
    let Some(content) = window.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let frame = NSRect::new(
        NSPoint::new(
            bounds.origin.x,
            bounds.origin.y + bounds.size.height - height,
        ),
        NSSize::new(bounds.size.width, height),
    );
    let shade = TitlebarShade::alloc(window.mtm()).set_ivars(());
    let shade: Retained<TitlebarShade> = unsafe { msg_send![super(shade), initWithFrame: frame] };
    shade.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
    );
    shade.setWantsLayer(true);
    content.addSubview(&shade);
}

pub fn install_scripts(page: &WKWebView) {
    if !page.respondsToSelector(sel!(evaluateJavaScript:inFrame:inContentWorld:completionHandler:))
    {
        return;
    }
    // The native message handler is reachable only from this isolated WebKit world.
    let controller = unsafe { page.configuration().userContentController() };
    let source = NSString::from_str(SCRIPT);
    let world =
        unsafe { WKContentWorld::worldWithName(ns_string!("ChatGPT.WindowShade"), page.mtm()) };
    let already_installed = unsafe { controller.userScripts() }
        .iter()
        .any(|script| unsafe { script.source() }.isEqualToString(&source));
    unsafe {
        if !already_installed {
            let handler = ShadeHandler::alloc(page.mtm()).set_ivars(());
            let handler: Retained<ShadeHandler> = msg_send![super(handler), init];
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*handler),
                &world,
                ns_string!("windowShade"),
            );
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(page.mtm()),
                &source,
                WKUserScriptInjectionTime::AtDocumentEnd,
                true,
                &world,
            );
            controller.addUserScript(&script);
        }
        // Cover the first document if the initial navigation has already started.
        page.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &source, None, &world, None,
        );
    }
}

fn set_appearance(window: &NSWindow, background: [f64; 3], opacity: f64) {
    let [red, green, blue] = background.map(|component| component * (1.0 - opacity) / 255.0);
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0);
    if let Some(view) = find_titlebar_view::<TitlebarShade>(window) {
        if let Some(layer) = view.layer() {
            layer.setBackgroundColor(Some(&color.CGColor()));
        }
    } else {
        window.setBackgroundColor(Some(&color));
    }

    let is_dark = 0.2126 * red + 0.7152 * green + 0.0722 * blue < 0.5;
    let ink = if is_dark { 1.0 } else { 13.0 / 255.0 };
    let foreground = NSColor::colorWithSRGBRed_green_blue_alpha(ink, ink, ink, 1.0);
    set_home_button_color(window, &foreground);
    crate::loading::set_dot_color(window, &foreground);
}

pub fn set_visible(window: &NSWindow, visible: bool) {
    if let Some(view) = find_titlebar_view::<TitlebarShade>(window) {
        view.setHidden(!visible);
    }
}
