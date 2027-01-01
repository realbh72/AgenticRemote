//! Linux X11 desktop access: windows, accessibility tree, capture and input.
use std::{cell::RefCell, collections::HashMap, error::Error, thread::sleep, time::Duration};

use serde_json::{Value, json};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
};
use zbus::{blocking, zvariant::OwnedObjectPath};

pub type Res<T> = Result<T, Box<dyn Error>>;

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
const MAX_NODES: usize = 2000;

#[derive(Clone, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn json(&self) -> Value {
        json!({"x": self.x, "y": self.y, "w": self.w, "h": self.h})
    }
}

#[derive(Clone, Debug)]
pub struct Window {
    pub id: u32,
    pub title: String,
    pub pid: u32,
    pub rect: Rect,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub bus: String,
    pub path: OwnedObjectPath,
    pub app: String,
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
    pub fn json(&self) -> Value {
        let mut v = json!({"role": self.role, "name": self.name, "rect": self.rect.json()});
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
            "_NET_WM_PID",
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

    pub fn size(&self) -> (u16, u16) {
        self.size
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
                pid: self
                    .prop32(id, "_NET_WM_PID")?
                    .first()
                    .copied()
                    .unwrap_or(0),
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
            let app = self.name(&bus, &path);
            let mut stack = vec![(bus, path)];
            while let Some((bus, path)) = stack.pop() {
                if out.len() >= MAX_NODES {
                    return Ok(out);
                }
                // An application may exit mid-walk; skip it rather than fail.
                if let Ok(kids) = self.children(&bus, &path) {
                    stack.extend(kids.into_iter().rev());
                }
                if let Ok(Some(n)) = self.node(&bus, &path, &app) {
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

    fn node(&self, bus: &str, path: &str, app: &str) -> Res<Option<Node>> {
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
            app: app.into(),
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
            0 => Err(format!("nothing visible is named {name:?}").into()),
            n => {
                let roles: Vec<_> = hits.iter().map(|h| h.role.as_str()).collect();
                Err(format!("{n} elements are named {name:?}; give a role: {roles:?}").into())
            }
        }
    }

    /// Replace everything in a text input.
    pub fn set_text(&self, n: &Node, text: &str) -> Res<()> {
        let m = self.call(&n.bus, n.path.as_str(), EDITABLE, "SetTextContents", &text)?;
        if !m.body().deserialize::<bool>()? {
            return Err(format!("{:?} does not accept text this way", n.name).into());
        }
        // Leave the cursor at the end, where a person would expect it.
        let end = text.chars().count() as i32;
        self.call(&n.bus, n.path.as_str(), TEXT, "SetCaretOffset", &end)?;
        Ok(())
    }

    /// The application owning the active window, if it can be identified.
    pub fn active_app(&self) -> Res<Option<String>> {
        let Some(w) = self.windows()?.into_iter().find(|w| w.active) else {
            return Ok(None);
        };
        let hit = self
            .nodes()?
            .into_iter()
            .find(|n| n.name == w.title && matches!(n.role.as_str(), "frame" | "dialog"));
        Ok(hit.map(|n| n.app))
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
            .ok_or("no file dialog is in front; open one first")?;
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
            return Err("the file dialog has no place to enter a path".into());
        }
        let field = location()?.ok_or("the location box disappeared")?;
        self.set_text(&field, path)?;
        let arrived = || Ok(location()?.and_then(|n| n.value).as_deref() == Some(path));
        if !wait(&arrived)? {
            return Err("the file dialog changed the path, so nothing was chosen".into());
        }
        self.type_text("\n")?;
        if !wait(&|| Ok(self.file_dialog()?.is_none()))? {
            return Err("the file dialog did not accept the file".into());
        }
        Ok(())
    }

    /// Click with the mouse where the element is really on top, otherwise use its
    /// own accessibility action. The mouse comes first because a GTK 3 app that
    /// opens a modal dialog from inside an action stops answering accessibility
    /// requests until the dialog closes.
    pub fn activate(&self, n: &Node) -> Res<&'static str> {
        let (x, y) = (n.rect.x + n.rect.w / 2, n.rect.y + n.rect.h / 2);
        let forced = std::env::var_os("M0_ACTION_ONLY").is_some();
        if !forced && self.on_top(n, x, y)? {
            self.click_at(x, y)?;
            return Ok("mouse click");
        }
        let m = self.call(&n.bus, n.path.as_str(), ACTION, "DoAction", &0i32)?;
        if m.body().deserialize::<bool>()? {
            return Ok("accessibility action");
        }
        Err(format!("{:?} is covered and cannot be clicked", n.name).into())
    }

    /// Whether the topmost window at a point belongs to the element's app.
    fn on_top(&self, n: &Node, x: i32, y: i32) -> Res<bool> {
        let hit = self.windows()?.into_iter().rev().find(|w| {
            let r = &w.rect;
            (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y)
        });
        let Some(w) = hit else { return Ok(false) };
        Ok(self.nodes()?.iter().any(|f| {
            f.bus == n.bus && f.name == w.title && WINDOW_ROLES.contains(&f.role.as_str())
        }))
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
        Err("no unused key to type with".into())
    }

    /// Type characters regardless of keyboard layout.
    pub fn type_text(&self, text: &str) -> Res<()> {
        if let Some(c) = text.chars().find(|c| c.is_control() && *c != '\n') {
            return Err(format!("cannot type the control character {c:?}").into());
        }
        for c in text.chars() {
            let key = self.key_for(match c {
                '\n' => 0xff0d,
                ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32,
                _ => 0x0100_0000 | c as u32,
            })?;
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
            return Err("unsupported pixel format".into());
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
                    .map(|n| n.json())
                    .collect();
                json!({
                    "title": w.title, "active": w.active, "rect": w.rect.json(),
                    "kind": frame.map_or("unknown", |f| f.role.as_str()),
                    "accessible": frame.is_some(), "items": inside,
                })
            })
            .collect();
        Ok(json!({"width": self.size.0, "height": self.size.1, "windows": windows}))
    }
}
