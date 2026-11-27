use std::{cell::Cell, ffi::c_void, ptr::NonNull, time::Instant};

use block2::RcBlock;
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::AnyObject,
    sel, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSLayoutAttribute, NSResponder,
    NSTitlebarAccessoryViewController, NSView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    ns_string, NSArray, NSKeyValueObservingOptions, NSNumber, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSTimer,
};
use objc2_quartz_core::{CAKeyframeAnimation, CALayer, CAMediaTiming};
use objc2_web_kit::WKWebView;

const DOT_SIZE: f64 = 5.0;
const DOT_SPACING: f64 = 9.0;
const WIDTH: f64 = 36.0;
const HEIGHT: f64 = 18.0;
const SIGN_IN_HANDOFF_TIMEOUT: f64 = 12.0;

struct LoadingState {
    page: Retained<WKWebView>,
    dots: [Retained<CALayer>; 3],
    sign_in_started: Cell<Option<Instant>>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = LoadingState]
    struct LoadingIndicator;

    impl LoadingIndicator {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> { None }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn loading_changed(
            &self,
            _key: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&AnyObject>,
            _context: *mut c_void,
        ) {
            self.refresh();
        }
    }
);

impl LoadingIndicator {
    fn refresh(&self) {
        let page = &self.ivars().page;
        let waiting_for_sign_in = self.is_waiting_for_sign_in();
        let loading = waiting_for_sign_in || unsafe { page.isLoading() };
        let hidden = !loading;
        if self.isHidden() == hidden {
            return;
        }
        self.setHidden(hidden);
        self.update_dots(loading);
        if let Some(window) = page.window() {
            if window.styleMask().contains(NSWindowStyleMask::FullScreen)
                && page.respondsToSelector(sel!(setObscuredContentInsets:))
            {
                crate::titlebar::set_inset(&window, page);
            }
        }
    }

    fn is_waiting_for_sign_in(&self) -> bool {
        let state = self.ivars();
        let handoff = crate::titlebar::page_url(&state.page).is_some_and(|url| {
            crate::navigation::is_chatgpt_site(&url)
                && url.path().trim_end_matches('/') == "/auth/login_with"
        });
        if !handoff {
            state.sign_in_started.set(None);
            return false;
        }
        if let Some(started) = state.sign_in_started.get() {
            return started.elapsed().as_secs_f64() < SIGN_IN_HANDOFF_TIMEOUT;
        }

        // WebKit can become idle while ChatGPT's blank login handoff prepares the next navigation.
        state.sign_in_started.set(Some(Instant::now()));
        let indicator = Weak::new(self);
        let timeout = RcBlock::new(move |_: NonNull<NSTimer>| {
            if let Some(indicator) = indicator.load() {
                indicator.refresh();
            }
        });
        unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                SIGN_IN_HANDOFF_TIMEOUT,
                false,
                &timeout,
            )
        };
        true
    }

    fn update_dots(&self, loading: bool) {
        let animated =
            loading && !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        for (index, dot) in self.ivars().dots.iter().enumerate() {
            dot.removeAllAnimations();
            dot.setOpacity(if animated { 0.25 } else { 0.6 });
            if animated {
                let mut opacities = [0.25; 7];
                opacities[2 * index + 1] = 0.9;
                let values = opacities.map(NSNumber::numberWithDouble);
                let values = values.each_ref().map(|number| -> &AnyObject { number });
                let pulse = CAKeyframeAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
                unsafe { pulse.setValues(Some(&NSArray::from_slice(&values))) };
                pulse.setDuration(1.8);
                pulse.setRepeatCount(f32::INFINITY);
                dot.addAnimation_forKey(&pulse, Some(ns_string!("loadingPulse")));
            }
        }
    }
}

impl Drop for LoadingIndicator {
    fn drop(&mut self) {
        unsafe {
            let page = &self.ivars().page;
            for key in [ns_string!("URL"), ns_string!("loading")] {
                page.removeObserver_forKeyPath(self, key);
            }
        };
    }
}

pub(super) fn set_dot_color(window: &NSWindow, color: &NSColor) {
    if let Some(indicator) = crate::titlebar::find_titlebar_view::<LoadingIndicator>(window) {
        let color = color.CGColor();
        for dot in &indicator.ivars().dots {
            dot.setBackgroundColor(Some(&color));
        }
    }
}

pub fn install(window: &NSWindow, page: &WKWebView, titlebar_height: f64, overlay: bool) {
    let Some(content) = window.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let band_height = if titlebar_height > 0.0 {
        titlebar_height
    } else {
        32.0
    };
    let origin = if overlay {
        NSPoint::new(
            bounds.origin.x + (bounds.size.width - WIDTH) / 2.0,
            bounds.origin.y + bounds.size.height - (band_height + HEIGHT) / 2.0,
        )
    } else {
        NSPoint::ZERO
    };
    let frame = NSRect::new(origin, NSSize::new(WIDTH, HEIGHT));
    let dots = std::array::from_fn(|index| {
        let dot = CALayer::layer();
        dot.setFrame(NSRect::new(
            NSPoint::new(
                (WIDTH - DOT_SIZE) / 2.0 + (index as f64 - 1.0) * DOT_SPACING,
                (HEIGHT - DOT_SIZE) / 2.0,
            ),
            NSSize::new(DOT_SIZE, DOT_SIZE),
        ));
        dot.setBackgroundColor(Some(&NSColor::labelColor().CGColor()));
        dot.setCornerRadius(DOT_SIZE / 2.0);
        dot
    });
    let page = unsafe { Retained::retain(page as *const WKWebView as *mut WKWebView).unwrap() };
    let indicator = LoadingIndicator::alloc(window.mtm()).set_ivars(LoadingState {
        page,
        dots,
        sign_in_started: Cell::new(None),
    });
    let indicator: Retained<LoadingIndicator> =
        unsafe { msg_send![super(indicator), initWithFrame: frame] };
    indicator.setWantsLayer(true);
    if let Some(layer) = indicator.layer() {
        for dot in &indicator.ivars().dots {
            layer.addSublayer(dot);
        }
    }
    indicator.setHidden(true);
    unsafe {
        let _: () = msg_send![&indicator, setAccessibilityElement: true];
        let _: () = msg_send![&indicator, setAccessibilityRole: ns_string!("AXProgressIndicator")];
        let _: () = msg_send![&indicator, setAccessibilityLabel: ns_string!("正在加载页面")];
    }
    if overlay {
        indicator.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewMaxXMargin
                | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        content.addSubview(&indicator);
    } else {
        let accessory = NSTitlebarAccessoryViewController::new(window.mtm());
        accessory.setLayoutAttribute(NSLayoutAttribute::Right);
        accessory.setView(&indicator);
        window.addTitlebarAccessoryViewController(&accessory);
    }
    unsafe {
        let page = &indicator.ivars().page;
        page.addObserver_forKeyPath_options_context(
            &indicator,
            ns_string!("URL"),
            NSKeyValueObservingOptions::empty(),
            std::ptr::null_mut(),
        );
        page.addObserver_forKeyPath_options_context(
            &indicator,
            ns_string!("loading"),
            NSKeyValueObservingOptions::Initial,
            std::ptr::null_mut(),
        );
    }
}
