//! Linux X11 desktop access: windows, accessibility tree, capture and input.
use std::{cell::RefCell, collections::HashMap, thread::sleep, time::Duration};

use anyhow::{Context, Result as Res, anyhow, bail};

use serde_json::{Value, json};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
};
use zbus::{blocking, zvariant::OwnedObjectPath};

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const COMPONENT: &str = "org.a11y.atspi.Component";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const ACTION: &str = "org.a11y.atspi.Action";
/// AT-SPI state bits, from atspi-constants.h.
const STATE_CHECKED: u32 = 4;
const STATE_FOCUSED: u32 = 12;
const STATE_SHOWING: u32 = 25;
/// Roles of things that are windows in their own right.
const WINDOW_ROLES: [&str; 5] = ["frame", "dialog", "alert", "window", "file chooser"];
const MAX_NODES: usize = 4000;
/// Pictures are shrunk to this, and every position we report or accept is in
/// the picture's own units, so Claude and the app never have to convert.
const MAX_SIDE: f64 = 1568.0;

#[derive(Clone, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug)]
pub struct Window {
    pub id: u32,
    pub title: String,
    /// The program, as the window itself gives it (WM_CLASS).
    pub app: String,
    pub rect: Rect,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub bus: String,
    pub path: OwnedObjectPath,
    pub role: String,
    pub name: String,
    pub rect: Rect,
    pub focused: bool,
    /// Only for controls that can be ticked.
    pub checked: Option<bool>,
    /// Current text of an input. Never read for password fields.
    pub value: Option<String>,
}

impl Node {
    pub fn json(&self, d: &Desktop) -> Value {
        let mut v = json!({"role": self.role, "name": self.name, "rect": d.rect(&self.rect)});
        if self.focused {
            v["focused"] = true.into();
        }
        if let Some(c) = self.checked {
            v["checked"] = c.into();
        }
        if let Some(t) = &self.value {
            v["value"] = t.as_str().into();
        }
        v
    }
}

impl Rect {
    fn centre(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// The X11 number for a character.
fn keysym(c: char) -> u32 {
    match c {
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32,
        _ => 0x0100_0000 | c as u32,
    }
}

pub struct Desktop {
    x: RustConnection,
    root: u32,
    size: (u16, u16),
    atoms: HashMap<&'static str, u32>,
    a11y: blocking::Connection,
    /// Unused keys we have borrowed, and the character each one now types.
    keys: RefCell<HashMap<u8, u32>>,
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.release_keys();
    }
}

impl Desktop {
    pub fn open() -> Res<Self> {
        let (x, n) = x11rb::connect(None)?;
        let screen = &x.setup().roots[n];
        let (root, size) = (
            screen.root,
            (screen.width_in_pixels, screen.height_in_pixels),
        );
        let mut atoms = HashMap::new();
        for name in [
            "_NET_CLIENT_LIST_STACKING",
            "_NET_ACTIVE_WINDOW",
            "_NET_WM_NAME",
        ] {
            atoms.insert(name, x.intern_atom(false, name.as_bytes())?.reply()?.atom);
        }
        let session = blocking::Connection::session()?;
        let address: String = session
            .call_method(
                Some("org.a11y.Bus"),
                "/org/a11y/bus",
                Some("org.a11y.Bus"),
                "GetAddress",
                &(),
            )?
            .body()
            .deserialize()?;
        // Qt, Electron and Chromium apps only describe their controls when asked.
        let _ = session.call_method(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(
                "org.a11y.Status",
                "IsEnabled",
                zbus::zvariant::Value::from(true),
            ),
        );
        let a11y = blocking::connection::Builder::address(address.as_str())?
            .method_timeout(Duration::from_secs(2)) // One frozen app must not freeze us.
            .build()?;
        Ok(Self {
            x,
            root,
            size,
            atoms,
            a11y,
            keys: RefCell::default(),
        })
    }

    /// Real pixels per picture pixel.
    fn scale(&self) -> f64 {
        (f64::from(self.size.0.max(self.size.1)) / MAX_SIDE).max(1.0)
    }

    fn real(&self, v: i32) -> i32 {
        (f64::from(v) * self.scale()).round() as i32
    }

    fn rect(&self, r: &Rect) -> Value {
        let s = |v: i32| (f64::from(v) / self.scale()).round() as i32;
        json!({"x": s(r.x), "y": s(r.y), "w": s(r.w), "h": s(r.h)})
    }

    fn class(&self, win: u32) -> Res<String> {
        let all = self
            .x
            .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::ANY, 0, 1024)?
            .reply()?
            .value;
        // Two zero-terminated names: the instance, then the class.
        let names: Vec<_> = all.split(|b| *b == 0).filter(|n| !n.is_empty()).collect();
        Ok(names
            .last()
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default())
    }

    fn prop32(&self, win: u32, atom: &str) -> Res<Vec<u32>> {
        let r = self
            .x
            .get_property(false, win, self.atoms[atom], AtomEnum::ANY, 0, 1024)?
            .reply()?;
        Ok(r.value32().map(|v| v.collect()).unwrap_or_default())
    }

    /// Open windows, bottom to top.
    pub fn windows(&self) -> Res<Vec<Window>> {
        let active = self
            .prop32(self.root, "_NET_ACTIVE_WINDOW")?
            .first()
            .copied();
        let mut out = vec![];
        for id in self.prop32(self.root, "_NET_CLIENT_LIST_STACKING")? {
            let Ok(geo) = self.x.get_geometry(id)?.reply() else {
                continue; // Closed while we were looking.
            };
            let pos = self.x.translate_coordinates(id, self.root, 0, 0)?.reply()?;
            // Older programs such as xterm only set the legacy WM_NAME.
            let mut title = vec![];
            for atom in [self.atoms["_NET_WM_NAME"], AtomEnum::WM_NAME.into()] {
                title = self
                    .x
                    .get_property(false, id, atom, AtomEnum::ANY, 0, 1024)?
                    .reply()?
                    .value;
                if !title.is_empty() {
                    break;
                }
            }
            out.push(Window {
                id,
                title: String::from_utf8_lossy(&title).into_owned(),
                app: self.class(id)?,
                rect: Rect {
                    x: pos.dst_x.into(),
                    y: pos.dst_y.into(),
                    w: geo.width.into(),
                    h: geo.height.into(),
                },
                active: active == Some(id),
            });
        }
        Ok(out)
    }

    fn call<B>(
        &self,
        bus: &str,
        path: &str,
        iface: &str,
        method: &str,
        body: &B,
    ) -> Res<zbus::Message>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        Ok(self
            .a11y
            .call_method(Some(bus), path, Some(iface), method, body)?)
    }

    fn name(&self, bus: &str, path: &str) -> String {
        self.call(
            bus,
            path,
            "org.freedesktop.DBus.Properties",
            "Get",
            &(ACCESSIBLE, "Name"),
        )
        .ok()
        .and_then(|m| {
            let v: zbus::zvariant::OwnedValue = m.body().deserialize().ok()?;
            String::try_from(v).ok()
        })
        .unwrap_or_default()
    }

    /// Visible accessibility nodes across all applications.
    pub fn nodes(&self) -> Res<Vec<Node>> {
        let mut out = vec![];
        let root = (
            "org.a11y.atspi.Registry".to_string(),
            "/org/a11y/atspi/accessible/root".to_string(),
        );
        for (bus, path) in self.children(&root.0, &root.1)? {
            let mut stack = vec![(bus, path)];
            while let Some((bus, path)) = stack.pop() {
                if out.len() >= MAX_NODES {
                    return Ok(out);
                }
                // An application may exit mid-walk; skip it rather than fail.
                if let Ok(kids) = self.children(&bus, &path) {
                    stack.extend(kids.into_iter().rev());
                }
                if let Ok(Some(n)) = self.node(&bus, &path) {
                    out.push(n);
                }
            }
        }
        Ok(out)
    }

    fn children(&self, bus: &str, path: &str) -> Res<Vec<(String, String)>> {
        let m = self.call(bus, path, ACCESSIBLE, "GetChildren", &())?;
        let kids: Vec<(String, OwnedObjectPath)> = m.body().deserialize()?;
        Ok(kids.into_iter().map(|(b, p)| (b, p.to_string())).collect())
    }

    fn node(&self, bus: &str, path: &str) -> Res<Option<Node>> {
        let m = self.call(bus, path, ACCESSIBLE, "GetState", &())?;
        let bits: Vec<u32> = m.body().deserialize()?;
        let has = |bit: u32| {
            bits.get(bit as usize / 32)
                .is_some_and(|w| w >> (bit % 32) & 1 == 1)
        };
        if !has(STATE_SHOWING) {
            return Ok(None);
        }
        let m = self.call(bus, path, ACCESSIBLE, "GetRoleName", &())?;
        let role: String = m.body().deserialize()?;
        let m = self.call(bus, path, COMPONENT, "GetExtents", &0u32)?;
        let (x, y, w, h): (i32, i32, i32, i32) = m.body().deserialize()?;
        let checked = matches!(
            role.as_str(),
            "check box" | "radio button" | "toggle button"
        )
        .then(|| has(STATE_CHECKED));
        let value = if role == "text" {
            let m = self.call(bus, path, TEXT, "GetText", &(0i32, -1i32))?;
            Some(m.body().deserialize()?)
        } else {
            None
        };
        Ok(Some(Node {
            bus: bus.into(),
            path: OwnedObjectPath::try_from(path)?,
            role,
            name: self.name(bus, path),
            rect: Rect { x, y, w, h },
            focused: has(STATE_FOCUSED),
            checked,
            value,
        }))
    }

    /// Nodes matching a name and, optionally, a role. Ambiguity is an error so
    /// the agent has to be specific instead of clicking the wrong thing.
    pub fn find(&self, name: &str, role: Option<&str>) -> Res<Node> {
        let mut hits: Vec<_> = self
            .nodes()?
            .into_iter()
            .filter(|n| n.name.eq_ignore_ascii_case(name) && role.is_none_or(|r| n.role == r))
            .collect();
        match hits.len() {
            1 => Ok(hits.remove(0)),
            0 => Err(anyhow!("nothing visible is named {name:?}")),
            n => {
                let roles: Vec<_> = hits.iter().map(|h| h.role.as_str()).collect();
                Err(anyhow!(
                    "{n} elements are named {name:?}; give a role: {roles:?}"
                ))
            }
        }
    }

    /// Replace everything in a text input.
    pub fn set_text(&self, n: &Node, text: &str) -> Res<()> {
        let m = self.call(&n.bus, n.path.as_str(), EDITABLE, "SetTextContents", &text)?;
        if !m.body().deserialize::<bool>()? {
            return Err(anyhow!("{:?} does not accept text this way", n.name));
        }
        // Leave the cursor at the end, where a person would expect it.
        let end = text.chars().count() as i32;
        self.call(&n.bus, n.path.as_str(), TEXT, "SetCaretOffset", &end)?;
        Ok(())
    }

    pub fn active(&self) -> Res<Window> {
        self.windows()?
            .into_iter()
            .find(|w| w.active)
            .context("no window is in front")
    }

    /// The topmost window at a real position.
    fn window_at(&self, x: i32, y: i32) -> Res<Option<Window>> {
        Ok(self
            .windows()?
            .into_iter()
            .rev()
            .find(|w| w.rect.contains(x, y)))
    }

    /// The window a control is in: the one its program describes, at that place.
    pub fn window_of(&self, n: &Node) -> Res<Window> {
        let (x, y) = n.rect.centre();
        let titles: Vec<String> = self
            .nodes()?
            .into_iter()
            .filter(|f| f.bus == n.bus && WINDOW_ROLES.contains(&f.role.as_str()))
            .map(|f| f.name)
            .collect();
        self.windows()?
            .into_iter()
            .rev()
            .filter(|w| titles.contains(&w.title))
            .find(|w| w.rect.contains(x, y))
            .with_context(|| format!("cannot tell which app {:?} belongs to", n.name))
    }

    /// The window at a position in the picture.
    pub fn window_at_picture(&self, x: i32, y: i32) -> Res<Window> {
        self.window_at(self.real(x), self.real(y))?
            .context("there is no app at that position")
    }

    pub fn click_picture(&self, x: i32, y: i32) -> Res<()> {
        self.click_at(self.real(x), self.real(y))
    }

    pub fn window_named(&self, title: &str) -> Res<Window> {
        let all = self.windows()?;
        let exact = all.iter().rev().find(|w| w.title == title);
        let part = || {
            let t = title.to_lowercase();
            all.iter()
                .rev()
                .find(|w| w.title.to_lowercase().contains(&t))
        };
        exact
            .or_else(part)
            .cloned()
            .with_context(|| format!("no window is called {title:?}"))
    }

    pub fn focus(&self, w: &Window) -> Res<()> {
        let data = [2, x11rb::CURRENT_TIME, 0, 0, 0]; // 2: asked for by the user.
        let e = ClientMessageEvent::new(32, w.id, self.atoms["_NET_ACTIVE_WINDOW"], data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.x.send_event(false, self.root, mask, e)?.check()?;
        for _ in 0..20 {
            sleep(Duration::from_millis(50));
            if self.active().is_ok_and(|a| a.id == w.id) {
                return Ok(());
            }
        }
        bail!("the window did not come to the front")
    }

    /// Press a key or shortcut such as `Enter` or `ctrl+shift+s`.
    pub fn press(&self, combo: &str) -> Res<()> {
        let mut parts: Vec<&str> = combo.split('+').map(str::trim).collect();
        let key = parts
            .pop()
            .filter(|k| !k.is_empty())
            .context("no key given")?;
        let mut held = vec![];
        for m in parts {
            let sym = match m.to_lowercase().as_str() {
                "ctrl" | "control" => 0xffe3,
                "shift" => 0xffe1,
                "alt" => 0xffe9,
                "super" | "win" | "meta" => 0xffeb,
                _ => bail!("unknown modifier {m:?}"),
            };
            held.push(
                self.existing_key(sym)
                    .context("this keyboard has no such modifier")?,
            );
        }
        let lower = key.to_lowercase();
        let sym = match lower.as_str() {
            "enter" | "return" => 0xff0d,
            "tab" => 0xff09,
            "escape" | "esc" => 0xff1b,
            "backspace" => 0xff08,
            "delete" => 0xffff,
            "home" => 0xff50,
            "left" => 0xff51,
            "up" => 0xff52,
            "right" => 0xff53,
            "down" => 0xff54,
            "pageup" | "page_up" => 0xff55,
            "pagedown" | "page_down" => 0xff56,
            "end" => 0xff57,
            "space" => 0x20,
            k => match (
                k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()),
                key.chars().count(),
            ) {
                (Some(n @ 1..=12), _) => 0xffbd + n,
                (_, 1) => keysym(lower.chars().next().unwrap_or(' ')),
                _ => bail!("unknown key {key:?}"),
            },
        };
        let code = match self.existing_key(sym) {
            Some(c) => c,
            None => self.key_for(sym)?,
        };
        sleep(Duration::from_millis(10));
        for m in &held {
            self.fake(KEY_PRESS_EVENT, *m, 0, 0)?;
        }
        let pressed = self
            .fake(KEY_PRESS_EVENT, code, 0, 0)
            .and_then(|()| self.fake(KEY_RELEASE_EVENT, code, 0, 0));
        // Always let go, or the user is left with a stuck key.
        for m in held.iter().rev() {
            self.fake(KEY_RELEASE_EVENT, *m, 0, 0)?;
        }
        pressed
    }

    /// A key that already types this without a modifier.
    fn existing_key(&self, sym: u32) -> Option<u8> {
        let (min, max) = (self.x.setup().min_keycode, self.x.setup().max_keycode);
        let map = self
            .x
            .get_keyboard_mapping(min, max - min + 1)
            .ok()?
            .reply()
            .ok()?;
        map.keysyms
            .chunks(map.keysyms_per_keycode as usize)
            .position(|k| k.first() == Some(&sym))
            .map(|i| min + i as u8)
    }

    /// Turn the wheel over the window in front.
    pub fn scroll(&self, down: bool, steps: u32) -> Res<()> {
        let (x, y) = self.active()?.rect.centre();
        self.fake(MOTION_NOTIFY_EVENT, 0, x as i16, y as i16)?;
        for _ in 0..steps.clamp(1, 30) {
            let button = if down { 5 } else { 4 };
            self.fake(BUTTON_PRESS_EVENT, button, 0, 0)?;
            self.fake(BUTTON_RELEASE_EVENT, button, 0, 0)?;
            sleep(Duration::from_millis(15));
        }
        Ok(())
    }

    /// The file dialog that is in front, if there is one.
    pub fn file_dialog(&self) -> Res<Option<Node>> {
        let front = self.windows()?.into_iter().find(|w| w.active);
        Ok(self.nodes()?.into_iter().find(|n| {
            n.role == "file chooser" && front.as_ref().is_some_and(|w| w.title == n.name)
        }))
    }

    /// Pick a file in the dialog by entering its full path, and check the path
    /// arrived intact before confirming it.
    pub fn choose_file(&self, path: &str) -> Res<()> {
        let dialog = self
            .file_dialog()?
            .context("no file dialog is in front; open one first")?;
        let wait = |ready: &dyn Fn() -> Res<bool>| -> Res<bool> {
            for _ in 0..30 {
                if ready()? {
                    return Ok(true);
                }
                sleep(Duration::from_millis(100));
            }
            Ok(false)
        };
        let location = || -> Res<Option<Node>> {
            Ok(self
                .nodes()?
                .into_iter()
                .find(|n| n.bus == dialog.bus && n.role == "text" && n.focused))
        };
        if location()?.is_none() {
            self.type_text("/")?; // GTK shows its location box on a leading slash.
        }
        if !wait(&|| Ok(location()?.is_some()))? {
            bail!("the file dialog has no place to enter a path");
        }
        let field = location()?.context("the location box disappeared")?;
        self.set_text(&field, path)?;
        let arrived = || Ok(location()?.and_then(|n| n.value).as_deref() == Some(path));
        if !wait(&arrived)? {
            bail!("the file dialog changed the path, so nothing was chosen");
        }
        self.type_text("\n")?;
        if !wait(&|| Ok(self.file_dialog()?.is_none()))? {
            bail!("the file dialog did not accept the file");
        }
        Ok(())
    }

    /// Click with the mouse where the element is really on top, otherwise use its
    /// own accessibility action. The mouse comes first because a GTK 3 app that
    /// opens a modal dialog from inside an action stops answering accessibility
    /// requests until the dialog closes.
    pub fn activate(&self, n: &Node) -> Res<&'static str> {
        let (x, y) = n.rect.centre();
        let here = self.window_of(n)?.id;
        if self.window_at(x, y)?.is_some_and(|w| w.id == here) {
            self.click_at(x, y)?;
            return Ok("mouse click");
        }
        let m = self.call(&n.bus, n.path.as_str(), ACTION, "DoAction", &0i32)?;
        if m.body().deserialize::<bool>()? {
            return Ok("accessibility action");
        }
        Err(anyhow!("{:?} is covered and cannot be clicked", n.name))
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Res<()> {
        self.x
            .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)?
            .check()?;
        Ok(())
    }

    pub fn click_at(&self, x: i32, y: i32) -> Res<()> {
        self.fake(MOTION_NOTIFY_EVENT, 0, x as i16, y as i16)?;
        self.fake(BUTTON_PRESS_EVENT, 1, 0, 0)?;
        self.fake(BUTTON_RELEASE_EVENT, 1, 0, 0)?;
        sleep(Duration::from_millis(80));
        Ok(())
    }

    /// Give borrowed keys back, once the app has had time to read what they typed.
    fn release_keys(&self) -> Res<()> {
        let mut keys = self.keys.borrow_mut();
        if !keys.is_empty() {
            sleep(Duration::from_millis(300));
        }
        for (code, _) in keys.drain() {
            self.x
                .change_keyboard_mapping(1, code, 2, &[0, 0])?
                .check()?;
        }
        Ok(())
    }

    /// The key that types this character, borrowing an unused one if needed.
    /// Every character keeps its own key: reusing one key for all of them
    /// garbles text when a busy app reads the key after it has changed again.
    fn key_for(&self, sym: u32) -> Res<u8> {
        if let Some((code, _)) = self.keys.borrow().iter().find(|(_, s)| **s == sym) {
            return Ok(*code);
        }
        for _ in 0..2 {
            let (min, max) = (self.x.setup().min_keycode, self.x.setup().max_keycode);
            let map = self.x.get_keyboard_mapping(min, max - min + 1)?.reply()?;
            let spare = map
                .keysyms
                .chunks(map.keysyms_per_keycode as usize)
                .rposition(|k| k.iter().all(|s| *s == 0));
            if let Some(i) = spare {
                let code = min + i as u8;
                self.x
                    .change_keyboard_mapping(1, code, 2, &[sym, sym])?
                    .check()?;
                self.keys.borrow_mut().insert(code, sym);
                return Ok(code);
            }
            self.release_keys()?;
        }
        Err(anyhow!("no unused key to type with"))
    }

    /// Type characters regardless of keyboard layout.
    pub fn type_text(&self, text: &str) -> Res<()> {
        if let Some(c) = text.chars().find(|c| c.is_control() && *c != '\n') {
            return Err(anyhow!("cannot type the control character {c:?}"));
        }
        for c in text.chars() {
            let key = self.key_for(if c == '\n' { 0xff0d } else { keysym(c) })?;
            sleep(Duration::from_millis(10));
            self.fake(KEY_PRESS_EVENT, key, 0, 0)?;
            self.fake(KEY_RELEASE_EVENT, key, 0, 0)?;
        }
        Ok(())
    }

    /// PNG of the whole screen, with password fields blacked out.
    pub fn screenshot(&self) -> Res<Vec<u8>> {
        // Masks are read on both sides of the capture so a field that moves
        // while we look is covered in both places.
        let masks = |d: &Self| -> Res<Vec<Rect>> {
            Ok(d.nodes()?
                .into_iter()
                .filter(|n| n.role == "password text")
                .map(|n| n.rect)
                .collect())
        };
        let mut hide = masks(self)?;
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let img = self
            .x
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                0,
                0,
                self.size.0,
                self.size.1,
                !0,
            )?
            .reply()?;
        hide.extend(masks(self)?);
        if img.data.len() != w * h * 4 {
            bail!("unsupported pixel format");
        }
        let mut rgb: Vec<u8> = img
            .data
            .chunks(4)
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        for r in hide {
            for y in r.y.max(0) as usize..((r.y + r.h).max(0) as usize).min(h) {
                let (a, b) = (r.x.max(0) as usize, ((r.x + r.w).max(0) as usize).min(w));
                if a < b {
                    rgb[(y * w + a) * 3..(y * w + b) * 3].fill(0);
                }
            }
        }
        let (rgb, w, h) = shrink(rgb, w, h, self.scale());
        let mut out = vec![];
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header()?.write_image_data(&rgb)?;
        Ok(out)
    }

    /// The token-free layer of the screen summary.
    pub fn screen_map(&self) -> Res<Value> {
        let nodes = self.nodes()?;
        let windows: Vec<Value> = self
            .windows()?
            .iter()
            .map(|w| {
                let frame = nodes
                    .iter()
                    .find(|n| n.name == w.title && WINDOW_ROLES.contains(&n.role.as_str()));
                let inside: Vec<Value> = nodes
                    .iter()
                    .filter(|n| {
                        frame.is_some_and(|f| f.bus == n.bus)
                            && !n.name.is_empty()
                            && !matches!(
                                n.role.as_str(),
                                "frame" | "dialog" | "filler" | "application"
                            )
                            && n.rect.x >= w.rect.x
                            && n.rect.y >= w.rect.y
                            && n.rect.x + n.rect.w <= w.rect.x + w.rect.w
                            && n.rect.y + n.rect.h <= w.rect.y + w.rect.h
                    })
                    .map(|n| n.json(self))
                    .collect();
                json!({
                    "title": w.title, "app": w.app, "active": w.active, "rect": self.rect(&w.rect),
                    "kind": frame.map_or("unknown", |f| f.role.as_str()),
                    "accessible": frame.is_some(), "items": inside,
                })
            })
            .collect();
        let s = |v: u16| (f64::from(v) / self.scale()).round() as u32;
        Ok(json!({"width": s(self.size.0), "height": s(self.size.1), "windows": windows}))
    }
}

/// Shrink an RGB picture, averaging so small text stays readable.
fn shrink(rgb: Vec<u8>, w: usize, h: usize, scale: f64) -> (Vec<u8>, usize, usize) {
    if scale <= 1.0 {
        return (rgb, w, h);
    }
    let size = |v: usize| (v as f64 / scale).round() as usize;
    let (nw, nh) = (size(w), size(h));
    let span = |i: usize, max: usize| {
        let (a, b) = (i as f64 * scale, (i + 1) as f64 * scale);
        (a as usize, (b.ceil() as usize).min(max), a, b)
    };
    let mut out = Vec::with_capacity(nw * nh * 3);
    for y in 0..nh {
        let (y0, y1, ya, yb) = span(y, h);
        for x in 0..nw {
            let (x0, x1, xa, xb) = span(x, w);
            let (mut sum, mut area) = ([0.0; 3], 0.0);
            for sy in y0..y1 {
                let wy = (yb.min(sy as f64 + 1.0) - ya.max(sy as f64)).max(0.0);
                for sx in x0..x1 {
                    let weight = wy * (xb.min(sx as f64 + 1.0) - xa.max(sx as f64)).max(0.0);
                    let i = (sy * w + sx) * 3;
                    for c in 0..3 {
                        sum[c] += f64::from(rgb[i + c]) * weight;
                    }
                    area += weight;
                }
            }
            out.extend(sum.map(|s| (s / area).round() as u8));
        }
    }
    (out, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::shrink;

    #[test]
    fn shrinking_averages() {
        let grey = |v: &[u8]| v.iter().flat_map(|v| [*v; 3]).collect::<Vec<u8>>();
        let (out, w, h) = shrink(grey(&[0, 100, 200, 100, 0, 100, 200, 100]), 4, 2, 2.0);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, grey(&[50, 150]));
    }
}
