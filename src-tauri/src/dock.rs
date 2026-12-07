//! The macOS Dock icon: its right-click menu and its badge. `muon_core::dock`
//! decides what they show; this draws the menu when macOS asks for it, sets
//! the badge, and hands clicks to the window.
//!
//! Tauri has no Dock menu API, so the menu comes from the AppKit delegate
//! method `applicationDockMenu:`, added to the delegate tao installs. macOS
//! calls it each time the menu opens, so the menu is built then, from the
//! latest state, and never goes stale.

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use muda::{ContextMenu, Menu, MenuItem, PredefinedMenuItem};
use muon_core::dock::{BADGE_SETTING, DockAction, DockItem, DockState};
use muon_core::protocol::{AgentId, EngineEvent, Millis, now_ms};
use muon_core::{Engine, Envelope, EventSink};
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Must match DOCK_COMMAND in src/features/dock/dock-commands.ts.
const DOCK_COMMAND: &str = "muon://dock-command";
/// While agents change status quickly, the badge changes at most this often.
const BADGE_THROTTLE: Duration = Duration::from_millis(500);

/// What the AppKit callback builds the menu from.
struct Shared {
    state: Arc<Mutex<DockState>>,
    engine: Engine,
    /// Asks the badge to update.
    nudge: Sender<()>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

thread_local! {
    /// The menu last handed to AppKit, which doesn't keep it alive itself.
    /// The next one replaces it.
    static SHOWN: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

/// Passes every event to the window's sink, and folds it into the Dock's state.
struct Sink {
    inner: Arc<dyn EventSink>,
    state: Arc<Mutex<DockState>>,
    nudge: Sender<()>,
}

impl EventSink for Sink {
    fn emit(&self, envelope: &Envelope) {
        let changed = self.state.lock().expect("dock state").apply(envelope);
        if changed {
            // Fails only once the badge thread is gone, when Muon quits.
            let _ = self.nudge.send(());
        }
        self.inner.emit(envelope);
    }

    fn engine_event(&self, event: &EngineEvent) {
        if self.state.lock().expect("dock state").apply_engine(event) {
            let _ = self.nudge.send(());
        }
        self.inner.engine_event(event);
    }
}

/// The Dock's state until the engine is open; see [`Tracker::install`].
pub struct Tracker {
    state: Arc<Mutex<DockState>>,
    nudge: Sender<()>,
    nudges: Receiver<()>,
}

/// Wraps the window's sink so the Dock sees every event, from the history
/// replayed at launch on.
pub fn observe(inner: Arc<dyn EventSink>) -> (Arc<dyn EventSink>, Tracker) {
    let state = Arc::new(Mutex::new(DockState::default()));
    let (nudge, nudges) = mpsc::channel();
    let sink = Sink {
        inner,
        state: state.clone(),
        nudge: nudge.clone(),
    };
    let tracker = Tracker {
        state,
        nudge,
        nudges,
    };
    (Arc::new(sink), tracker)
}

impl Tracker {
    /// Adds the Dock menu and starts keeping the badge current. Call once,
    /// on the main thread, after the app has finished launching (in `setup`).
    pub fn install(self, app: &AppHandle, engine: Engine) {
        let Tracker {
            state,
            nudge,
            nudges,
        } = self;
        let app = app.clone();
        let badge_state = state.clone();
        let badge_engine = engine.clone();
        let spawned = std::thread::Builder::new()
            .name("dock-badge".into())
            .spawn(move || follow_badge(&app, &badge_state, &badge_engine, &nudges));
        if let Err(e) = spawned {
            tracing::warn!("couldn't start the Dock badge: {e}");
        }
        let _ = nudge.send(());
        if SHARED
            .set(Shared {
                state,
                engine,
                nudge,
            })
            .is_err()
        {
            tracing::warn!("the Dock menu was installed twice");
            return;
        }
        // SAFETY: on the main thread, as `setup` runs, with tao's delegate set.
        unsafe { add_dock_menu_method() };
    }
}

/// Updates the badge now, for when its setting may have changed.
pub fn refresh() {
    if let Some(shared) = SHARED.get() {
        let _ = shared.nudge.send(());
    }
}

/// Counts and lists only `threads` as waiting on you: the window works out
/// which waiting threads you may answer.
pub fn set_waiting_on_you(threads: HashSet<AgentId>) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let changed = shared
        .state
        .lock()
        .expect("dock state")
        .set_waiting_on_you(threads);
    if changed {
        let _ = shared.nudge.send(());
    }
}

/// Shows the window and asks the UI to do what a Dock menu item stands for.
/// Returns `false` for items of other menus.
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str) -> bool {
    let Some(action) = DockAction::from_id(id) else {
        return false;
    };
    // The window, not `get_webview_window`: with browser pages in it, it
    // holds several webviews and is no longer a "webview window".
    if let Some(window) = app.get_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Err(e) = app.emit(DOCK_COMMAND, &action) {
        tracing::warn!("failed to send a Dock menu command: {e}");
    }
    true
}

/// Shows how many threads and people are waiting on you, or nothing at zero or with the setting off.
/// Wakes when a join request lapses, too, to drop it.
fn follow_badge(app: &AppHandle, state: &Mutex<DockState>, engine: &Engine, nudges: &Receiver<()>) {
    let mut shown = None;
    let mut lapse = None;
    while woken(nudges, lapse) {
        std::thread::sleep(BADGE_THROTTLE);
        while nudges.try_recv().is_ok() {}
        let now = now_ms();
        let (waiting, next) = {
            let state = state.lock().expect("dock state");
            (state.badge_count(now), state.next_lapse(now))
        };
        lapse = next;
        let badge = (waiting > 0 && engine.preference_on(BADGE_SETTING)).then_some(waiting as i64);
        if badge == shown {
            continue;
        }
        let Some(window) = app.get_window("main") else {
            continue;
        };
        match window.set_badge_count(badge) {
            Ok(()) => shown = badge,
            Err(e) => tracing::warn!("couldn't set the Dock badge: {e}"),
        }
    }
}

/// Waits for a nudge, or until `lapse` when a join request lapses then.
/// `false` once the nudges stop, when Muon quits.
fn woken(nudges: &Receiver<()>, lapse: Option<Millis>) -> bool {
    match lapse {
        Some(at) => {
            let wait = Duration::from_millis(at.saturating_sub(now_ms()));
            nudges.recv_timeout(wait) != Err(RecvTimeoutError::Disconnected)
        }
        None => nudges.recv().is_ok(),
    }
}

/// Gives the app delegate tao installed an `applicationDockMenu:` method.
/// AppKit notes which methods a delegate has when it's set, so it's set again.
///
/// # Safety
/// Call on the main thread, once the app's delegate is set.
unsafe fn add_dock_menu_method() {
    type DockMenuFn = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let Some(delegate_ref) = delegate.as_ref() else {
            tracing::warn!("no app delegate, so no Dock menu");
            return;
        };
        let class: *mut AnyClass = (delegate_ref.class() as *const AnyClass).cast_mut();
        let imp = std::mem::transmute::<DockMenuFn, Imp>(dock_menu);
        let added =
            objc2::ffi::class_addMethod(class, sel!(applicationDockMenu:), imp, c"@@:@".as_ptr());
        if !added.as_bool() {
            tracing::warn!("the app delegate already has a Dock menu");
            return;
        }
        let _: () = msg_send![app, setDelegate: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![app, setDelegate: delegate];
    }
}

/// `-[NSApplicationDelegate applicationDockMenu:]`: the menu, built from the
/// state now. Runs on the main thread, as AppKit calls it.
extern "C-unwind" fn dock_menu(_: &AnyObject, _: Sel, _: *mut AnyObject) -> *mut AnyObject {
    let Some(shared) = SHARED.get() else {
        return std::ptr::null_mut();
    };
    let projects = shared.engine.projects();
    let Ok(items) = shared.state.lock().map(|state| state.menu(&projects)) else {
        return std::ptr::null_mut();
    };
    match build(&items) {
        Ok(menu) => {
            let ns_menu = menu.ns_menu().cast::<AnyObject>();
            SHOWN.with(|shown| *shown.borrow_mut() = Some(menu));
            ns_menu
        }
        Err(e) => {
            tracing::warn!("couldn't build the Dock menu: {e}");
            std::ptr::null_mut()
        }
    }
}

fn build(items: &[DockItem]) -> muda::Result<Menu> {
    let menu = Menu::new();
    for item in items {
        match item {
            DockItem::Action { action, label } => {
                menu.append(&MenuItem::with_id(action.id(), escape(label), true, None))?
            }
            DockItem::Note(text) => menu.append(&MenuItem::new(escape(text), false, None))?,
            DockItem::Separator => menu.append(&PredefinedMenuItem::separator())?,
        }
    }
    Ok(menu)
}

/// muda reads `&` as marking a shortcut letter and drops it; `&&` is a plain `&`.
fn escape(label: &str) -> String {
    label.replace('&', "&&")
}
