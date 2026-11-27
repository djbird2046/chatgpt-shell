use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use block2::Block;
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{ns_string, NSArray, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKWebView,
};
use tauri::Url;

use crate::navigation::{is_chatgpt_site, is_external_link, is_sign_in_path};

#[derive(Default)]
pub struct LinkRouter {
    signing_in: AtomicBool,
}

impl LinkRouter {
    fn stays_for_sign_in(&self, url: &Url) -> bool {
        if url.scheme() != "https" || url.port().is_some() {
            return false;
        }
        match url.host_str() {
            Some("auth.openai.com" | "auth0.openai.com") => true,
            Some(
                "accounts.google.com"
                | "appleid.apple.com"
                | "account.apple.com"
                | "login.live.com"
                | "login.microsoftonline.com",
            ) => self.signing_in.load(Ordering::Relaxed),
            _ => false,
        }
    }

    pub fn open_externally(&self, url: &Url) -> bool {
        if !is_external_link(url) || self.stays_for_sign_in(url) {
            return false;
        }
        open_default_browser(url);
        true
    }

    fn record_navigation(&self, url: &Url) {
        if is_chatgpt_site(url) {
            self.signing_in
                .store(is_sign_in_path(url), Ordering::Relaxed);
        } else if self.stays_for_sign_in(url) {
            self.signing_in.store(true, Ordering::Relaxed);
        }
    }

    pub fn for_popup(&self, url: &Url) -> Self {
        Self {
            signing_in: AtomicBool::new(
                self.signing_in.load(Ordering::Relaxed) || self.stays_for_sign_in(url),
            ),
        }
    }
}

fn open_default_browser(url: &Url) {
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url.as_str())) else {
        return;
    };
    let workspace = NSWorkspace::sharedWorkspace();
    // Resolve the browser for a generic HTTPS URL. Site-specific app associations must not
    // send links such as apps.apple.com to another native app.
    if workspace
        .respondsToSelector(sel!(openURLs:withApplicationAtURL:configuration:completionHandler:))
    {
        let https = NSURL::URLWithString(ns_string!("https://example.com/")).unwrap();
        if let Some(browser) = workspace.URLForApplicationToOpenURL(&https) {
            workspace.openURLs_withApplicationAtURL_configuration_completionHandler(
                &NSArray::from_slice(&[&*url]),
                &browser,
                &NSWorkspaceOpenConfiguration::configuration(),
                None,
            );
            return;
        }
    }
    workspace.openURL(&url);
}

struct BrowserNavigationState {
    original: Retained<ProtocolObject<dyn WKNavigationDelegate>>,
    router: Arc<LinkRouter>,
    popup: bool,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BrowserNavigationState]
    struct BrowserNavigation;

    unsafe impl NSObjectProtocol for BrowserNavigation {}

    unsafe impl WKNavigationDelegate for BrowserNavigation {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, page: &WKWebView, action: &WKNavigationAction, handler: &Block<dyn Fn(WKNavigationActionPolicy)>) {
            // WebKit also calls this for embedded frames. Only reroute top-level page loads.
            if unsafe { action.targetFrame().is_some_and(|frame| frame.isMainFrame()) } {
                let request = unsafe { action.request() };
                if let Some(url) = request.URL().and_then(|url| url.absoluteString())
                    .and_then(|url| url.to_string().parse::<Url>().ok()) {
                    let router = &self.ivars().router;
                    let is_get = request.HTTPMethod().is_none_or(|method| method.isEqualToString(ns_string!("GET")));
                    if is_get && router.open_externally(&url) {
                        handler.call((WKNavigationActionPolicy::Cancel,));
                        // A new window opened at about:blank has nothing to keep in the app.
                        if self.ivars().popup && unsafe { page.URL() }.is_none_or(|url| {
                            url.scheme().is_some_and(|scheme| scheme.isEqualToString(ns_string!("about")))
                        }) {
                            if let Some(window) = page.window() { window.close(); }
                        }
                        return;
                    }
                    router.record_navigation(&url);
                }
            }
            unsafe { self.ivars().original.webView_decidePolicyForNavigationAction_decisionHandler(page, action, handler) };
        }
    }

    impl BrowserNavigation {
        #[unsafe(method(respondsToSelector:))]
        fn responds(&self, selector: Sel) -> bool {
            let local: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            local || self.ivars().original.respondsToSelector(selector)
        }

        #[unsafe(method_id(forwardingTargetForSelector:))]
        fn forward(&self, _selector: Sel) -> Retained<AnyObject> {
            // Preserve Wry's page-load, response and download callbacks.
            let original: &AnyObject = self.ivars().original.as_ref();
            unsafe { Retained::retain(original as *const AnyObject as *mut AnyObject).unwrap() }
        }
    }
);

pub fn install(
    page: &WKWebView,
    router: Arc<LinkRouter>,
    popup: bool,
) -> Option<Retained<ProtocolObject<dyn WKNavigationDelegate>>> {
    let original = unsafe { page.navigationDelegate() }?;
    let delegate = BrowserNavigation::alloc(page.mtm()).set_ivars(BrowserNavigationState {
        original,
        router,
        popup,
    });
    let delegate: Retained<BrowserNavigation> = unsafe { msg_send![super(delegate), init] };
    let delegate = ProtocolObject::from_retained(delegate);
    unsafe { page.setNavigationDelegate(Some(&delegate)) };
    Some(delegate)
}
