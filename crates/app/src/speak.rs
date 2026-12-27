// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! What a screen reader hears of our windows: every place that can be pressed, with its words, its value and whether it
//! is on. Nothing of it is collected until somebody asks a window of ours for it.
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex, MutexGuard, atomic::{AtomicBool, Ordering::Relaxed}}};

use windows::{
    Win32::{
        Foundation::*,
        System::{Com::SAFEARRAY, Ole::{SafeArrayCreateVector, SafeArrayPutElement}, Variant::{VARIANT, VT_I4}},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Error, IUnknown, Interface, Result, implement},
};
use windows_core::IUnknownImpl;
use zei_core::{Rect, Vec2, vec2};

/// Sent to the window: press the place (wparam), or set it to so many thousandths (lparam − 1).
pub const DO: u32 = WM_APP + 0x51;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Place { pub id: u64, /** On the screen. */ pub r: Rect, pub name: String, pub value: Option<f32>, pub on: Option<bool> }

#[derive(Default)]
struct Tree { places: Vec<Place>, focus: Option<u64>, /** Its places have been asked for. */ asked: bool }
type Shared = Arc<Mutex<Tree>>;

static ASKED: AtomicBool = AtomicBool::new(false);
static TREES: LazyLock<Mutex<HashMap<isize, Shared>>> = LazyLock::new(Default::default);
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn tree(window: isize) -> Shared { lock(&TREES).entry(window).or_default().clone() }

pub fn listening() -> bool { ASKED.load(Relaxed) && unsafe { UiaClientsAreListening() }.as_bool() }

/// What a window shows now.
pub fn publish(window: isize, places: Vec<Place>, focus: Option<u64>) {
    let t = tree(window);
    let moved = { let mut t = lock(&t); let moved = focus.is_some() && t.focus != focus; (t.places, t.focus) = (places, focus); moved };
    if moved && let Some(id) = focus { let e: IRawElementProviderSimple = Item { window, id, tree: t }.into(); unsafe { let _ = UiaRaiseAutomationEvent(&e, UIA_AutomationFocusChangedEventId); } }
}
pub fn gone(window: isize) { if ASKED.load(Relaxed) { lock(&TREES).remove(&window); } }

/// The answer to WM_GETOBJECT.
pub fn answer(window: isize, w: usize, l: isize) -> Option<isize> {
    if l as i32 != UiaRootObjectId { return None; }
    ASKED.store(true, Relaxed);
    // Drawn once more, now with an ear for it; from then on every frame tells.
    if !std::mem::replace(&mut lock(&tree(window)).asked, true) { unsafe { let _ = PostMessageW(Some(HWND(window as _)), DO, WPARAM(0), LPARAM(0)); } }
    let root: IRawElementProviderSimple = Root { window, tree: tree(window) }.into();
    Some(unsafe { UiaReturnRawElementProvider(HWND(window as _), WPARAM(w), LPARAM(l), &root) }.0)
}

const NONE: fn() -> Error = Error::empty;
fn runtime_id(all: &[i32]) -> Result<*mut SAFEARRAY> {
    unsafe {
        let a = SafeArrayCreateVector(VT_I4, 0, all.len() as u32);
        for (i, v) in all.iter().enumerate() { SafeArrayPutElement(a, &(i as i32), v as *const i32 as _)?; }
        Ok(a)
    }
}
fn area(r: Rect) -> UiaRect { UiaRect { left: r.x as f64, top: r.y as f64, width: r.w as f64, height: r.h as f64 } }

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root { window: isize, tree: Shared }

impl Root {
    fn item(&self, id: Option<u64>) -> Result<IRawElementProviderFragment> { id.map(|id| Item { window: self.window, id, tree: self.tree.clone() }.into()).ok_or_else(NONE) }
}
impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> { Err(NONE()) }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match p { UIA_NamePropertyId => "ZeiLand".into(), UIA_ControlTypePropertyId => UIA_PaneControlTypeId.0.into(), _ => VARIANT::default() })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { unsafe { UiaHostProviderFromHwnd(HWND(self.window as _)) } }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let t = lock(&self.tree);
        self.item(match d { NavigateDirection_FirstChild => t.places.first(), NavigateDirection_LastChild => t.places.last(), _ => None }.map(|p| p.id))
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { Err(NONE()) }
    fn BoundingRectangle(&self) -> Result<UiaRect> { let mut r = RECT::default(); unsafe { GetWindowRect(HWND(self.window as _), &mut r)?; } Ok(UiaRect { left: r.left as f64, top: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 }) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Err(NONE()) }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root { window: self.window, tree: self.tree.clone() }.into()) }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let id = lock(&self.tree).places.iter().rev().find(|p| p.r.contains(vec2(x as f32, y as f32))).map(|p| p.id);
        self.item(id)
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { let id = lock(&self.tree).focus; self.item(id) }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IRangeValueProvider)]
struct Item { window: isize, id: u64, tree: Shared }

impl Item {
    fn place(&self) -> Result<Place> { lock(&self.tree).places.iter().find(|p| p.id == self.id).cloned().ok_or_else(|| Error::from_hresult(windows::core::HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))) }
    fn tell(&self, value: isize) -> Result<()> { unsafe { PostMessageW(Some(HWND(self.window as _)), DO, WPARAM(self.id as usize), LPARAM(value)) } }
}
impl IRawElementProviderSimple_Impl for Item_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        let me = self.place()?;
        match p {
            UIA_InvokePatternId if me.value.is_none() && me.on.is_none() => self.to_interface::<IInvokeProvider>().cast(),
            UIA_TogglePatternId if me.on.is_some() => self.to_interface::<IToggleProvider>().cast(),
            UIA_RangeValuePatternId if me.value.is_some() => self.to_interface::<IRangeValueProvider>().cast(),
            _ => Err(NONE()),
        }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let me = self.place()?;
        Ok(match p {
            UIA_NamePropertyId => me.name.as_str().into(),
            UIA_ControlTypePropertyId => (if me.value.is_some() { UIA_SliderControlTypeId } else if me.on.is_some() { UIA_CheckBoxControlTypeId } else { UIA_ButtonControlTypeId }).0.into(),
            UIA_IsKeyboardFocusablePropertyId | UIA_IsEnabledPropertyId | UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
            UIA_HasKeyboardFocusPropertyId => (lock(&self.tree).focus == Some(self.id)).into(),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> { Err(NONE()) }
}
impl IRawElementProviderFragment_Impl for Item_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if d == NavigateDirection_Parent { return Ok(Root { window: self.window, tree: self.tree.clone() }.into()); }
        let t = lock(&self.tree);
        let i = t.places.iter().position(|p| p.id == self.id).ok_or_else(NONE)?;
        let next = match d { NavigateDirection_NextSibling => t.places.get(i + 1), NavigateDirection_PreviousSibling => i.checked_sub(1).and_then(|i| t.places.get(i)), _ => None };
        next.map(|p| Item { window: self.window, id: p.id, tree: self.tree.clone() }.into()).ok_or_else(NONE)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { runtime_id(&[UiaAppendRuntimeId as i32, (self.id >> 32) as i32, self.id as i32]) }
    fn BoundingRectangle(&self) -> Result<UiaRect> { Ok(area(self.place()?.r)) }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Err(NONE()) }
    fn SetFocus(&self) -> Result<()> { Ok(()) }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { Ok(Root { window: self.window, tree: self.tree.clone() }.into()) }
}
impl IInvokeProvider_Impl for Item_Impl { fn Invoke(&self) -> Result<()> { self.tell(0) } }
impl IToggleProvider_Impl for Item_Impl {
    fn Toggle(&self) -> Result<()> { self.tell(0) }
    fn ToggleState(&self) -> Result<ToggleState> { Ok(if self.place()?.on == Some(true) { ToggleState_On } else { ToggleState_Off }) }
}
impl IRangeValueProvider_Impl for Item_Impl {
    fn SetValue(&self, v: f64) -> Result<()> { self.tell((v.clamp(0.0, 100.0) * 10.0) as isize + 1) }
    fn Value(&self) -> Result<f64> { Ok((self.place()?.value.unwrap_or(0.0) * 100.0).round() as f64) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(false.into()) }
    fn Maximum(&self) -> Result<f64> { Ok(100.0) }
    fn Minimum(&self) -> Result<f64> { Ok(0.0) }
    fn LargeChange(&self) -> Result<f64> { Ok(10.0) }
    fn SmallChange(&self) -> Result<f64> { Ok(5.0) }
}

/// What the common signs do.
fn sign(c: char) -> Option<&'static str> {
    use {crate::tr, zei_gfx::icon::*};
    Some(match c {
        X => tr("Kapat", "Close"), TRASH => tr("Sil", "Delete"), BROOM => tr("Temizle", "Clear"), PLUS => tr("Ekle", "Add"), MINUS => tr("Azalt", "Less"), CHECK => tr("Tamam", "Done"),
        CARET_LEFT | ARROW_LEFT => tr("Geri", "Back"), CARET_RIGHT | ARROW_RIGHT => tr("İleri", "On"), CARET_UP => tr("Yukarı", "Up"), CARET_DOWN => tr("Aşağı", "Down"),
        PLAY => tr("Çal", "Play"), PAUSE => tr("Duraklat", "Pause"), STOP => tr("Bitir", "Stop"), SKIP_BACK => tr("Önceki", "Previous"), SKIP_FORWARD => tr("Sonraki", "Next"),
        PUSH_PIN => tr("Sabitle", "Pin"), PUSH_PIN_SLASH => tr("Bırak", "Unpin"), COPY => tr("Kopyala", "Copy"), PENCIL_SIMPLE => tr("Düzenle", "Edit"), GEAR | GEAR_SIX => tr("Ayarlar", "Settings"),
        DOTS_THREE => tr("Diğer", "More"), MAGNIFYING_GLASS => tr("Ara", "Search"), ARROW_CLOCKWISE | ARROWS_CLOCKWISE => tr("Yenile", "Refresh"), ARROW_COUNTER_CLOCKWISE => tr("Geri al", "Undo"),
        FOLDER | FOLDER_OPEN => tr("Klasör", "Folder"), TIMER => tr("Sayaç", "Timer"), POWER => tr("Güç", "Power"), SUN | SUN_DIM => tr("Parlaklık", "Brightness"),
        SPEAKER_HIGH | SPEAKER_LOW | SPEAKER_NONE | SPEAKER_SLASH | SPEAKER_SIMPLE_HIGH | SPEAKER_SIMPLE_LOW | SPEAKER_SIMPLE_NONE | SPEAKER_SIMPLE_SLASH => tr("Ses", "Sound"),
        MICROPHONE | MICROPHONE_SLASH => tr("Mikrofon", "Microphone"), BELL | BELL_SLASH | BELL_RINGING => tr("Bildirimler", "Notifications"), MOON | MOON_STARS => tr("Gece", "Night"),
        _ => return ALL.iter().find(|i| i.1 == c).map(|i| i.0),
    })
}

/// What a place is called: the words on it; else what its sign does, and the words on its line to the left.
pub fn name(r: Rect, words: &[(Vec2, String)], signs: &[(Vec2, char)]) -> String {
    let join = |all: Vec<&(Vec2, String)>| { let mut out: Vec<&str> = vec![]; for w in all { if !out.contains(&w.1.as_str()) { out.push(&w.1); } } out.join(", ") };
    let on: Vec<_> = words.iter().filter(|w| r.contains(w.0)).collect();
    if !on.is_empty() { return join(on); }
    let left: Vec<_> = words.iter().filter(|w| w.0.x < r.x && r.x - w.0.x < r.h * 22.0 && (w.0.y - r.center().y).abs() < r.h.max(30.0) * 0.6).collect();
    let sign = signs.iter().rev().find(|s| r.contains(s.0)).and_then(|s| sign(s.1)).unwrap_or_default().to_owned();
    match (sign, join(left)) { (s, l) if l.is_empty() => s, (s, l) if s.is_empty() => l, (s, l) => format!("{s}: {l}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zei_core::rect;

    /// Every question of Windows gets an answer.
    #[test]
    fn answers() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let place = |id, name: &str, value, on| Place { id, r: rect(id as f32 * 10.0, 0.0, 10.0, 10.0), name: name.into(), value, on };
        publish(-7, vec![place(1, "Aç", None, None), place(1 << 40, "Ses", Some(0.4), None), place(3, "Gece", None, Some(true))], Some(3));
        let root: IRawElementProviderFragment = Root { window: -7, tree: tree(-7) }.into();
        unsafe {
            let first = root.Navigate(NavigateDirection_FirstChild).unwrap();
            let sound = first.Navigate(NavigateDirection_NextSibling).unwrap();
            let night = sound.Navigate(NavigateDirection_NextSibling).unwrap();
            assert!(night.Navigate(NavigateDirection_NextSibling).is_err() && night.Navigate(NavigateDirection_Parent).is_ok());
            for (e, name, kind) in [(&first, "Aç", UIA_ButtonControlTypeId), (&sound, "Ses", UIA_SliderControlTypeId), (&night, "Gece", UIA_CheckBoxControlTypeId)] {
                let s: IRawElementProviderSimple = e.cast().unwrap();
                assert_eq!(s.GetPropertyValue(UIA_NamePropertyId).unwrap().to_string(), name);
                assert_eq!(i32::try_from(&s.GetPropertyValue(UIA_ControlTypePropertyId).unwrap()).unwrap(), kind.0);
                assert!(!e.GetRuntimeId().unwrap().is_null() && e.BoundingRectangle().unwrap().width == 10.0 && s.ProviderOptions().is_ok());
            }
            let s: IRawElementProviderSimple = sound.cast().unwrap();
            assert_eq!(s.GetPatternProvider(UIA_RangeValuePatternId).unwrap().cast::<IRangeValueProvider>().unwrap().Value().unwrap(), 40.0);
            assert!(s.GetPatternProvider(UIA_InvokePatternId).is_err());
        }
        gone(-7);
    }

    #[test]
    fn names() {
        let words = [(vec2(50.0, 20.0), "Saat".to_owned()), (vec2(60.0, 20.0), "Saat".to_owned()), (vec2(40.0, 100.0), "Sessiz".to_owned())];
        let signs = [(vec2(300.0, 200.0), zei_gfx::icon::TRASH)];
        assert_eq!(name(rect(0.0, 0.0, 100.0, 40.0), &words, &signs), "Saat");
        assert_eq!(name(rect(200.0, 85.0, 40.0, 30.0), &words, &signs), "Sessiz");
        assert_eq!(name(rect(280.0, 180.0, 40.0, 40.0), &words, &signs), sign(zei_gfx::icon::TRASH).unwrap());
        assert!(name(rect(280.0, 80.0, 40.0, 40.0), &words, &[(vec2(300.0, 100.0), zei_gfx::icon::X)]).ends_with(": Sessiz"));
        assert_eq!(name(rect(900.0, 900.0, 40.0, 40.0), &words, &signs), "");
    }
}
