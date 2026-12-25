//! Screen readers (Narrator, NVDA) and other tools that read a window through UI Automation: the controls declared by
//! `parts` and the texts an app draws, given as a flat list of elements under the window, in the order they are drawn.
//!
//! Nothing is kept until a tool asks for the window (`WM_GETOBJECT`): from then on each image leaves its list here.
//! Elements find themselves again by their key, so one that is gone answers "not available". All calls arrive on the
//! interface's thread (`ProviderOptions_UseComThreading`); a press asked by a tool is posted to the window, which does it
//! as for the keyboard.

// (the names Windows gives its constants)
#![allow(non_upper_case_globals)]

use super::{
    geom::{Pt, Rect, pt},
    parts::{Node, Role},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY},
            Ole::{SafeArrayCreateVector, SafeArrayPutElement},
            Variant::{VARIANT, VT_I4},
        },
        UI::{
            Accessibility::*,
            WindowsAndMessaging::{GetWindowTextW, OBJID_CLIENT, PostMessageW},
        },
    },
    core::{BSTR, Error, IUnknown, Interface, PCWSTR, Result, implement},
};

/// Messages to the window: press the control whose key is in WPARAM; put the keyboard on it.
pub(crate) const WM_PRESS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 5;
pub(crate) const WM_FOCUS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 6;

static ON: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Tree {
    nodes: Vec<Node>,
    focus: Option<u64>,
    scale: f32,
}

thread_local! {
    static TREES: RefCell<HashMap<isize, Tree>> = RefCell::new(HashMap::new());
}

/// A tool reads this program's windows.
pub(crate) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

fn gone() -> Error {
    Error::from_hresult(windows::core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

/// What a reader is told of the controls of an image: those with a name, on screen, above `floor`. One per key: a reader
/// goes from a control to the next by its key, and with the same key twice it would go round for ever (on the window's
/// own thread, which then never answers again). A tooltip that only gives whole the name of the control it is on is
/// left out: it would be read twice.
pub(crate) fn told(nodes: &[Node], floor: usize) -> Vec<Node> {
    let mut seen = std::collections::HashSet::new();
    let nodes = &nodes[floor.min(nodes.len())..];
    let again = |n: &Node| n.tip && n.role == Role::Text && nodes.iter().any(|o| o.key != n.key && !o.tip && o.name.contains(&n.name) && o.rect.contains(n.at));
    nodes
        .iter()
        .filter(|n| !again(n))
        .filter(|n| !n.name.is_empty() && n.clip.is_none_or(|c| !c.intersect(&n.rect).is_empty()))
        .filter(|n| seen.insert(n.key))
        .cloned()
        .collect()
}

/// The controls of the image just drawn (those a dialog covers are left out). Returns what tells the tools of it, to be
/// called when nothing of the window is held.
pub(crate) fn publish(hwnd: HWND, nodes: &[Node], floor: usize, focus: Option<u64>, scale: f32) -> Option<impl FnOnce() + use<>> {
    if !on() {
        return None;
    }
    let new = told(nodes, floor);
    // (a control on its way into sight: it has the keyboard for a reader once it can be asked about)
    let focus = focus.filter(|k| new.iter().any(|n| n.key == *k));
    let at = |nodes: &[Node]| nodes.iter().find(|n| Some(n.key) == focus).cloned();
    let now = at(&new);
    let (changed, moved, before) = TREES.with(|t| {
        let mut t = t.borrow_mut();
        let t = t.entry(hwnd.0 as isize).or_default();
        let before = at(&t.nodes).filter(|_| t.focus == focus);
        let changed = t.nodes.len() != new.len() || t.nodes.iter().zip(&new).any(|(a, b)| a.key != b.key);
        let moved = t.focus != focus;
        *t = Tree { nodes: new, focus, scale };
        (changed, moved, before)
    });
    Some(move || unsafe {
        if changed {
            let root: IRawElementProviderSimple = Root { hwnd: hwnd.0 as isize }.into();
            let mut id = [UiaAppendRuntimeId as i32, 0];
            let _ = UiaRaiseStructureChangedEvent(&root, StructureChangeType_ChildrenInvalidated, id.as_mut_ptr(), id.len() as i32);
        }
        if moved && let Some(key) = focus {
            let el: IRawElementProviderSimple = Element { hwnd: hwnd.0 as isize, key }.into();
            let _ = UiaRaiseAutomationEvent(&el, UIA_AutomationFocusChangedEventId);
        }
        // the control one is on says what it became: a switch turned, a slider moved, a button whose words change
        if let (Some(a), Some(b)) = (before, now) {
            let el: IRawElementProviderSimple = Element { hwnd: hwnd.0 as isize, key: b.key }.into();
            let tell = |id, old: VARIANT, new: VARIANT| {
                let _ = UiaRaiseAutomationPropertyChangedEvent(&el, id, &old, &new);
            };
            if full_name(&a) != full_name(&b) {
                tell(UIA_NamePropertyId, BSTR::from(full_name(&a)).into(), BSTR::from(full_name(&b)).into());
            }
            match b.role {
                _ if a.on == b.on => {}
                Role::Toggle => tell(UIA_ToggleToggleStatePropertyId, (a.on as i32).into(), (b.on as i32).into()),
                Role::Choice | Role::Tab | Role::Item => tell(UIA_SelectionItemIsSelectedPropertyId, a.on.into(), b.on.into()),
                _ => {}
            }
        }
    })
}

/// What a control is called: its name, and the value it shows.
fn full_name(n: &Node) -> String {
    if n.value.is_empty() { n.name.clone() } else { format!("{}, {}", n.name, n.value) }
}

/// The text field of Windows laid over a field of the image has no name of its own: it takes that of the frame.
pub(crate) fn name_edit(edit: HWND, name: &str) {
    thread_local! {
        static GIVEN: RefCell<HashMap<isize, String>> = RefCell::new(HashMap::new());
    }
    if !on() || GIVEN.with(|g| g.borrow().get(&(edit.0 as isize)).is_some_and(|n| n == name)) {
        return;
    }
    let words: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let all: Result<IAccPropServices> = CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER);
        if let Ok(p) = all {
            let _ = p.SetHwndPropStr(edit, OBJID_CLIENT.0 as u32, 0, PROPID_ACC_NAME, PCWSTR(words.as_ptr()));
        }
    }
    GIVEN.with(|g| g.borrow_mut().insert(edit.0 as isize, name.into()));
}

/// The answer to `WM_GETOBJECT` when it is UI Automation that asks. None: Windows answers.
/// `fill`: draws the window once, so that the first question finds its controls.
pub(crate) fn object(hwnd: HWND, wp: WPARAM, lp: LPARAM, fill: impl FnOnce()) -> Option<LRESULT> {
    if lp.0 as i32 != UiaRootObjectId {
        return None;
    }
    if !ON.swap(true, Ordering::Relaxed) || !TREES.with(|t| t.borrow().contains_key(&(hwnd.0 as isize))) {
        fill();
    }
    let root: IRawElementProviderSimple = Root { hwnd: hwnd.0 as isize }.into();
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wp, lp, &root) })
}

/// The window goes away.
pub(crate) fn forget(hwnd: HWND) {
    if on() {
        TREES.with(|t| t.borrow_mut().remove(&(hwnd.0 as isize)));
        unsafe {
            UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None);
        }
    }
}

/// Says a short message out loud (a toast), if someone listens.
pub fn say(hwnd: HWND, words: &str) {
    if on() {
        let root: IRawElementProviderSimple = Root { hwnd: hwnd.0 as isize }.into();
        let _ = unsafe {
            UiaRaiseNotificationEvent(&root, NotificationKind_ActionCompleted, NotificationProcessing_MostRecent, &BSTR::from(words), &BSTR::from("plume"))
        };
    }
}

fn node(hwnd: isize, key: u64) -> Option<Node> {
    TREES.with(|t| t.borrow().get(&hwnd).and_then(|t| t.nodes.iter().find(|n| n.key == key).cloned()))
}

fn screen(hwnd: isize, r: Rect) -> UiaRect {
    let s = TREES.with(|t| t.borrow().get(&hwnd).map_or(1.0, |t| t.scale)) as f64;
    let mut p = POINT::default();
    let _ = unsafe { ClientToScreen(HWND(hwnd as _), &mut p) };
    UiaRect { left: p.x as f64 + r.x as f64 * s, top: p.y as f64 + r.y as f64 * s, width: r.w as f64 * s, height: r.h as f64 * s }
}

fn client(hwnd: isize, x: f64, y: f64) -> Pt {
    let r = screen(hwnd, Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
    pt(((x - r.left) / r.width) as f32, ((y - r.top) / r.height) as f32)
}

/// The window itself.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    hwnd: isize,
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_ControlTypePropertyId => VARIANT::from(UIA_WindowControlTypeId.0),
            UIA_NamePropertyId => {
                let mut b = [0u16; 256];
                let n = unsafe { GetWindowTextW(HWND(self.hwnd as _), &mut b) } as usize;
                VARIANT::from(BSTR::from_wide(&b[..n]))
            }
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as _)) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let key = TREES.with(|t| {
            let t = t.borrow();
            let n = &t.get(&self.hwnd)?.nodes;
            match d {
                NavigateDirection_FirstChild => n.first().map(|n| n.key),
                NavigateDirection_LastChild => n.last().map(|n| n.key),
                _ => None,
            }
        });
        key.map(|key| Element { hwnd: self.hwnd, key }.into()).ok_or_else(Error::empty)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { hwnd: self.hwnd }.into())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let p = client(self.hwnd, x, y);
        let key = TREES.with(|t| t.borrow().get(&self.hwnd).and_then(|t| t.nodes.iter().rev().find(|n| n.rect.contains(p)).map(|n| n.key)));
        key.map(|key| Element { hwnd: self.hwnd, key }.into()).ok_or_else(Error::empty)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let key = TREES.with(|t| t.borrow().get(&self.hwnd).and_then(|t| t.focus));
        key.map(|key| Element { hwnd: self.hwnd, key }.into()).ok_or_else(Error::empty)
    }
}

/// One control or text of the window.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, ISelectionItemProvider)]
struct Element {
    hwnd: isize,
    key: u64,
}

impl Element_Impl {
    fn node(&self) -> Result<Node> {
        node(self.hwnd, self.key).ok_or_else(gone)
    }
    fn press(&self) -> Result<()> {
        let n = self.node()?;
        if n.off {
            return Err(Error::from_hresult(windows::core::HRESULT(UIA_E_ELEMENTNOTENABLED as i32)));
        }
        unsafe { PostMessageW(Some(HWND(self.hwnd as _)), WM_PRESS, WPARAM(self.key as usize), LPARAM(0)) }
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let n = self.node()?;
        let me = Element { hwnd: self.hwnd, key: self.key };
        match (id, n.role) {
            (UIA_InvokePatternId, Role::Button | Role::Item | Role::Field) => IInvokeProvider::from(me).cast(),
            (UIA_TogglePatternId, Role::Toggle) => IToggleProvider::from(me).cast(),
            (UIA_SelectionItemPatternId, Role::Choice | Role::Tab | Role::Item) => ISelectionItemProvider::from(me).cast(),
            _ => Err(Error::empty()),
        }
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let n = self.node()?;
        Ok(match id {
            UIA_ControlTypePropertyId => VARIANT::from(
                match n.role {
                    Role::Button => UIA_ButtonControlTypeId,
                    Role::Toggle => UIA_CheckBoxControlTypeId,
                    Role::Choice => UIA_RadioButtonControlTypeId,
                    Role::Tab => UIA_TabItemControlTypeId,
                    Role::Slider => UIA_SliderControlTypeId,
                    Role::Item => UIA_ListItemControlTypeId,
                    Role::Field => UIA_EditControlTypeId,
                    Role::Heading | Role::Text => UIA_TextControlTypeId,
                }
                .0,
            ),
            UIA_NamePropertyId => VARIANT::from(BSTR::from(full_name(&n))),
            UIA_AutomationIdPropertyId => VARIANT::from(BSTR::from(format!("{:016x}", n.key).as_str())),
            UIA_IsEnabledPropertyId => VARIANT::from(!n.off),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(n.focusable()),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(TREES.with(|t| t.borrow().get(&self.hwnd).is_some_and(|t| t.focus == Some(self.key)))),
            UIA_HeadingLevelPropertyId if n.role == Role::Heading => VARIANT::from(HeadingLevel1.0),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if d == NavigateDirection_Parent {
            return Ok(Root { hwnd: self.hwnd }.into());
        }
        let key = TREES.with(|t| {
            let t = t.borrow();
            let n = &t.get(&self.hwnd)?.nodes;
            let i = n.iter().position(|n| n.key == self.key)?;
            match d {
                NavigateDirection_NextSibling => n.get(i + 1),
                NavigateDirection_PreviousSibling => i.checked_sub(1).and_then(|i| n.get(i)),
                _ => None,
            }
            .map(|n| n.key)
        });
        key.map(|key| Element { hwnd: self.hwnd, key }.into()).ok_or_else(Error::empty)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 3);
            if a.is_null() {
                return Err(gone());
            }
            for (i, v) in [UiaAppendRuntimeId as i32, self.key as i32, (self.key >> 32) as i32].iter().enumerate() {
                SafeArrayPutElement(a, &(i as i32), v as *const i32 as *const _)?;
            }
            Ok(a)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let n = self.node()?;
        Ok(screen(self.hwnd, n.clip.map_or(n.rect, |c| c.intersect(&n.rect))))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Err(Error::empty())
    }
    fn SetFocus(&self) -> Result<()> {
        unsafe { PostMessageW(Some(HWND(self.hwnd as _)), WM_FOCUS, WPARAM(self.key as usize), LPARAM(0)) }
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { hwnd: self.hwnd }.into())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.node()?.on { ToggleState_On } else { ToggleState_Off })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }
    fn AddToSelection(&self) -> Result<()> {
        self.press()
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Err(Error::from_hresult(windows::core::HRESULT(UIA_E_INVALIDOPERATION as i32)))
    }
    fn IsSelected(&self) -> Result<windows::core::BOOL> {
        Ok(self.node()?.on.into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}
